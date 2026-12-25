//! The files of a room.

use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::room_files::RoomFile;

use crate::chat::ChatPage;

pub fn open(
    _: &mut ChatPage,
    _: Chat,
    _rid: &str,
    _files: Option<Vec<RoomFile>>,
    _exports: bool,
    _: &mut Window,
    _: &mut Context<ChatPage>,
) {
}
