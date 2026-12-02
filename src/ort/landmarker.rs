use std::error::Error;
use std::time::{Duration, Instant};

use ort::ep::ExecutionProviderDispatch;
use ort::session::Session;
use ort::value::TensorRef;

use super::ep::build_session;
use super::face::Point;
use super::face::layout::FaceLayout;

const MESH_SCORE_THRESHOLD: f32 = 0.5;
const DETECT_INTERVAL: Duration = Duration::from_secs(2);
const MESH_MISSES_TO_REACQUIRE: u32 = 5;

#[derive(Debug, Clone, Copy)]
struct Roi {
    center: [f32; 2],
    side: f32,
    angle: f32,
}

/// One BlazeFace short-range detection, in full-frame pixels.
struct Detection {
    center: [f32; 2],
    size: [f32; 2],
    eyes: [[f32; 2]; 2],
}

/// SSD anchor centers in row-major cell order (stride 8, then 16), matching
/// the detector's regressor order. Cell counts come from its input size.
fn generate_anchors((width, height): (u32, u32)) -> Vec<[f32; 2]> {
    let mut anchors = Vec::new();
    for (stride, repeats) in [(8u32, 2usize), (16, 6)] {
        let (cells_x, cells_y) = (width / stride, height / stride);
        for y in 0..cells_y {
            for x in 0..cells_x {
                let center = [
                    (x as f32 + 0.5) / cells_x as f32,
                    (y as f32 + 0.5) / cells_y as f32,
                ];
                for _ in 0..repeats {
                    anchors.push(center);
                }
            }
        }
    }
    anchors
}

/// Everything a warp sample needs except the pixel buffers: source size,
/// dst->src affine, destination size, and the value transform `raw*scale+offset`.
struct Warp {
    src: (u32, u32),
    m: [f32; 6],
    dst: (u32, u32),
    scale: f32,
    offset: f32,
}

/// Bilinear affine sampler: for each destination pixel, samples the RGBA
/// frame at `x = a*u + b*v + tx; y = c*u + d*v + ty` (full-frame pixels),
/// edge-clamped, and writes planar CHW RGB f32 as `raw * scale + offset`
/// (channel planes stacked: dst[(ch*dst_h + v)*dst_w + u]).
fn shortest_angle(from: f32, to: f32) -> f32 {
    let mut delta = (to - from) % (2.0 * std::f32::consts::PI);
    if delta > std::f32::consts::PI {
        delta -= 2.0 * std::f32::consts::PI;
    }
    if delta < -std::f32::consts::PI {
        delta += 2.0 * std::f32::consts::PI;
    }
    delta
}

fn warp_affine(rgba: &[u8], w: &Warp, dst: &mut [f32]) {
    let (src_w, src_h) = w.src;
    let [a, b, tx, c, d, ty] = w.m;
    let (dst_w, dst_h) = w.dst;
    let plane = (dst_w * dst_h) as usize;
    for v in 0..dst_h {
        for u in 0..dst_w {
            let x = a * u as f32 + b * v as f32 + tx;
            let y = c * u as f32 + d * v as f32 + ty;
            let x0 = x.floor().clamp(0.0, (src_w - 1) as f32) as u32;
            let y0 = y.floor().clamp(0.0, (src_h - 1) as f32) as u32;
            let x1 = (x0 + 1).min(src_w - 1);
            let y1 = (y0 + 1).min(src_h - 1);
            let fx = (x - x0 as f32).clamp(0.0, 1.0);
            let fy = (y - y0 as f32).clamp(0.0, 1.0);
            let tl = (y0 as usize * src_w as usize + x0 as usize) * 4;
            let tr = (y0 as usize * src_w as usize + x1 as usize) * 4;
            let bl = (y1 as usize * src_w as usize + x0 as usize) * 4;
            let br = (y1 as usize * src_w as usize + x1 as usize) * 4;
            let di = v as usize * dst_w as usize + u as usize;
            for ch in 0..3 {
                let top = rgba[tl + ch] as f32 * (1.0 - fx) + rgba[tr + ch] as f32 * fx;
                let bottom = rgba[bl + ch] as f32 * (1.0 - fx) + rgba[br + ch] as f32 * fx;
                dst[di + ch * plane] = (top * (1.0 - fy) + bottom * fy) * w.scale + w.offset;
            }
        }
    }
}

/// Face landmarker pipeline (MediaPipe-faithful): BlazeFace-style detect ->
/// square 1.5x ROI rotated to the eye line -> face landmarker -> landmarks
/// mapped back to full-frame coordinates. Both model input sizes, the anchor
/// grid and the landmark count come from the loaded models' metadata.
pub struct Landmarker {
    detect: Session,
    mesh: Session,
    detect_size: (u32, u32),
    mesh_size: (u32, u32),
    anchors: Vec<[f32; 2]>,
    /// [detect, mesh] ms of the last `run`; read by the profiling loop.
    pub stage_ms: [f32; 2],
    pub detect_score: f32,
    pub mesh_score: f32,
    pub face_area: f32,
    detect_threshold: f32,
    roi: Option<Roi>,
    roi_smoothing: bool,
    roi_move_threshold: f32,
    last_detect: Option<Instant>,
    mesh_misses: u32,
    detect_buf: Vec<f32>,
    mesh_buf: Vec<f32>,
}

