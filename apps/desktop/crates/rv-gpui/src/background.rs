//! The app running on without its window.

use gpui_kit::{App, Window};

pub fn keep_running() -> bool {
    false
}

pub fn quitting() -> bool {
    false
}

pub fn hide(_: &mut Window, _: &mut App) {}
