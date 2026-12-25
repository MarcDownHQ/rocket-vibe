//! The threads of a room.

use gpui_kit::*;
use rv_core::session::Session;
use std::sync::Arc;

pub fn open(
    _: Arc<Session>,
    _rid: &str,
    _picked: impl Fn(&str, &mut Window, &mut App) + 'static,
    _: &mut Window,
    _: &mut App,
) {
}
