use super::state::{RESTART_SETTLE, publish};
use super::status::Notify;
use super::*;
use crate::model::TrackingFrame;
use crate::ort::face::SolvedFrame;
use crate::ort::source::fake::{Control, FakeCamera};
use crate::ort::source::{Frame, StartRequest};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct FakeInference(Arc<AtomicUsize>);
impl Inference for FakeInference {
    fn run(&mut self, _frame: &Frame) -> SolvedFrame {
        SolvedFrame {
            landmarks: Some(vec![[0.5, 0.5]]),
            frame: TrackingFrame::debug(0.0),
            solve_us: 42,
            solved: true,
            raw: [0.5; 12],
            filtered: [0.5; 12],
            eye_ratio: 0.56,
            gate_stats: Default::default(),
        }
    }
    fn provider(&self) -> &str {
        "fake"
    }
}
impl Drop for FakeInference {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct Fixture {
    service: CameraService,
    control: Control,
    notifications: Arc<AtomicUsize>,
    sessions_dropped: Arc<AtomicUsize>,
}

impl Fixture {
    fn new() -> Self {
        Self::with_shutdown_wait(Duration::from_secs(5))
    }

    /// A short wait is only for the test that asserts shutdown stays bounded.
    fn with_shutdown_wait(shutdown_wait: Duration) -> Self {
        let control = Control::default();
        let owner_control = control.clone();
        let notifications = Arc::new(AtomicUsize::new(0));
        let output = notifications.clone();
        let sessions_dropped = Arc::new(AtomicUsize::new(0));
        let dropped = sessions_dropped.clone();
        let service = CameraService::spawn_with_limits(
            move || FakeCamera::new(owner_control),
            move || Ok(Box::new(FakeInference(dropped.clone()))),
            move |signal| {
                if matches!(signal, Signal::Data) {
                    output.fetch_add(1, Ordering::SeqCst);
                }
            },
            Duration::from_millis(20),
            shutdown_wait,
        );
        Self {
            service,
            control,
            notifications,
            sessions_dropped,
        }
    }

    fn start(&self) -> u64 {
        let generation = self.service.start(request()).unwrap();
        wait(|| {
            let status = self.service.status();
            status.generation == generation && matches!(status.state, State::Running { .. })
        });
        generation
    }

    fn frames(&self, count: usize) {
        self.control.update(|state| state.permits += count);
    }

    fn stop(&self) {
        self.service.stop().unwrap();
        self.frames(1);
        wait(|| matches!(self.service.status().state, State::Stopped));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert!(
            shutdown_answered(&self.service, &self.control),
            "test owner did not exit"
        );
    }
}

/// The owner only reads commands between frames, and a frame needs a permit.
/// Keep feeding permits until it answers, or a command queued while the owner
/// waits can starve and the shutdown/reload times out.
fn shutdown_answered(service: &CameraService, control: &Control) -> bool {
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = done.clone();
    let feeder_control = control.clone();
    let feeder = std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            feeder_control.update(|state| state.permits += 10);
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let exited = service.shutdown();
    done.store(true, Ordering::Relaxed);
    let _ = feeder.join();
    exited
}

/// Same starvation rule as shutdown: a reload queued while the owner waits for
/// a permit needs permits to be delivered before it can answer.
fn reload_answered(service: &CameraService, control: &Control) -> Result<(), String> {
    let reply = service.reload();
    loop {
        control.update(|state| state.permits += 1);
        match reply.recv_timeout(Duration::from_millis(50)) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                panic!("reload reply channel closed")
            }
        }
    }
}

fn request() -> StartRequest {
    StartRequest {
        index: 0,
        width: 640,
        height: 480,
        fps: 30,
        format: "YUYV".into(),
    }
}

fn wait(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_millis(500);
    while !condition() {
        assert!(Instant::now() < deadline, "condition timed out");
        std::thread::yield_now();
    }
}

/// The handoff slot is deliberately nonblocking; retry outside the owner's lock.
fn tracking(service: &CameraService) -> Tracking {
    loop {
        if let Some(value) = service.tracking() {
            return value;
        }
        std::thread::yield_now();
    }
}