impl Landmarker {
    pub fn new(
        env: &ort::environment::Environment,
        detect_path: &str,
        mesh_path: &str,
        eps: impl IntoIterator<Item = ExecutionProviderDispatch>,
    ) -> Result<Self, Box<dyn Error>> {
        let eps: Vec<_> = eps.into_iter().collect();
        let detect = build_session(env, detect_path, eps.iter().cloned())?;
        let mesh = build_session(env, mesh_path, eps)?;
        let detect_size = super::model_files::input_hw(&detect)
            .map_err(|error| format!("detector input: {error}"))?;
        let mesh_size = super::model_files::input_hw(&mesh)
            .map_err(|error| format!("landmarker input: {error}"))?;
        Ok(Self {
            detect,
            mesh,
            detect_size,
            mesh_size,
            anchors: generate_anchors(detect_size),
            stage_ms: [0.0; 2],
            detect_score: 0.0,
            mesh_score: 0.0,
            face_area: 0.0,
            detect_threshold: 0.5,
            roi: None,
            roi_smoothing: true,
            roi_move_threshold: 0.03,
            last_detect: None,
            mesh_misses: 0,
            detect_buf: vec![0.0; (detect_size.0 * detect_size.1 * 3) as usize],
            mesh_buf: vec![0.0; (mesh_size.0 * mesh_size.1 * 3) as usize],
        })
    }

    pub fn set_confidence(&mut self, threshold: f32) {
        self.detect_threshold = threshold.clamp(0.0, 1.0);
    }

    pub fn set_roi_smoothing(&mut self, enabled: bool, move_threshold: f32) {
        self.roi_smoothing = enabled;
        self.roi_move_threshold = move_threshold.max(0.0);
    }

    pub fn reset(&mut self) {
        self.roi = None;
        self.last_detect = None;
        self.mesh_misses = 0;
    }

    pub fn run(&mut self, rgba: &[u8], width: u32, height: u32) -> Option<Vec<Point>> {
        let now = Instant::now();
        let due = self
            .last_detect
            .is_none_or(|last| now.saturating_duration_since(last) >= DETECT_INTERVAL);
        self.stage_ms[0] = 0.0;
        if due {
            let t = Instant::now();
            if let Some(det) = self.detect_face(rgba, width, height) {
                self.face_area = det.size[0] * det.size[1] / (width.max(1) * height.max(1)) as f32;
                self.roi = Some(Roi {
                    center: det.center,
                    side: 1.5 * det.size[0].max(det.size[1]),
                    angle: (det.eyes[1][1] - det.eyes[0][1]).atan2(det.eyes[1][0] - det.eyes[0][0]),
                });
                self.mesh_misses = 0;
            } else {
                self.roi = None;
                self.mesh_score = 0.0;
            }
            self.last_detect = Some(now);
            self.stage_ms[0] = t.elapsed().as_secs_f32() * 1000.0;
        }
        let roi = self.roi?;
        let t = Instant::now();
        let out = self.run_mesh(roi, rgba, width, height);
        self.stage_ms[1] = t.elapsed().as_secs_f32() * 1000.0;
        match out {
            Some(points) => {
                self.mesh_misses = 0;
                self.update_roi(&points, width, height);
                Some(points)
            }
            None => {
                self.mesh_misses += 1;
                if self.mesh_misses >= MESH_MISSES_TO_REACQUIRE {
                    self.roi = None;
                    self.last_detect = None;
                }
                None
            }
        }
    }

    fn update_roi(&mut self, points: &[Point], width: u32, height: u32) {
        let Some(mut roi) = self.roi else {
            return;
        };
        let at = |index: usize| -> Option<[f32; 2]> {
            let p = *points.get(index)?;
            Some([p[0] * width as f32, p[1] * height as f32])
        };
        let (Some(nose), Some(chin), Some(left), Some(right)) = (
            at(FaceLayout::NOSE_TIP),
            at(FaceLayout::CHIN),
            at(FaceLayout::FACE_LEFT),
            at(FaceLayout::FACE_RIGHT),
        ) else {
            return;
        };
        let candidate = [
            (nose[0] + chin[0] + left[0] + right[0]) * 0.25,
            (nose[1] + chin[1] + left[1] + right[1]) * 0.25,
        ];
        let angle = match (at(33), at(263)) {
            (Some(a), Some(b)) => (b[1] - a[1]).atan2(b[0] - a[0]),
            _ => roi.angle,
        };
        let dx = candidate[0] - roi.center[0];
        let dy = candidate[1] - roi.center[1];
        let moved = dx.hypot(dy);
        if self.roi_smoothing && moved <= self.roi_move_threshold * roi.side {
            return;
        }
        let mix = if self.roi_smoothing { 0.5 } else { 1.0 };
        roi.center[0] += dx * mix;
        roi.center[1] += dy * mix;
        roi.angle += shortest_angle(roi.angle, angle) * mix;
        self.roi = Some(roi);
    }

