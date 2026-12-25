//! The search over every stored message.

use gpui_kit::*;
use rv_core::session::Session;
use std::sync::Arc;

pub fn open(
    _: Arc<Session>,
    _picked: impl Fn(&str, &str, Option<&str>, &mut Window, &mut App) + 'static,
    _: &mut Window,
    _: &mut App,
) {
}