#[test]
fn start_run_stop_and_repeated_stop_release_once_in_order() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture
            .service
            .list_devices()
            .recv_timeout(Duration::from_millis(100))
            .unwrap()
            .unwrap()
            .len(),
        1
    );
    fixture.start();
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    fixture.stop();
    fixture.service.stop().unwrap();
    fixture
        .service
        .list_devices()
        .recv_timeout(Duration::from_millis(100))
        .unwrap()
        .unwrap();
    assert_eq!(fixture.control.0.0.lock().unwrap().closes, 1);
    assert_eq!(fixture.sessions_dropped.load(Ordering::SeqCst), 1);
    let shared = fixture.service.0.shared.lock().unwrap();
    let states: Vec<_> = shared.history.iter().map(|(_, state)| state).collect();
    assert!(matches!(states[0], State::Stopped));
    assert!(matches!(states[1], State::Starting));
    assert!(matches!(states[2], State::Running { .. }));
    assert!(matches!(states[3], State::Stopping));
    assert!(matches!(states[4], State::Stopped));
}

#[test]
fn state_transitions_notify_ui_on_start_failure_and_stop() {
    let fixture = Fixture::new();
    fixture
        .control
        .update(|state| state.open_error = Some("camera unavailable".into()));
    fixture.service.start(request()).unwrap();
    wait(|| matches!(fixture.service.status().state, State::Failed { .. }));
    assert!(fixture.notifications.load(Ordering::SeqCst) >= 4);

    fixture.control.update(|state| state.open_error = None);
    fixture.notifications.store(0, Ordering::SeqCst);
    fixture.start();
    assert!(fixture.notifications.load(Ordering::SeqCst) >= 2);

    fixture.notifications.store(0, Ordering::SeqCst);
    fixture.stop();
    assert!(fixture.notifications.load(Ordering::SeqCst) >= 2);
}

#[test]
fn restart_discards_the_old_generations_completed_read() {
    let fixture = Fixture::new();
    let old = fixture.start();
    fixture.control.wait(|state| state.reads == 1);
    let new = fixture.service.start(request()).unwrap();
    assert!(new > old);
    fixture.frames(1);
    wait(|| fixture.service.status().generation == new);
    assert!(fixture.service.tracking().is_none());
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    assert!(
        fixture
            .service
            .tracking()
            .is_some_and(|tracking| tracking.generation == new)
    );
    fixture.stop();
    let state = fixture.control.0.0.lock().unwrap();
    assert_eq!((state.opens, state.closes), (2, 2));
}

#[test]
fn restart_settles_at_least_one_second_since_the_last_close() {
    let fixture = Fixture::new();
    fixture.start();
    fixture.frames(1);
    fixture.stop();
    let closed_at = Instant::now();
    // Start immediately after the close; the settle delay must gate the reopen
    // so the second open happens no sooner than RESTART_SETTLE after the close.
    fixture.service.start(request()).unwrap();
    // Poll the fake's open counter directly (no Condvar timeout that can flake
    // under a loaded test harness).
    let deadline = Instant::now() + Duration::from_millis(500);
    while fixture.control.0.0.lock().unwrap().opens < 2 {
        assert!(Instant::now() < deadline, "camera never reopened");
        std::thread::yield_now();
    }
    let waited = closed_at.elapsed();
    assert!(
        waited >= RESTART_SETTLE,
        "reopened after only {waited:?}, expected at least {RESTART_SETTLE:?}"
    );
    fixture.frames(1);
    wait(|| matches!(fixture.service.status().state, State::Running { .. }));
    fixture.stop();
    let state = fixture.control.0.0.lock().unwrap();
    assert_eq!(state.opens, 2);
}

#[test]
fn settle_delay_honors_a_pending_stop() {
    let fixture = Fixture::new();
    fixture.start();
    fixture.frames(1);
    fixture.stop();
    // Request a start (the owner will sit in its settle wait) and then stop it.
    // The pending stop must interrupt the settle wait: the service ends Stopped
    // and the cancelled start never opens the camera a second time.
    fixture.service.start(request()).unwrap();
    fixture.service.stop().unwrap();
    wait(|| matches!(fixture.service.status().state, State::Stopped));
    // Give the settle window time to elapse; the cancelled start must never open.
    std::thread::sleep(RESTART_SETTLE + Duration::from_millis(20));
    let state = fixture.control.0.0.lock().unwrap();
    assert_eq!(state.opens, 1, "cancelled start reopened the camera");
    drop(state);
}

