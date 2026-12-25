//! Discussions: starting one from a message or from its room.

use gpui_kit::*;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use std::sync::Arc;

pub fn create(
    _: Arc<Session>,
    _rid: &str,
    _source: Option<&MessageRow>,
    _created: impl Fn(Option<&str>, &mut Window, &mut App) + 'static,
    _: &mut Window,
    _: &mut App,
) {
}
