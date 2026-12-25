//! The number on the app's icon.

use std::collections::HashSet;

use gpui_kit::App;
use rv_core::rooms::Badge;

pub fn set(_: Badge, _: &mut App) {}

pub fn set_open(_key: Option<String>, _: &mut App) {}

pub fn set_account(_key: &str, _: Option<Badge>, _: &mut App) {}

pub fn set_muted(_keys: HashSet<String>, _: &mut App) {}