#[test]
fn one_hundred_cycles_release_camera_sessions_and_owner_thread() {
    let fixture = Fixture::new();
    for _ in 0..100 {
        fixture.start();
        fixture.frames(1);
        wait(|| fixture.service.tracking().is_some());
        fixture.stop();
    }
    let state = fixture.control.0.0.lock().unwrap();
    assert_eq!((state.opens, state.closes), (100, 100));
    drop(state);
    assert_eq!(fixture.sessions_dropped.load(Ordering::SeqCst), 100);
    assert!(fixture.service.shutdown());
    assert!(fixture.service.0.thread.lock().unwrap().is_none());
}

#[test]
fn failures_release_and_clear_without_reconnecting() {
    let fixture = Fixture::new();
    fixture
        .control
        .update(|state| state.open_error = Some("open denied".into()));
    fixture.service.start(request()).unwrap();
    wait(|| {
        matches!(
            fixture.service.status().state,
            State::Failed {
                kind: FailureKind::OpenFailed,
                ..
            }
        )
    });
    assert!(fixture.service.tracking().is_none());
    fixture.control.update(|state| state.open_error = None);
    for (message, kind) in [
        ("read failed", FailureKind::ReadError),
        ("device removed (0xC00D3EA2)", FailureKind::DeviceLost),
    ] {
        let next = fixture.control.0.0.lock().unwrap().reads + 2;
        fixture
            .control
            .update(|state| state.read_error = Some((next, message.into())));
        fixture.service.subscribe_preview(true);
        fixture.start();
        fixture.frames(1);
        wait(|| fixture.service.tracking().is_some());
        fixture.frames(1);
        wait(
            || matches!(fixture.service.status().state, State::Failed { kind: current, .. } if current == kind),
        );
        assert!(fixture.service.tracking().is_none());
        assert!(fixture.service.consume_notification().is_none());
        assert!(fixture.control.0.0.lock().unwrap().closed);
    }
    let state = fixture.control.0.0.lock().unwrap();
    assert_eq!((state.opens, state.closes), (2, 2));
}

#[test]
fn inference_setup_failure_releases_open_camera() {
    let control = Control::default();
    let owner = control.clone();
    let service = CameraService::spawn(
        move || FakeCamera::new(owner),
        || Err("missing model".into()),
        |_| {},
    );
    service.start(request()).unwrap();
    wait(|| {
        matches!(
            service.status().state,
            State::Failed {
                kind: FailureKind::InferenceSetupFailed,
                ..
            }
        )
    });
    assert_eq!(control.0.0.lock().unwrap().closes, 1);
    assert!(service.shutdown());
}

#[test]
fn blocked_read_reports_not_responding_and_shutdown_is_bounded() {
    let fixture = Fixture::with_shutdown_wait(Duration::from_millis(30));
    fixture.start();
    fixture.control.wait(|state| state.reads == 1);
    {
        let mut shared = fixture.service.0.shared.lock().unwrap();
        shared.frame_completed = Some(Instant::now() - Duration::from_millis(25));
    }
    assert!(fixture.service.status().not_responding);
    let started = Instant::now();
    assert!(!fixture.service.shutdown());
    assert!(started.elapsed() < Duration::from_millis(200));
    assert!(fixture.service.0.thread.lock().unwrap().is_some());
    assert!(fixture.service.start(request()).is_err());
    fixture.frames(1);
    assert!(fixture.service.shutdown());
    assert!(fixture.service.0.thread.lock().unwrap().is_none());
}

#[test]
fn later_frame_clears_not_responding_and_delays_are_controlled() {
    let fixture = Fixture::new();
    fixture
        .control
        .update(|state| state.delay = Duration::from_millis(2));
    fixture.start();
    fixture.control.wait(|state| state.reads == 1);
    fixture.service.0.shared.lock().unwrap().frame_completed =
        Some(Instant::now() - Duration::from_millis(25));
    assert!(fixture.service.status().not_responding);
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    assert!(!fixture.service.status().not_responding);
}

