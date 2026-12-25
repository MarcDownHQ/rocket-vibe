//! The server's administration, and reports to it.

use gpui_kit::*;
use rv_core::admin::Admin;

pub enum ReportTarget {
    Message(String),
    User(String),
}

pub fn open(_: Admin, _: &mut Window, _: &mut App) {}

pub fn report(_: Admin, _: ReportTarget, _: &mut Window, _: &mut App) {}
