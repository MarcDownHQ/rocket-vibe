//! Creating a channel.

use gpui_kit::*;

pub fn open(
    _create: impl Fn(String, bool, bool, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static,
    _: &mut Window,
    _: &mut App,
) {
}