#[test]
fn preview_subscription_and_reopening_do_not_control_tracking() {
    let fixture = Fixture::new();
    fixture.start();
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    assert!(fixture.service.consume_notification().is_none());
    for sequence in 2..=5 {
        let subscribed = sequence % 2 == 0;
        fixture.service.subscribe_preview(subscribed);
        fixture.frames(1);
        wait(|| {
            fixture
                .service
                .tracking()
                .is_some_and(|tracking| tracking.sequence == sequence)
        });
        let frame = fixture.service.consume_notification();
        assert_eq!(frame.is_some(), subscribed);
        if let Some(frame) = frame {
            assert_eq!(frame.frame.sequence, sequence);
        }
    }
    assert_eq!(fixture.control.0.0.lock().unwrap().opens, 1);
}

#[test]
fn stop_clears_both_slots_and_stale_publish_is_rejected() {
    let fixture = Fixture::new();
    fixture.service.subscribe_preview(true);
    let generation = fixture.start();
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    fixture.stop();
    let notify: Notify = Arc::new(|_| panic!("stale notification"));
    publish(
        &fixture.service.0.shared,
        generation,
        Frame {
            width: 2,
            height: 2,
            pixels: super::super::source::PixelFormat::Rgba8,
            sequence: 99,
            timestamp: Instant::now(),
            rgba: vec![0; 16],
        },
        SolvedFrame {
            landmarks: None,
            frame: TrackingFrame::default(),
            solve_us: 0,
            solved: false,
            raw: [0.0; 12],
            filtered: [0.0; 12],
            eye_ratio: 0.0,
            gate_stats: Default::default(),
        },
        "stale",
        &notify,
    );
    assert!(fixture.service.tracking().is_none());
    assert!(fixture.service.consume_notification().is_none());
}

#[test]
fn notifications_coalesce_until_consumed_and_fps_is_measured() {
    let fixture = Fixture::new();
    fixture.start();
    fixture.notifications.store(0, Ordering::SeqCst);
    fixture.frames(40);
    wait(|| {
        fixture
            .service
            .tracking()
            .is_some_and(|tracking| tracking.sequence == 40)
    });
    // One coalesced frame notification plus one for the measured-fps state change.
    assert_eq!(fixture.notifications.load(Ordering::SeqCst), 2);
    assert!(matches!(
        fixture.service.status().state,
        State::Running {
            measured_fps: Some(_),
            ..
        }
    ));
    fixture.service.consume_notification();
    fixture.notifications.store(0, Ordering::SeqCst);
    fixture.frames(1);
    wait(|| fixture.notifications.load(Ordering::SeqCst) == 1);
}

#[test]
fn solved_frame_is_published_with_the_landmarks() {
    let fixture = Fixture::new();
    fixture.start();
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    let tracking = tracking(&fixture.service);
    assert!(tracking.frame.active);
    assert_eq!(tracking.landmarks.as_ref().unwrap().len(), 1);
    assert_eq!(tracking.solve_us, 42, "solver timing reaches the handoff");
    fixture.stop();
}

#[test]
fn tracking_slot_never_waits_for_the_owner() {
    let fixture = Fixture::new();
    fixture.start();
    fixture.frames(1);
    wait(|| fixture.service.tracking().is_some());
    let guard = fixture.service.0.shared.lock().unwrap();
    let started = Instant::now();
    assert!(fixture.service.tracking().is_none());
    assert!(
        started.elapsed() < Duration::from_millis(20),
        "tracking read waited for a busy slot"
    );
    drop(guard);
    fixture.stop();
}

#[test]
fn no_face_publishes_an_inactive_frame() {
    struct NoFace;
    impl Inference for NoFace {
        fn run(&mut self, _frame: &Frame) -> SolvedFrame {
            SolvedFrame {
                landmarks: None,
                frame: TrackingFrame::default(),
                solve_us: 0,
                solved: false,
                raw: [0.0; 12],
                filtered: [0.0; 12],
                eye_ratio: 0.0,
                gate_stats: Default::default(),
            }
        }
        fn provider(&self) -> &str {
            "no-face"
        }
    }

    let control = Control::default();
    let owner = control.clone();
    let service = CameraService::spawn(
        move || FakeCamera::new(owner),
        || Ok(Box::new(NoFace)),
        |_| {},
    );
    service.start(request()).unwrap();
    control.update(|state| state.permits += 1);
    wait(|| service.tracking().is_some());
    let tracking = tracking(&service);
    assert!(!tracking.frame.active);
    assert!(tracking.landmarks.is_none());
    assert!(shutdown_answered(&service, &control));
}

