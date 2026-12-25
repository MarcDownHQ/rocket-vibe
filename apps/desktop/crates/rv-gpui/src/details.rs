//! Panels about a room or a person, and the search of a room.

use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::session::Session;
use std::sync::Arc;

use crate::chat::{ChatPage, OpenRoom};

pub mod native_favorites;

pub fn room_info(_: &mut ChatPage, _: &Arc<Session>, _: &OpenRoom, _: &mut Window, _: &mut Context<ChatPage>) {}

pub fn native_room_info(
    _: &mut ChatPage,
    _: &Arc<NativeSession>,
    _rid: &str,
    _: &mut Window,
    _: &mut Context<ChatPage>,
) {
}

pub fn profile(
    _: &mut ChatPage,
    _key: &str,
    _by_id: bool,
    _room: Option<&str>,
    _: &mut Window,
    _: &mut Context<ChatPage>,
) {
}

pub fn search(_: &mut ChatPage, _: Chat, _rid: &str, _: &mut Window, _: &mut Context<ChatPage>) {}
