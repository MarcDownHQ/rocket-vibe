//! Translations under messages.

use gpui_kit::*;
use rv_core::store::MessageRow;

use crate::rows::RowCx;

/// The translation shown under a message, if one is.
pub fn under(_: &MessageRow, _: &RowCx, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// The messages on screen changed: those of a room translated by itself are asked.
pub fn visible(_rows: &[MessageRow], _cx: &mut App) {}

/// The account's translations and choices, once it is signed out.
pub fn forget(_: &rv_core::session::SessionInfo) {}

/// The settings' page: the provider, its address and key, the custom actions.
pub fn settings(_: &rv_core::session::SessionInfo, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Empty).into()
}