#[test]
fn reload_replaces_inference_without_reopening_the_camera() {
    let control = Control::default();
    let owner = control.clone();
    let provider = Arc::new(AtomicUsize::new(0));
    let service_provider = provider.clone();
    let service = CameraService::spawn(
        move || FakeCamera::new(owner),
        move || {
            let index = service_provider.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(FakeInference(Arc::new(AtomicUsize::new(index)))))
        },
        |_| {},
    );
    let generation = service.start(request()).unwrap();
    control.update(|state| state.permits += 2);
    wait(|| service.tracking().is_some());
    assert_eq!(reload_answered(&service, &control), Ok(()));
    assert_eq!(service.status().generation, generation);
    assert!(matches!(service.status().state, State::Running { .. }));
    control.update(|state| state.permits += 1);
    wait(|| {
        service
            .tracking()
            .is_some_and(|tracking| tracking.sequence > 1)
    });
    assert_eq!(reload_answered(&service, &control), Ok(()));
    control.update(|state| state.permits += 1);
    let state = control.0.0.lock().unwrap();
    assert_eq!((state.opens, state.closes), (1, 0));
    assert_eq!(provider.load(Ordering::SeqCst), 3);
}

#[test]
fn failed_reload_keeps_the_previous_inference_running() {
    let control = Control::default();
    let owner = control.clone();
    let attempts = Arc::new(AtomicUsize::new(0));
    let service = CameraService::spawn(
        move || FakeCamera::new(owner),
        move || {
            let attempt = attempts.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                Ok(Box::new(FakeInference(attempts.clone())))
            } else {
                Err("cannot load the new model".into())
            }
        },
        |_| {},
    );
    let generation = service.start(request()).unwrap();
    control.update(|state| state.permits += 2);
    wait(|| service.tracking().is_some());
    assert_eq!(
        reload_answered(&service, &control),
        Err("cannot load the new model".into())
    );
    control.update(|state| state.permits += 1);
    wait(|| {
        service
            .tracking()
            .is_some_and(|tracking| tracking.sequence > 1)
    });
    assert_eq!(service.status().generation, generation);
    assert!(matches!(service.status().state, State::Running { .. }));
    assert!(shutdown_answered(&service, &control));
}

// Ignored hardware test helpers. These env vars are test-only knobs for the
// maintainer's manual camera check, not application configuration.
fn hardware_service() -> CameraService {
    let stored = match std::env::var("ARGON_M3B_PLAN").as_deref() {
        Ok("cpu") => "cpu".into(),
        Ok("directml") => "directml:0".into(),
        _ => "auto".into(),
    };
    let runtime = crate::ort::runtime::RuntimeChoice::new(stored, crate::gpu::detect(), None);
    crate::ort::camera_service(
        std::sync::Arc::new(std::sync::Mutex::new(None)),
        runtime,
        false,
        false,
        crate::settings::Settings::default(),
        |_| {},
    )
}

#[test]
#[ignore = "needs the real camera; run with --ignored --nocapture"]
fn hardware_cycles_release_camera_sessions_and_memory() {
    let cycles: usize = std::env::var("ARGON_M3B_CYCLES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100);
    let pause = Duration::from_millis(
        std::env::var("ARGON_M3B_PAUSE_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(500),
    );
    let service = hardware_service();
    let request = StartRequest {
        index: 0,
        width: 640,
        height: 480,
        fps: 30,
        format: "YUYV".into(),
    };
    for cycle in 0..cycles {
        let generation = service.start(request.clone()).expect("start failed");
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let status = service.status();
            assert!(
                Instant::now() < deadline,
                "cycle {cycle}: never reached Running"
            );
            if status.generation == generation && matches!(status.state, State::Running { .. }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while service
            .tracking()
            .map(|tracking| tracking.generation != generation)
            .unwrap_or(true)
        {
            assert!(
                Instant::now() < deadline,
                "cycle {cycle}: no tracking frame"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        println!(
            "cycle {cycle}: tracking sequence {}",
            tracking(&service).sequence
        );
        service.stop().expect("stop failed");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !matches!(service.status().state, State::Stopped) {
            assert!(
                Instant::now() < deadline,
                "cycle {cycle}: never reached Stopped"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        if pause > Duration::ZERO {
            std::thread::sleep(pause);
        }
    }
    assert!(service.shutdown(), "owner thread did not exit");
}