    fn run_mesh(&mut self, roi: Roi, rgba: &[u8], width: u32, height: u32) -> Option<Vec<Point>> {
        // Match MediaPipe's square, eye-aligned ROI convention.
        let side = roi.side;
        let [cx, cy] = roi.center;
        let angle = roi.angle;
        let (cos, sin) = (angle.cos(), angle.sin());
        let (mw, mh) = self.mesh_size;
        let inv = side / mw as f32;

        // crop->full affine: x = a*u + b*v + tx, y = c*u + d*v + ty.
        let a = inv * cos;
        let b = -inv * sin;
        let c = inv * sin;
        let d = inv * cos;
        let m = [
            a,
            b,
            cx - a * (mw as f32 / 2.0) - b * (mh as f32 / 2.0),
            c,
            d,
            cy - c * (mw as f32 / 2.0) - d * (mh as f32 / 2.0),
        ];

        let warp = Warp {
            src: (width, height),
            m,
            dst: (mw, mh),
            scale: 1.0 / 255.0,
            offset: 0.0,
        };
        warp_affine(rgba, &warp, &mut self.mesh_buf);
        let input = TensorRef::from_array_view((
            [1usize, 3, mh as usize, mw as usize],
            self.mesh_buf.as_slice(),
        ))
        .ok()?;
        let outputs = self.mesh.run(ort::inputs![input]).ok()?;
        let (_, landmarks) = outputs[0].try_extract_tensor::<f32>().ok()?;
        let (_, presence) = outputs[1].try_extract_tensor::<f32>().ok()?;
        let logit = presence.first().copied()?;
        self.mesh_score = 1.0 / (1.0 + (-logit).exp());
        if self.mesh_score < MESH_SCORE_THRESHOLD {
            return None;
        }

        // Model output is in crop pixels, not normalized full-frame coordinates.
        // z uses the same crop-to-frame scale as x, normalised by width.
        let (w, h) = (width as f32, height as f32);
        let points = landmarks
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                [
                    (m[0] * p[0] + m[1] * p[1] + m[2]) / w,
                    (m[3] * p[0] + m[4] * p[1] + m[5]) / h,
                    p[2] * inv / w,
                ]
            })
            .collect();
        Some(points)
    }

    /// Letterboxes the frame to the detector's input size ([-1, 1]), runs the
    /// detector, and decodes the best anchor into a full-frame detection.
    ///
    /// shortcut: argmax instead of weighted NMS, fine for single-face use;
    /// upgrade when multi-face or blended boxes matter.
    fn detect_face(&mut self, rgba: &[u8], width: u32, height: u32) -> Option<Detection> {
        let (dw, dh) = self.detect_size;
        let s = (dw as f32 / width as f32).min(dh as f32 / height as f32);
        let (hw, hh) = (dw as f32 / 2.0, dh as f32 / 2.0);
        let m = [
            1.0 / s,
            0.0,
            width as f32 / 2.0 - hw / s,
            0.0,
            1.0 / s,
            height as f32 / 2.0 - hh / s,
        ];
        let warp = Warp {
            src: (width, height),
            m,
            dst: (dw, dh),
            scale: 1.0 / 127.5,
            offset: -1.0,
        };
        warp_affine(rgba, &warp, &mut self.detect_buf);
        let input = TensorRef::from_array_view((
            [1usize, 3, dh as usize, dw as usize],
            self.detect_buf.as_slice(),
        ))
        .ok()?;
        let outputs = self.detect.run(ort::inputs![input]).ok()?;
        let (_, regressors) = outputs[0].try_extract_tensor::<f32>().ok()?;
        let (_, logits) = outputs[1].try_extract_tensor::<f32>().ok()?;

        let mut best = (0usize, f32::NEG_INFINITY);
        for (i, &logit) in logits.iter().enumerate() {
            if logit > best.1 {
                best = (i, logit);
            }
        }
        let (idx, logit) = best;
        let score = 1.0 / (1.0 + (-logit).exp());
        self.detect_score = score;
        if score < self.detect_threshold {
            return None;
        }

        let r = &regressors[idx * 16..idx * 16 + 16];
        let a = self.anchors[idx];
        let to_full = |canvas: f32, frame: u32, half: f32| (canvas - half) / s + frame as f32 / 2.0;
        Some(Detection {
            center: [
                to_full(r[0] + a[0] * dw as f32, width, hw),
                to_full(r[1] + a[1] * dh as f32, height, hh),
            ],
            size: [r[2] / s, r[3] / s],
            eyes: [
                [
                    to_full(r[4] + a[0] * dw as f32, width, hw),
                    to_full(r[5] + a[1] * dh as f32, height, hh),
                ],
                [
                    to_full(r[6] + a[0] * dw as f32, width, hw),
                    to_full(r[7] + a[1] * dh as f32, height, hh),
                ],
            ],
        })
    }
}

#[cfg(test)]
mod tests;
