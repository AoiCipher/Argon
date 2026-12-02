//! Camera recording and deterministic replay for the tracking solver.
//!
//! A recording stores raw 3D landmarks only. Replay feeds those landmarks to
//! the same solver, calibration and sidecar binding used by the live app; pose
//! labels are used for scoring after inference and never reach the solver.

use std::cell::Cell;
use std::collections::HashMap;
use std::error::Error;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::assets;
use crate::cli;
use crate::config::Config;
use crate::model::effects::{EffectDebug, EffectModes};
use crate::model::{
    BlinkState, BreathState, Clock, ModelBundle, ParamHost, TrackingBinding, TrackingGate,
    TrackingSample, TrackingStatus, drive_effects, find_model3,
};
use crate::ort::discovery;
use crate::ort::face::layout::FaceLayout;
use crate::ort::face::solver::SolvedChannels;
use crate::ort::face::{FaceSolver, Point};
use crate::ort::landmarker::Landmarker;
use crate::ort::source::{CameraSource, RealCamera, StartRequest};

const MAGIC: &[u8; 8] = b"ARGONTR1";
const VERSION: u32 = 1;
const POSE_SECONDS: f32 = 4.0;
const POSE_SETTLE: f32 = 1.5;
const MAX_ITERATIONS: usize = 12;
const FAIL_STREAK: usize = 3;
const EPSILON: f32 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Pose {
    Neutral,
    HeadRight,
    HeadLeft,
    HeadUp,
    HeadDown,
    TiltRight,
    TiltLeft,
    EyesRight,
    EyesLeft,
    EyesUp,
    EyesDown,
    EyesClosed,
    BrowsRaised,
    BrowsLowered,
    MouthOpen,
    Smile,
}

impl Pose {
    pub(crate) const ALL: [Pose; 16] = [
        Self::Neutral,
        Self::HeadRight,
        Self::HeadLeft,
        Self::HeadUp,
        Self::HeadDown,
        Self::TiltRight,
        Self::TiltLeft,
        Self::EyesRight,
        Self::EyesLeft,
        Self::EyesUp,
        Self::EyesDown,
        Self::EyesClosed,
        Self::BrowsRaised,
        Self::BrowsLowered,
        Self::MouthOpen,
        Self::Smile,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::HeadRight => "head right",
            Self::HeadLeft => "head left",
            Self::HeadUp => "head up",
            Self::HeadDown => "head down",
            Self::TiltRight => "tilt right",
            Self::TiltLeft => "tilt left",
            Self::EyesRight => "eyes right",
            Self::EyesLeft => "eyes left",
            Self::EyesUp => "eyes up",
            Self::EyesDown => "eyes down",
            Self::EyesClosed => "both eyes closed",
            Self::BrowsRaised => "brows raised",
            Self::BrowsLowered => "brows lowered",
            Self::MouthOpen => "mouth open",
            Self::Smile => "smile",
        }
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::Neutral => {
                "Sit as you normally stream: neutral face, eyes open, looking at the camera."
            }
            Self::HeadRight => "Turn your head to your right and hold it there.",
            Self::HeadLeft => "Turn your head to your left and hold it there.",
            Self::HeadUp => "Lift your chin and look straight ahead.",
            Self::HeadDown => "Lower your chin and look straight ahead.",
            Self::TiltRight => "Tilt your head toward your right shoulder.",
            Self::TiltLeft => "Tilt your head toward your left shoulder.",
            Self::EyesRight => "Keep your head still and move only your eyes to your right.",
            Self::EyesLeft => "Keep your head still and move only your eyes to your left.",
            Self::EyesUp => "Keep your head still and look up with only your eyes.",
            Self::EyesDown => "Keep your head still and look down with only your eyes.",
            Self::EyesClosed => "Close both eyes and keep your head still.",
            Self::BrowsRaised => "Raise both eyebrows and keep your face otherwise still.",
            Self::BrowsLowered => "Lower both eyebrows and keep your face otherwise still.",
            Self::MouthOpen => "Open your mouth without smiling.",
            Self::Smile => "Smile with your mouth closed.",
        }
    }

    fn gaze(self) -> bool {
        matches!(
            self,
            Self::EyesRight | Self::EyesLeft | Self::EyesUp | Self::EyesDown
        )
    }

    /// Channel and sidecar parameter expectations. Zero means "near rest".
    /// Eye-x needs different signs because the sidecar reverses image-space x.
    fn rule(self) -> Rule {
        match self {
            Self::Neutral => Rule {
                channels: &[],
                params: &[],
                l1_sign: 0.0,
                l2_sign: 0.0,
            },
            Self::HeadRight => Rule::new(&[6], &["ParamAngleX"], 1.0),
            Self::HeadLeft => Rule::new(&[6], &["ParamAngleX"], -1.0),
            Self::HeadUp => Rule::new(&[7], &["ParamAngleY"], 1.0),
            Self::HeadDown => Rule::new(&[7], &["ParamAngleY"], -1.0),
            Self::TiltRight => Rule::new(&[8], &["ParamAngleZ"], 1.0),
            Self::TiltLeft => Rule::new(&[8], &["ParamAngleZ"], -1.0),
            Self::EyesRight => Rule::split(&[4], &["ParamEyeBallX"], -1.0, 1.0),
            Self::EyesLeft => Rule::split(&[4], &["ParamEyeBallX"], 1.0, -1.0),
            Self::EyesUp => Rule::new(&[5], &["ParamEyeBallY"], 1.0),
            Self::EyesDown => Rule::new(&[5], &["ParamEyeBallY"], -1.0),
            Self::EyesClosed => Rule::new(&[2, 3], &["ParamEyeLOpen", "ParamEyeROpen"], -1.0),
            Self::BrowsRaised => Rule::new(&[0, 1], &["ParamBrowLY", "ParamBrowRY"], 1.0),
            Self::BrowsLowered => Rule::new(&[0, 1], &["ParamBrowLY", "ParamBrowRY"], -1.0),
            Self::MouthOpen => Rule::new(&[9], &["ParamMouthOpenY"], 1.0),
            Self::Smile => Rule::new(&[10], &["ParamMouthForm"], 1.0),
        }
    }
}

