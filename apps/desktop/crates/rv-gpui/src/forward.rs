//! The rooms a message can be forwarded to.

use gpui_kit::*;
use rv_core::session::Session;
use rv_core::store::RoomRow;
use std::sync::Arc;

pub fn open(
    _: Arc<Session>,
    _rooms: Vec<RoomRow>,
    _picked: impl Fn(&str, &mut Window, &mut App) + 'static,
    _: &mut Window,
    _: &mut App,
) {
}
