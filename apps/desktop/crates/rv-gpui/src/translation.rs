//! Translations under messages.

use gpui_kit::*;
use rv_core::session::SessionInfo;
use rv_core::store::MessageRow;

use crate::rows::RowCx;
use crate::ui::MenuItem;

/// The translation shown under a message, if one is.
pub fn under(_: &MessageRow, _: &RowCx, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// What a message's menu offers: Translate and the account's own actions.
pub fn menu(_: &SessionInfo, _: &MessageRow, _: &mut App) -> Vec<MenuItem> {
    Vec::new()
}

/// The messages on screen changed: those of a room translated by itself are asked.
pub fn visible(_rows: &[MessageRow], _cx: &mut App) {}

/// What a room's information says of its translation: its rules, to stop them.
pub fn room_controls(_: &SessionInfo, _rid: &str, _: &mut App) -> Option<AnyView> {
    None
}

/// The account's translations and choices, once it is signed out.
pub fn forget(_: &SessionInfo) {}
