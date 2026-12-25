//! The workflows of a Vibez account.

use super::*;

pub(super) fn page(_: &Host, _: Arc<NativeSession>, _: bool, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Empty).into()
}