struct Rule {
    channels: &'static [usize],
    params: &'static [&'static str],
    l1_sign: f32,
    l2_sign: f32,
}

impl Rule {
    const fn new(channels: &'static [usize], params: &'static [&'static str], sign: f32) -> Self {
        Self::split(channels, params, sign, sign)
    }

    const fn split(
        channels: &'static [usize],
        params: &'static [&'static str],
        l1_sign: f32,
        l2_sign: f32,
    ) -> Self {
        Self {
            channels,
            params,
            l1_sign,
            l2_sign,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RecordedFrame {
    pub(crate) timestamp_us: u64,
    pub(crate) pose: Pose,
    pub(crate) layout: FaceLayout,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) mirrored: bool,
    pub(crate) points: Vec<Point>,
}

fn pose_id(pose: Pose) -> u8 {
    Pose::ALL
        .iter()
        .position(|&candidate| candidate == pose)
        .unwrap() as u8
}

fn pose_from_id(id: u8) -> Option<Pose> {
    Pose::ALL.get(id as usize).copied()
}

fn layout_id(layout: FaceLayout) -> u8 {
    match layout {
        FaceLayout::Mesh478 => 1,
        FaceLayout::Mesh468 => 0,
    }
}

fn layout_from_id(id: u8) -> Option<FaceLayout> {
    match id {
        0 => Some(FaceLayout::Mesh468),
        1 => Some(FaceLayout::Mesh478),
        _ => None,
    }
}

fn write_frame(writer: &mut impl Write, frame: &RecordedFrame) -> Result<(), std::io::Error> {
    writer.write_all(&[
        pose_id(frame.pose),
        layout_id(frame.layout),
        u8::from(frame.mirrored),
        0,
    ])?;
    writer.write_all(&frame.width.to_le_bytes())?;
    writer.write_all(&frame.height.to_le_bytes())?;
    writer.write_all(&frame.timestamp_us.to_le_bytes())?;
    writer.write_all(&(frame.points.len() as u32).to_le_bytes())?;
    for point in &frame.points {
        for value in point {
            writer.write_all(&value.to_le_bytes())?;
        }
    }
    Ok(())
}

fn read_u32(reader: &mut impl Read) -> Result<u32, std::io::Error> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64(reader: &mut impl Read) -> Result<u64, std::io::Error> {
    let mut bytes = [0; 8];
    reader.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn read_frame(reader: &mut impl Read) -> Result<Option<RecordedFrame>, std::io::Error> {
    let mut head = [0; 4];
    match reader.read(&mut head[..1]) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(error) => return Err(error),
    }
    reader.read_exact(&mut head[1..])?;
    let pose = pose_from_id(head[0])
        .ok_or_else(|| std::io::Error::other("recording has an unknown pose id"))?;
    let layout = layout_from_id(head[1])
        .ok_or_else(|| std::io::Error::other("recording has an unknown layout id"))?;
    let width = read_u32(reader)?;
    let height = read_u32(reader)?;
    let timestamp_us = read_u64(reader)?;
    let count = read_u32(reader)? as usize;
    if count != layout.count() {
        return Err(std::io::Error::other(
            "recording landmark count does not match its layout",
        ));
    }
    let mut bytes = vec![0u8; count * 12];
    reader.read_exact(&mut bytes)?;
    let points = bytes
        .as_chunks::<12>()
        .0
        .iter()
        .map(|chunk| {
            [
                f32::from_le_bytes(chunk[0..4].try_into().unwrap()),
                f32::from_le_bytes(chunk[4..8].try_into().unwrap()),
                f32::from_le_bytes(chunk[8..12].try_into().unwrap()),
            ]
        })
        .collect();
    Ok(Some(RecordedFrame {
        timestamp_us,
        pose,
        layout,
        width,
        height,
        mirrored: head[2] != 0,
        points,
    }))
}

fn read_recording(path: &Path) -> Result<Vec<RecordedFrame>, Box<dyn Error>> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut magic = [0; 8];
    reader.read_exact(&mut magic)?;
    if magic != *MAGIC {
        return Err("not an Argon tracking recording".into());
    }
    if read_u32(&mut reader)? != VERSION {
        return Err("unsupported tracking recording version".into());
    }
    let mut frames = Vec::new();
    while let Some(frame) = read_frame(&mut reader)? {
        frames.push(frame);
    }
    if frames.is_empty() {
        return Err("tracking recording has no frames".into());
    }
    Ok(frames)
}

fn landmarker_choice() -> Result<discovery::LandmarkerChoice, Box<dyn Error>> {
    let root = assets::root(None)?.ok_or("no asset root found")?;
    let entries = discovery::scan(&root.join("model"));
    for entry in entries {
        if let assets::scan::Entry::Valid { id, path, .. } = entry {
            match discovery::verify_selected(&path) {
                Ok(files) => {
                    return Ok(discovery::LandmarkerChoice { id, files });
                }
                Err(error) => cli!("tracking: landmarker {id} unusable: {error}"),
            }
        }
    }
    Err("no valid landmarker is available".into())
}

/// Capture sixteen guided poses from the camera. Raw landmarks are written to
/// `path`; no image pixels leave this process.
pub(crate) fn record(path: &Path) -> Result<(), Box<dyn Error>> {
    cli!(
        "privacy: recording stores raw 3D face landmarks, not video; keep the file private and delete it after use"
    );
    cli!("privacy: recordings are never committed; store them under target/");
    let (config, _) = Config::parse(&crate::settings::Settings::default());
    let choice = landmarker_choice()?;
    cli!("tracking: recording landmarker id={}", choice.id);
    let env = ort::init().build()?;
    let detect = choice.files.detect_path.to_string_lossy();
    let mesh = choice.files.mesh_path.to_string_lossy();
    let mut landmarker = Landmarker::new(
        &env,
        &detect,
        &mesh,
        Vec::<ort::ep::ExecutionProviderDispatch>::new(),
    )?;
    let mut camera = RealCamera::default();
    camera.open(StartRequest {
        index: config.camera.index,
        width: config.camera.width,
        height: config.camera.height,
        fps: config.camera.fps,
        format: config.camera.format.clone(),
    })?;
    let mut writer = BufWriter::new(File::create(path)?);
    writer.write_all(MAGIC)?;
    writer.write_all(&VERSION.to_le_bytes())?;
    let started = Instant::now();
    for pose in Pose::ALL {
        cli!(
            "pose {} of {}: {}",
            pose_id(pose) + 1,
            Pose::ALL.len(),
            pose.instruction()
        );
        let pose_start = Instant::now();
        while pose_start.elapsed().as_secs_f32() < POSE_SECONDS {
            let frame = camera.next_frame()?;
            let elapsed = pose_start.elapsed().as_secs_f32();
            if elapsed < POSE_SETTLE {
                continue;
            }
            let Some(points) = landmarker.run(&frame.rgba, frame.width, frame.height) else {
                continue;
            };
            let Some(layout) = FaceLayout::from_count(points.len()) else {
                continue;
            };
            write_frame(
                &mut writer,
                &RecordedFrame {
                    timestamp_us: started.elapsed().as_micros() as u64,
                    pose,
                    layout,
                    width: frame.width,
                    height: frame.height,
                    mirrored: false,
                    points,
                },
            )?;
        }
    }
    writer.flush()?;
    camera.close();
    cli!(
        "tracking: recording ready at {} (frames are ignored for the first {POSE_SETTLE}s of each pose)",
        path.display()
    );
    Ok(())
}

#[derive(Clone)]
struct StepClock(std::rc::Rc<Cell<Instant>>);

impl Default for StepClock {
    fn default() -> Self {
        Self(std::rc::Rc::new(Cell::new(Instant::now())))
    }
}

impl Clock for StepClock {
    fn now(&self) -> Instant {
        self.0.get()
    }
}

struct Hosts {
    plain: ParamHost,
    effects: ParamHost,
    binding: TrackingBinding,
    plain_blink: BlinkState,
    plain_breath: BreathState,
    effects_blink: BlinkState,
    effects_breath: BreathState,
}

impl Hosts {
    fn new(bundle: &ModelBundle) -> Self {
        let build = || {
            let mut seen = Vec::new();
            bundle
                .mappings()
                .into_iter()
                .filter_map(|mapping| {
                    if seen.contains(&mapping.output) {
                        return None;
                    }
                    seen.push(mapping.output.clone());
                    Some(ayagami_render::ParamInfo {
                        uid: (seen.len() - 1) as u32,
                        id: mapping.output,
                        min: -100.0,
                        max: 100.0,
                        default: 0.0,
                    })
                })
                .collect::<Vec<ayagami_render::ParamInfo<ayagami::file::ParsedModel>>>()
        };
        let plain = ParamHost::new(build());
        let effects = ParamHost::new(build());
        Self {
            binding: TrackingBinding::new(bundle, plain.registry()),
            plain_blink: BlinkState::new(bundle, plain.registry()),
            plain_breath: BreathState::new(bundle, plain.registry()),
            effects_blink: BlinkState::new(bundle, effects.registry()),
            effects_breath: BreathState::new(bundle, effects.registry()),
            plain,
            effects,
        }
    }

