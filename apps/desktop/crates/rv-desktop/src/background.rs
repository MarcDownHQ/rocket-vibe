//! Whether closing the window leaves the app running, on Windows and macOS.
//! On Linux, closing quits: its desktops agree on no tray.

use std::path::PathBuf;

pub const SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

fn off_file() -> PathBuf {
    glib::user_config_dir().join("rocket-vibe-rs").join("quit-on-close")
}

/// Whether closing the window leaves the app running.
pub fn keep_running() -> bool {
    SUPPORTED && !off_file().exists()
}

pub fn set_keep_running(on: bool) {
    if on {
        let _ = std::fs::remove_file(off_file());
    } else if let Some(dir) = off_file().parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(off_file(), "");
    }
}
