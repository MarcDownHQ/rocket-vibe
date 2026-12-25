//! The icons the interface draws and the app's own pictures.

use std::borrow::Cow;

use gpui_kit::assets::{AllAssets, IconName};
use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, Result, SharedString};

pub struct Assets;

/// The icon set only has an outlined triangle.
const PLAY: &str = "icons/play-filled.svg";

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == PLAY {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/play.svg"))));
        }
        AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        AllAssets.list(path)
    }
}

pub fn icon(name: IconName) -> Icon {
    Icon::empty().path(name.path())
}

pub fn play() -> Icon {
    Icon::empty().path(PLAY)
}