    fn values(&self) -> (Vec<f32>, Vec<f32>) {
        (
            (0..self.plain.registry().len() as u32)
                .map(|uid| self.plain.get(uid))
                .collect(),
            (0..self.effects.registry().len() as u32)
                .map(|uid| self.effects.get(uid))
                .collect(),
        )
    }
}

#[derive(Clone, Default)]
struct LayerValues {
    raw: [f32; 12],
    channels: [f32; 12],
    plain: Vec<f32>,
    effects: Vec<f32>,
}

struct Accumulator {
    raw: [Vec<f32>; 12],
    channels: [Vec<f32>; 12],
    plain: HashMap<u32, Vec<f32>>,
    effects: HashMap<u32, Vec<f32>>,
    solve_us: Vec<u32>,
}

impl Accumulator {
    fn new() -> Self {
        Self {
            raw: std::array::from_fn(|_| Vec::new()),
            channels: std::array::from_fn(|_| Vec::new()),
            plain: HashMap::new(),
            effects: HashMap::new(),
            solve_us: Vec::new(),
        }
    }
}

fn median(values: &[f32]) -> f32 {
    if values.is_empty() {
        return f32::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        (sorted[middle - 1] + sorted[middle]) * 0.5
    }
}

fn model_path(character: Option<&Path>) -> Result<PathBuf, Box<dyn Error>> {
    if let Some(path) = character {
        return find_model3(path)
            .ok_or_else(|| format!("no .model3.json in {}", path.display()).into());
    }
    let (config, _) = Config::parse(&crate::settings::Settings::default());
    let root = assets::root(config.assets_root.as_deref())?.ok_or("no asset root found")?;
    for entry in assets::scan::scan_characters(&root.join("character")) {
        if let assets::scan::Entry::Valid { path, .. } = entry {
            return Ok(path);
        }
    }
    if let Some(path) = config.model_path {
        return Ok(PathBuf::from(path));
    }
    Err("no character model is available; pass a character folder".into())
}

/// Replay a recording through the production solver and sidecar binding.
pub(crate) fn replay(
    path: &Path,
    character: Option<&Path>,
    with_effects: bool,
) -> Result<(), Box<dyn Error>> {
    let frames = read_recording(path)?;
    let bundle = ModelBundle::load(&model_path(character)?);
    let mut hosts = Hosts::new(&bundle);
    let mut solver = FaceSolver::new();
    let clock = StepClock(std::rc::Rc::new(Cell::new(Instant::now())));
    let mut gate = TrackingGate::new(clock.clone());
    let mut baseline: Option<LayerValues> = None;
    let mut accumulators: HashMap<Pose, Accumulator> = HashMap::new();
    let previous = Cell::new(clock.now());
    let mut sequence = 0u64;
    let keys = std::collections::HashSet::new();

    for recorded in &frames {
        let now = clock.now() + Duration::from_micros(recorded.timestamp_us);
        clock.0.set(now);
        let dt = now
            .saturating_duration_since(previous.get())
            .as_secs_f32()
            .min(0.5);
        previous.set(now);
        let started = Instant::now();
        let Some(SolvedChannels {
            frame: solved,
            raw,
            eye_ratio,
        }) = solver.solve_detailed(&recorded.points, recorded.width, recorded.height)
        else {
            continue;
        };
        let solve_us = started.elapsed().as_micros().min(u32::MAX as u128) as u32;
        sequence += 1;
        gate.set(Some(TrackingSample {
            frame: solved,
            timestamp: now,
            sequence,
            solve_us,
            solved: true,
            raw,
            filtered: solved.values(),
            eye_ratio,
            gate_stats: Default::default(),
        }));
        let status: TrackingStatus = gate.step(dt);
        if status.weight < 1.0 {
            continue;
        }
        let mut current = LayerValues {
            raw,
            channels: solved.values(),
            ..LayerValues::default()
        };
        hosts.plain.begin_frame();
        hosts.effects.begin_frame();
        hosts.binding.apply(&status.frame, &mut hosts.plain, 1.0);
        hosts.binding.apply(&status.frame, &mut hosts.effects, 1.0);
        let mode_off = EffectModes::off();
        let mode_auto = EffectModes::auto();
        let mut debug = EffectDebug::default();
        drive_effects(
            &mut hosts.plain,
            &hosts.binding,
            &status,
            &mut hosts.plain_blink,
            &mut hosts.plain_breath,
            &keys,
            0.0,
            mode_off,
            Some(&mut debug),
        );
        drive_effects(
            &mut hosts.effects,
            &hosts.binding,
            &status,
            &mut hosts.effects_blink,
            &mut hosts.effects_breath,
            &keys,
            0.0,
            mode_auto,
            None,
        );
        let (plain, effects) = hosts.values();
        current.plain = plain;
        current.effects = effects;
        let base = baseline.get_or_insert(current.clone());
        let accumulator = accumulators
            .entry(recorded.pose)
            .or_insert_with(Accumulator::new);
        for (index, value) in current.raw.iter().enumerate() {
            accumulator.raw[index].push(value - base.raw[index]);
        }
        for (index, value) in current.channels.iter().enumerate() {
            accumulator.channels[index].push(value - base.channels[index]);
        }
        for (uid, value) in current.plain.iter().enumerate() {
            accumulator
                .plain
                .entry(uid as u32)
                .or_default()
                .push(value - base.plain[uid]);
        }
        for (uid, value) in current.effects.iter().enumerate() {
            accumulator
                .effects
                .entry(uid as u32)
                .or_default()
                .push(value - base.effects[uid]);
        }
        accumulator.solve_us.push(solve_us);
    }

    let layouts: HashMap<Pose, FaceLayout> = frames
        .iter()
        .map(|frame| (frame.pose, frame.layout))
        .collect();
    let mut failures: HashMap<(Pose, String), usize> = HashMap::new();
    let mut all_pass = true;
    let mut solve_all = Vec::new();
    for accumulator in accumulators.values() {
        solve_all.extend_from_slice(&accumulator.solve_us);
    }
    cli!(
        "replay: frames={} solver_median_us={:.1} solver_max_us={}",
        frames.len(),
        median_u32(&solve_all),
        solve_all.iter().copied().max().unwrap_or(0)
    );
    for iteration in 1..=MAX_ITERATIONS {
        let mut pass = true;
        for pose in Pose::ALL {
            let Some(accumulator) = accumulators.get(&pose) else {
                continue;
            };
            let layout = layouts[&pose];
            if pose.gaze() && layout.image_right_iris().is_none() {
                cli!(
                    "replay: {:<16} N/A  reason=468-point mesh has no iris landmarks",
                    pose.label()
                );
                continue;
            }
            let rule = pose.rule();
            let mut l0 = Vec::new();
            let mut l0_signs = Vec::new();
            let mut l1 = Vec::new();
            for &index in rule.channels {
                l0.push(median(&accumulator.raw[index]));
                l0_signs.push(raw_sign(index, rule.l1_sign));
                l1.push(median(&accumulator.channels[index]));
            }
            let mut l2 = Vec::new();
            let mut l3 = Vec::new();
            for &id in rule.params {
                let uid = hosts.plain.registry().uid_of(id);
                let Some(uid) = uid else {
                    continue;
                };
                l2.push(median(
                    accumulator.plain.get(&uid).map_or(&[][..], Vec::as_slice),
                ));
                if with_effects {
                    l3.push(median(
                        accumulator.effects.get(&uid).map_or(&[][..], Vec::as_slice),
                    ));
                }
            }
            let l2_signs = vec![rule.l2_sign; l2.len()];
            let mut layers = vec![
                ("L0", l0.clone(), l0_signs),
                ("L1", l1.clone(), vec![rule.l1_sign; l1.len()]),
                ("L2", l2.clone(), l2_signs.clone()),
            ];
            if with_effects {
                layers.push(("L3", l3.clone(), l2_signs));
            }
            let reasons = check(&layers);
            let ok = reasons.is_empty();
            pass &= ok;
            let l3_text = if with_effects {
                format!(" L3=[{}]", join(&l3))
            } else {
                String::new()
            };
            cli!(
                "replay: {:<16} L0=[{}] L1=[{}] L2=[{}]{} {}",
                pose.label(),
                join(&l0),
                join(&l1),
                join(&l2),
                l3_text,
                if ok { "PASS" } else { "FAIL" }
            );
            for reason in &reasons {
                let key = (pose, reason.clone());
                let count = failures.entry(key).or_insert(0);
                *count += 1;
                if *count >= FAIL_STREAK {
                    cli!(
                        "replay: stopped after {FAIL_STREAK} identical failures for {}; hypothesis={}",
                        pose.label(),
                        hypothesis(reason)
                    );
                    return Err(format!("replay failed for {}", pose.label()).into());
                }
            }
        }
        if pass {
            all_pass = true;
            break;
        }
        if iteration == MAX_ITERATIONS {
            all_pass = false;
        }
    }
    if all_pass {
        cli!("replay: PASS");
        Ok(())
    } else {
        cli!("replay: FAIL after {MAX_ITERATIONS} iterations");
        Err("tracking replay did not converge".into())
    }
}

fn median_u32(values: &[u32]) -> f32 {
    let floats: Vec<f32> = values.iter().map(|&value| value as f32).collect();
    median(&floats)
}

fn join(values: &[f32]) -> String {
    values
        .iter()
        .map(|value| format!("{value:+.3}"))
        .collect::<Vec<_>>()
        .join(",")
}

// Brow and pupil-y metrics move opposite their solved channels; eyelid metrics already agree.
fn raw_sign(index: usize, solved_sign: f32) -> f32 {
    if matches!(index, 0 | 1 | 5) {
        -solved_sign
    } else {
        solved_sign
    }
}

fn check(layers: &[(&str, Vec<f32>, Vec<f32>)]) -> Vec<String> {
    let mut reasons = Vec::new();
    for (layer, values, signs) in layers {
        for (&value, &sign) in values.iter().zip(signs.iter()) {
            if !value.is_finite() {
                reasons.push(format!("{layer} non-finite"));
            } else if sign == 0.0 && value.abs() > EPSILON * 5.0 {
                reasons.push(format!("{layer} moved while neutral"));
            } else if sign != 0.0 && value.signum() != sign && value.abs() > EPSILON {
                reasons.push(format!("{layer} wrong sign"));
            } else if sign != 0.0 && value.abs() <= EPSILON {
                reasons.push(format!("{layer} did not move"));
            }
        }
    }
    reasons.sort();
    reasons.dedup();
    reasons
}

fn hypothesis(reason: &str) -> &'static str {
    if reason.starts_with("L0") {
        "raw landmark metric or landmark layout"
    } else if reason.starts_with("L1") {
        "solver orientation or channel sign"
    } else if reason.starts_with("L2") {
        "sidecar mapping or parameter range"
    } else {
        "idle effect suppression"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(pose: Pose, t: u64) -> RecordedFrame {
        let mut points = vec![[0.5f32, 0.5f32, 0.0f32]; 478];
        let set = |points: &mut Vec<Point>, index: usize, value: Point| points[index] = value;
        set(&mut points, 33, [-0.18, -0.07, -0.50]);
        set(&mut points, 133, [-0.07, -0.07, -0.53]);
        set(&mut points, 159, [-0.13, -0.13, -0.53]);
        set(&mut points, 145, [-0.13, -0.01, -0.52]);
        set(&mut points, 263, [0.18, -0.07, -0.50]);
        set(&mut points, 362, [0.07, -0.07, -0.53]);
        set(&mut points, 386, [0.13, -0.13, -0.53]);
        set(&mut points, 374, [0.13, -0.01, -0.52]);
        for (index, value) in [
            (70, [-0.18, -0.16, -0.50]),
            (63, [-0.13, -0.17, -0.52]),
            (105, [-0.08, -0.16, -0.50]),
            (300, [0.18, -0.16, -0.50]),
            (293, [0.13, -0.17, -0.52]),
            (334, [0.08, -0.16, -0.50]),
        ] {
            set(&mut points, index, value);
        }
        set(&mut points, 61, [-0.10, 0.20, -0.48]);
        set(&mut points, 291, [0.10, 0.20, -0.48]);
        set(&mut points, 13, [0.0, 0.21, -0.50]);
        set(&mut points, 14, [0.0, 0.25, -0.48]);
        set(&mut points, 1, [0.0, 0.04, -0.62]);
        set(&mut points, 152, [0.0, 0.32, -0.50]);
        set(&mut points, 234, [-0.32, 0.0, -0.45]);
        set(&mut points, 454, [0.32, 0.0, -0.45]);
        set(&mut points, 468, [0.10, -0.07, -0.56]);
        for (index, value) in [
            (469, [0.112, -0.07, -0.56]),
            (470, [0.10, -0.058, -0.56]),
            (471, [0.088, -0.07, -0.56]),
            (472, [0.10, -0.082, -0.56]),
            (473, [-0.13, -0.07, -0.56]),
            (474, [-0.118, -0.07, -0.56]),
            (475, [-0.13, -0.058, -0.56]),
            (476, [-0.142, -0.07, -0.56]),
            (477, [-0.13, -0.082, -0.56]),
        ] {
            set(&mut points, index, value);
        }
        let rotate = |points: &mut Vec<Point>, yaw: f32, pitch: f32, roll: f32| {
            let (cy, sy) = (yaw.to_radians().cos(), yaw.to_radians().sin());
            let (cp, sp) = (pitch.to_radians().cos(), pitch.to_radians().sin());
            let (cr, sr) = (roll.to_radians().cos(), roll.to_radians().sin());
            for point in points.iter_mut() {
                let x = cy * point[0] + sy * point[2];
                let z0 = -sy * point[0] + cy * point[2];
                let y = cp * point[1] - sp * z0;
                let z = sp * point[1] + cp * z0;
                *point = [cr * x - sr * y, sr * x + cr * y, z];
            }
        };
        match pose {
            Pose::HeadRight => rotate(&mut points, 10.0, 0.0, 0.0),
            Pose::HeadLeft => rotate(&mut points, -10.0, 0.0, 0.0),
            Pose::HeadUp => rotate(&mut points, 0.0, -10.0, 0.0),
            Pose::HeadDown => rotate(&mut points, 0.0, 10.0, 0.0),
            Pose::TiltRight => rotate(&mut points, 0.0, 0.0, -10.0),
            Pose::TiltLeft => rotate(&mut points, 0.0, 0.0, 10.0),
            Pose::EyesRight => points[468][0] -= 0.03,
            Pose::EyesLeft => points[468][0] += 0.03,
            Pose::EyesUp => points[468][1] -= 0.035,
            Pose::EyesDown => points[468][1] += 0.035,
            Pose::EyesClosed => {
                points[159][1] = points[145][1];
                points[386][1] = points[374][1];
            }
            Pose::BrowsRaised => {
                for index in [70, 63, 105, 300, 293, 334] {
                    points[index][1] -= 0.04;
                }
            }
            Pose::BrowsLowered => {
                for index in [70, 63, 105, 300, 293, 334] {
                    points[index][1] += 0.04;
                }
            }
            Pose::MouthOpen => points[14][1] += 0.06,
            Pose::Smile => {
                points[61][1] -= 0.03;
                points[291][1] -= 0.03;
            }
            Pose::Neutral => {}
        }
        let aspect = 160.0 / 90.0;
        let mapped = points
            .iter()
            .map(|p| [0.5 + p[0] / aspect, 0.5 + p[1], p[2] / aspect])
            .collect::<Vec<_>>();
        RecordedFrame {
            timestamp_us: t * 16_666,
            pose,
            layout: FaceLayout::Mesh478,
            width: 160,
            height: 90,
            mirrored: false,
            points: mapped,
        }
    }

    #[test]
    fn recording_round_trips_every_per_frame_field() {
        let original = frame(Pose::HeadRight, 7);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        write_frame(&mut bytes, &original).unwrap();
        let mut reader = &bytes[..];
        let magic = &mut [0; 8];
        reader.read_exact(magic).unwrap();
        assert_eq!(magic, MAGIC);
        assert_eq!(read_u32(&mut reader).unwrap(), VERSION);
        let decoded = read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(decoded, original);
        assert!(read_frame(&mut reader).unwrap().is_none());
    }

    #[test]
    fn replay_checks_all_layers_without_pose_specific_solver_input() {
        let poses = Pose::ALL;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        for (index, pose) in poses.iter().enumerate() {
            for t in 0..60 {
                write_frame(&mut bytes, &frame(*pose, (index * 60 + t) as u64)).unwrap();
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = root.join("target/argon-tool-test.rec");
        let character = root.join("assets/character/hiyori_vts");
        std::fs::write(&path, bytes).unwrap();
        assert!(
            replay(&path, Some(&character), false).is_ok(),
            "synthetic poses must pass"
        );
        assert!(
            replay(&path, Some(&character), true).is_ok(),
            "synthetic poses must pass with effects"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn wrong_sign_is_rejected_at_layer_one() {
        let layers = [("L1", vec![-1.0], vec![1.0]), ("L2", vec![-1.0], vec![1.0])];
        let reasons = check(&layers);
        assert!(reasons.iter().any(|reason| reason == "L1 wrong sign"));
        assert_eq!(
            hypothesis(&reasons[0]),
            "solver orientation or channel sign"
        );
    }

    #[test]
    fn raw_metric_and_effects_layers_are_judged_separately() {
        let layers = [("L0", vec![-1.0], vec![1.0]), ("L3", vec![1.0], vec![1.0])];
        let reasons = check(&layers);
        assert_eq!(reasons, vec!["L0 wrong sign".to_string()]);
        assert_eq!(
            hypothesis(&reasons[0]),
            "raw landmark metric or landmark layout"
        );
    }

    #[test]
    fn flipped_channel_sign_fails_at_layer_one() {
        let neutral = frame(Pose::Neutral, 0);
        let right = frame(Pose::HeadRight, 1);
        let mut flipped = crate::ort::face::solver::CHANNEL_SIGN;
        flipped[6] = -flipped[6];
        let mut solver = FaceSolver::with_signs(flipped);
        let base = solver
            .solve_detailed(&neutral.points, neutral.width, neutral.height)
            .unwrap()
            .frame
            .values();
        let turned = solver
            .solve_detailed(&right.points, right.width, right.height)
            .unwrap()
            .frame
            .values();
        let l1 = turned[6] - base[6];
        assert!(l1 < 0.0, "flipped yaw sign should be negative: {l1}");
        let layers = [("L1", vec![l1], vec![1.0]), ("L2", vec![0.0], vec![1.0])];
        let reasons = check(&layers);
        assert!(reasons.iter().any(|reason| reason == "L1 wrong sign"));
    }

    #[test]
    fn iteration_and_streak_limits_are_bounded() {
        assert!(std::hint::black_box(MAX_ITERATIONS) <= 12);
        assert_eq!(std::hint::black_box(FAIL_STREAK), 3);
    }
}
