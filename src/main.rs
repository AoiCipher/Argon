#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
pub mod background;
pub mod config;
pub mod gpu;
pub mod headless;
pub mod logging;
pub mod model;
pub mod ort;
mod platform;
pub mod renderer;
pub mod settings;
mod tracking_tool;
pub mod ui;
pub mod view;
pub mod window;

use std::error::Error;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if has_cli_flag(&args) {
        attach_console();
    }
    let settings = settings::load_at_startup();
    if settings.debug {
        attach_console();
    }
    logging::enable(settings.debug);
    match app::run(settings, args) {
        Ok(()) => clear_error_log(),
        Err(error) => {
            write_error_log(error.as_ref());
            std::process::exit(1);
        }
    }
}

fn has_cli_flag(args: &[String]) -> bool {
    [
        "--version",
        "--headless",
        "--factory-reset",
        "--list-gpus",
        "--inspect-model",
        "--test-ep",
        "--help",
        "--tracking-record",
        "--tracking-replay",
        "--tracking-jitter",
    ]
    .iter()
    .any(|flag| args.iter().any(|arg| arg == flag))
}

fn error_log_path() -> Option<PathBuf> {
    let mut path = settings::settings_path()?;
    path.set_file_name("argon-error.log");
    Some(path)
}

fn write_error_log(error: &dyn Error) {
    let Some(path) = error_log_path() else {
        return;
    };
    let _ = std::fs::write(path, format!("Argon failed to start: {error}\n"));
}

fn clear_error_log() {
    let Some(path) = error_log_path() else {
        return;
    };
    let _ = std::fs::write(path, "");
}

#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileA, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetStdHandle, STD_ERROR_HANDLE,
        STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };

    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 && AllocConsole() == 0 {
            return;
        }
        reopen(STD_INPUT_HANDLE, b"CONIN$\0", GENERIC_READ | GENERIC_WRITE);
        reopen(STD_OUTPUT_HANDLE, b"CONOUT$\0", GENERIC_WRITE);
        reopen(STD_ERROR_HANDLE, b"CONOUT$\0", GENERIC_WRITE);
    }

    unsafe fn reopen(kind: STD_HANDLE, name: &[u8], access: u32) {
        let handle = unsafe {
            CreateFileA(
                name.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return;
        }
        let previous = unsafe { GetStdHandle(kind) };
        if unsafe { SetStdHandle(kind, handle) } != 0
            && !previous.is_null()
            && previous != INVALID_HANDLE_VALUE
        {
            let _ = unsafe { CloseHandle(previous) };
        }
    }
}

#[cfg(not(windows))]
fn attach_console() {}
