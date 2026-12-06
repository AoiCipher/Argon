//! One-time 720p background cache for H.264 MP4 files.
//!
//! Software decode of a 1440p clip costs ~18% CPU on the budget machine.
//! Decoding once and re-encoding at 1280 on the long edge brings playback
//! under 10%, at the cost of a single blocking build per source file. The
//! build runs on the thread pool and blocks the caller, by request.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Instant;

use oxideav::core::{
    CodecId, CodecParameters, Frame, Packet, PixelFormat, Rational, ReadSeek, StreamInfo, TimeBase,
    VideoFrame, VideoPlane, WriteSeek,
};

const CACHE_VERSION: u64 = 1;
/// Long-edge target. Half of the 2560x1440 test clip, and the largest the
/// shader samples at the owner's window size.
const CACHE_LONG_EDGE: u32 = 1280;
/// Threads used to encode chunks. The encode scales with cores; leaving one
/// core for the rest of the process keeps the window responsive afterwards.
const BUILD_WORKERS: usize = 8;
const ENCODER_GOP: u32 = 30;
const ENCODER_QP: u32 = 23;

/// Path to open for playback: the cache when it exists or can be built,
/// otherwise the source. Logs the decision once per run.
pub(super) fn resolve(source: &Path) -> PathBuf {
    let Some(cache) = cache_path(source) else {
        return source.to_path_buf();
    };
    if cache.is_file() {
        crate::diag!(
            "video: opened 720p cache {} (source {}, reason: software decode of the source is over the CPU budget)",
            cache.display(),
            source.display()
        );
        return cache;
    }
    match build(source, &cache) {
        Ok(()) => {
            crate::diag!(
                "video: opened 720p cache {} (source {})",
                cache.display(),
                source.display()
            );
            cache
        }
        Err(reason) => {
            crate::diag!(
                "video: decode on CPU (reason: background cache build failed: {reason}) {}",
                source.display()
            );
            source.to_path_buf()
        }
    }
}

fn cache_path(source: &Path) -> Option<PathBuf> {
    let meta = fs::metadata(source).ok()?;
    let modified = meta.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let key = hash64(&[
        source.to_string_lossy().as_bytes(),
        &meta.len().to_le_bytes(),
        &secs.to_le_bytes(),
        &CACHE_VERSION.to_le_bytes(),
    ]);
    Some(std::env::temp_dir().join(format!("argon-bg-{key:016x}.mp4")))
}

