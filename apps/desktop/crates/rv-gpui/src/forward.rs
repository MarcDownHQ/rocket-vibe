//! The rooms a message can be forwarded to.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_core::store::RoomRow;

use crate::room_picker::{self, Kind};

pub fn open(
    session: Arc<Session>,
    rooms: Vec<RoomRow>,
    picked: impl Fn(&str, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let kind = Kind {
        title: "forward.title",
        placeholder: "forward.placeholder",
        none: "forward.none",
        matches: rv_core::rooms::forward_targets,
        walks: false,
    };
    room_picker::open(kind, Chat::Legacy(session), rooms, picked, window, cx);
}
