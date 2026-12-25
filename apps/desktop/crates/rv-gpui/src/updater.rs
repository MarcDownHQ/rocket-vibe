//! New versions of the app.

use gpui_kit::App;
use rv_core::update::Release;

pub fn startup(_: &mut App) {}

pub fn automatic() -> bool {
    true
}

pub fn set_automatic(_: bool) {}

/// The newer release, if any, even when dismissed.
pub async fn check() -> Result<Option<Release>, String> {
    Ok(None)
}

/// Offers a release in the window.
pub fn present(_: Release, _: &mut App) {}
