//! What concerns me in every account: mentions, replies, reactions.

use gpui_kit::*;
use rv_core::activity::Merged;
use rv_core::session::SessionInfo;

pub struct Target {
    pub account: SessionInfo,
    pub rid: String,
    pub message: Option<String>,
    pub thread: Option<String>,
}

/// The dialog. An entry picked closes it and goes there (`go`).
pub fn open(
    _: Merged<SessionInfo>,
    _go: impl Fn(Target, &mut Window, &mut App) + 'static,
    _: &mut Window,
    _: &mut App,
) {
}
