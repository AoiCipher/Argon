//! One sink for non-CLI diagnostics. Before `debug` is known, messages are
//! buffered; with `debug = false` they are never written anywhere.

use std::fmt;
use std::fs::File;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static BUFFER: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOG_FILE: Mutex<Option<File>> = Mutex::new(None);
#[cfg(test)]
static TEST_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn enable(debug: bool) {
    ENABLED.store(debug, Ordering::Release);
    READY.store(true, Ordering::Release);
    if !debug {
        BUFFER.lock().unwrap().clear();
        return;
    }
    if let Some(path) = std::env::var_os("ARGON_LOG_FILE")
        && let Ok(file) = File::create(path)
    {
        *LOG_FILE.lock().unwrap() = Some(file);
    }
    let pending = std::mem::take(&mut *BUFFER.lock().unwrap());
    for message in pending {
        emit(message);
    }
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub(crate) fn emit(message: impl AsRef<str>) {
    let message = message.as_ref();
    if ENABLED.load(Ordering::Acquire) {
        eprintln!("{message}");
        if let Some(file) = LOG_FILE.lock().unwrap().as_mut() {
            let _ = writeln!(file, "{message}");
            let _ = file.flush();
        }
    } else if !READY.load(Ordering::Acquire) {
        BUFFER.lock().unwrap().push(message.to_owned());
    }
}

/// Output of CLI utility flags. Unlike diagnostics this always writes to the
/// terminal, including when `debug = false`.
pub(crate) fn cli(message: impl AsRef<str>) {
    println!("{}", message.as_ref());
}

/// Optional line trace for timing checks. Only a debug session with an explicit
/// output path opens a file.
pub(crate) struct Trace {
    file: Option<File>,
}

impl Trace {
    pub(crate) fn from_env(enabled: bool, key: &str) -> Self {
        let file = enabled
            .then(|| std::env::var_os(key))
            .flatten()
            .and_then(|path| File::create(path).ok());
        Self { file }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.file.is_some()
    }

    pub(crate) fn line(&mut self, line: fmt::Arguments<'_>) {
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }
}

pub(crate) fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[macro_export]
macro_rules! diag {
    ($($arg:tt)*) => {
        $crate::logging::emit(format!($($arg)*))
    };
}

/// Output of CLI utility flags. Always reaches the terminal, even when debug is off.
#[macro_export]
macro_rules! cli {
    ($($arg:tt)*) => {
        $crate::logging::cli(format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_false_emits_nothing_and_buffers_until_cleared() {
        let _guard = TEST_LOCK.lock().unwrap();
        ENABLED.store(false, Ordering::Release);
        READY.store(false, Ordering::Release);
        BUFFER.lock().unwrap().clear();
        diag!("silent {}", 7);
        assert_eq!(BUFFER.lock().unwrap().as_slice(), &["silent 7".to_owned()]);
        BUFFER.lock().unwrap().clear();
    }

    #[test]
    fn enabling_flushes_buffer_and_later_messages() {
        let _guard = TEST_LOCK.lock().unwrap();
        ENABLED.store(false, Ordering::Release);
        READY.store(false, Ordering::Release);
        BUFFER.lock().unwrap().clear();
        diag!("buffered");
        enable(true);
        assert!(BUFFER.lock().unwrap().is_empty());
        ENABLED.store(false, Ordering::Release);
        READY.store(false, Ordering::Release);
    }

    #[test]
    fn debug_false_after_startup_drops_instead_of_buffering() {
        let _guard = TEST_LOCK.lock().unwrap();
        enable(false);
        diag!("dropped");
        assert!(BUFFER.lock().unwrap().is_empty());
        READY.store(false, Ordering::Release);
    }
}