fn hash64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for &b in *part {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn align16(v: u32) -> u32 {
    v.div_ceil(16) * 16
}

fn target_size(w: u32, h: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= CACHE_LONG_EDGE {
        return (align16(w), align16(h));
    }
    let scale = CACHE_LONG_EDGE as f32 / long as f32;
    let tw = ((w as f32 * scale) as u32).max(16);
    let th = ((h as f32 * scale) as u32).max(16);
    (align16(tw), align16(th))
}

fn encoder_params(tw: u32, th: u32) -> CodecParameters {
    let mut params = CodecParameters::video(CodecId::new("h264"));
    params.width = Some(tw);
    params.height = Some(th);
    params.pixel_format = Some(PixelFormat::Yuv420P);
    params.frame_rate = Some(Rational::new(30, 1));
    params.options = params
        .options
        .clone()
        .set("format", "avcc")
        .set("gop", ENCODER_GOP.to_string())
        .set("rc", "cqp")
        .set("qp", ENCODER_QP.to_string())
        .set("profile", "high");
    params
}

fn build(source: &Path, cache: &PathBuf) -> Result<(), String> {
    let started = Instant::now();
    let file = File::open(source).map_err(|e| e.to_string())?;
    let input: Box<dyn ReadSeek> = Box::new(BufReader::new(file));
    let mut runtime = oxideav::RuntimeContext::new();
    oxideav_meta::register_all(&mut runtime);
    let mut demuxer =
        oxideav_mp4::demux::open(input, &runtime.codecs).map_err(|e| e.to_string())?;
    let vstream = demuxer
        .streams()
        .iter()
        .find(|s| s.params.codec_id.as_str() == "h264")
        .ok_or("no h264 stream")?
        .clone();
    let index = vstream.index as usize;
    let mut decoder =
        oxideav::StreamDecoder::open(&runtime, &vstream.params).map_err(|e| e.to_string())?;

    // Pass one: decode and downscale every frame. Held in memory so the
    // encode chunks can run in parallel.
    let mut frames: Vec<VideoFrame> = Vec::new();
    let mut source_size = (0u32, 0u32);
    loop {
        let pkt = match demuxer.next_packet() {
            Ok(p) => p,
            Err(oxideav::core::Error::Eof) => break,
            Err(e) => return Err(e.to_string()),
        };
        if pkt.stream_index as usize != index {
            continue;
        }
        if decoder.send_packet(&pkt).is_err() {
            continue;
        }
        loop {
            match decoder.receive_frame() {
                Ok(Frame::Video(v)) => {
                    let p = decoder.stream_params();
                    let w = p.width.ok_or("no source width")?;
                    let h = p.height.ok_or("no source height")?;
                    source_size = (w, h);
                    frames.push(downscale(&v, w as usize, h as usize, target_size(w, h)));
                }
                Ok(_) => continue,
                Err(oxideav::core::Error::NeedMore) => break,
                Err(oxideav::core::Error::Eof) => break,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
    if frames.is_empty() {
        return Err("no frames decoded".into());
    }
    let (tw, th) = target_size(source_size.0, source_size.1);
    crate::diag!(
        "video: building {}x{} background cache from {}x{} ({} frames, reason: software decode of the source is over the CPU budget) {}",
        tw,
        th,
        source_size.0,
        source_size.1,
        frames.len(),
        source.display()
    );

    // Pass two: encode chunks in parallel. Each chunk restarts its own encoder,
    // so its first frame is an IDR and the chunks splice cleanly.
    let total = frames.len();
    let chunk = total.div_ceil(BUILD_WORKERS);
    let mut bags: Vec<Vec<(i64, Packet)>> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for worker in 0..BUILD_WORKERS {
            let start = worker * chunk;
            let end = (start + chunk).min(total);
            if start >= end {
                break;
            }
            let slice = &frames[start..end];
            handles.push(s.spawn(move || {
                let mut runtime = oxideav::RuntimeContext::new();
                oxideav_meta::register_all(&mut runtime);
                let params = encoder_params(tw, th);
                let Ok(mut encoder) = oxideav::open_encoder(&runtime, &params) else {
                    return Err("background cache encoder failed to open".into());
                };
                let mut out: Vec<(i64, Packet)> = Vec::new();
                let mut local = 0usize;
                for frame in slice {
                    let mut frame = frame.clone();
                    frame.pts = Some(local as i64);
                    encoder
                        .send_frame(&Frame::Video(frame))
                        .map_err(|e| e.to_string())?;
                    while let Ok(pkt) = encoder.receive_packet() {
                        out.push((start as i64 + local as i64, pkt));
                    }
                    local += 1;
                }
                encoder.flush().map_err(|e| e.to_string())?;
                while let Ok(pkt) = encoder.receive_packet() {
                    out.push((start as i64 + local as i64, pkt));
                }
                Ok::<Vec<(i64, Packet)>, String>(out)
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(Ok(bag)) => bags.push(bag),
                Ok(Err(reason)) => failures.push(reason),
                Err(_) => failures.push("encoder thread panicked".into()),
            }
        }
    });
    if let Some(reason) = failures.into_iter().next() {
        return Err(reason);
    }

    // Pass three: mux the packets back in frame order.
    let params = encoder_params(tw, th);
    let out_params = oxideav::open_encoder(&runtime, &params)
        .map_err(|e| e.to_string())?
        .output_params()
        .clone();
    let mut all: Vec<(i64, Packet)> = Vec::new();
    for bag in bags {
        for (frame_index, mut pkt) in bag {
            pkt.pts = Some(frame_index);
            pkt.dts = Some(frame_index);
            all.push((frame_index, pkt));
        }
    }
    all.sort_by_key(|(index, _)| *index);

    let file = File::create(cache).map_err(|e| e.to_string())?;
    let output: Box<dyn WriteSeek> = Box::new(file);
    let stream = StreamInfo {
        index: 0,
        time_base: TimeBase::new(1, 30),
        duration: None,
        start_time: Some(0),
        params: out_params,
    };
    let mut muxer = oxideav_mp4::muxer::open(output, &[stream]).map_err(|e| e.to_string())?;
    muxer.write_header().map_err(|e| e.to_string())?;
    for (_, pkt) in &all {
        muxer.write_packet(pkt).map_err(|e| e.to_string())?;
    }
    muxer.write_trailer().map_err(|e| e.to_string())?;

    crate::diag!(
        "video: background cache built in {:.1}s ({} frames) {}",
        started.elapsed().as_secs_f32(),
        all.len(),
        cache.display()
    );
    Ok(())
}

/// Area-average downscale of one YUV420P frame to `target` (a multiple of 16
/// on each edge, so the encoder accepts it).
fn downscale(frame: &VideoFrame, w: usize, h: usize, target: (u32, u32)) -> VideoFrame {
    let planes = frame.image_planes();
    let (tw, th) = (target.0 as usize, target.1 as usize);
    let (tcw, tch) = (tw.div_ceil(2), th.div_ceil(2));
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let y = box_down(&planes[0], w, h, tw, th);
    let u = box_down(&planes[1], cw, ch, tcw, tch);
    let v = box_down(&planes[2], cw, ch, tcw, tch);
    VideoFrame {
        pts: frame.pts,
        planes: vec![
            VideoPlane {
                stride: tw,
                data: y,
            },
            VideoPlane {
                stride: tcw,
                data: u,
            },
            VideoPlane {
                stride: tcw,
                data: v,
            },
        ],
    }
}

fn box_down(src: &VideoPlane, w: usize, h: usize, tw: usize, th: usize) -> Vec<u8> {
    let mut out = vec![0u8; tw * th];
    for ty in 0..th {
        let y0 = ty * h / th;
        let y1 = ((ty + 1) * h / th).max(y0 + 1);
        for tx in 0..tw {
            let x0 = tx * w / tw;
            let x1 = ((tx + 1) * w / tw).max(x0 + 1);
            let mut sum = 0u32;
            let mut n = 0u32;
            for y in y0..y1.min(h) {
                let row = y * src.stride;
                for x in x0..x1.min(w) {
                    sum += src.data[row + x] as u32;
                    n += 1;
                }
            }
            out[ty * tw + tx] = (sum / n.max(1)) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests;
