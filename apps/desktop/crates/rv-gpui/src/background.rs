//! The app running on without its window.

use gpui_kit::{App, Window};

pub const SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

pub fn keep_running() -> bool {
    false
}

pub fn quitting() -> bool {
    false
}

pub fn hide(_: &mut Window, _: &mut App) {}

pub fn set_keep_running(_: bool, _: &mut App) {}
