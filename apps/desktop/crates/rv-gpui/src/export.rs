//! A room written to a file.

use gpui_kit::*;
use rv_core::native::crypto::enrollment::rooms::messages::Access;
use rv_core::provider::Chat;

pub fn start(_: Chat, _rid: &str, _title: &str, _access: Option<Access>, _: &mut Window, _: &mut App) {}
