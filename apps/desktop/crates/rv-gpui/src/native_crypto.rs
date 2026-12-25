//! The encryption page of a Vibez account: its root, devices and recovery.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::native::NativeSession;

use crate::form::Host;

pub fn page(_: &Host, _: Arc<NativeSession>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Empty).into()
}
