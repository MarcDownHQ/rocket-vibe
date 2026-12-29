//! The icons the interface draws and the app's own pictures.

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

use gpui_kit::assets::{AllAssets, IconName};
use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, RenderImage, Result, SharedString};
use image::RgbaImage;

pub struct Assets;

/// The icon set only has an outlined triangle.
const PLAY: &str = "icons/play-filled.svg";

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == PLAY {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/play.svg"))));
        }
        if let Some(tab) = path.strip_prefix("emoji-tabs/") {
            let bytes: &'static [u8] = match tab {
                "recent" => include_bytes!("../../../../mobile/assets/icons/emoji-recent.svg"),
                "people" => include_bytes!("../../../../mobile/assets/icons/emoji-people.svg"),
                "nature" => include_bytes!("../../../../mobile/assets/icons/emoji-nature.svg"),
                "activity" => include_bytes!("../../../../mobile/assets/icons/emoji-activities.svg"),
                "travel" => include_bytes!("../../../../mobile/assets/icons/emoji-travel.svg"),
                "food" => include_bytes!("../../../../mobile/assets/icons/emoji-food.svg"),
                "objects" => include_bytes!("../../../../mobile/assets/icons/emoji-objects.svg"),
                "symbols" => include_bytes!("../../../../mobile/assets/icons/emoji-symbols.svg"),
                "flags" => include_bytes!("../../../../mobile/assets/icons/emoji-flags.svg"),
                "server" => include_bytes!("../../../../mobile/assets/icons/network-server.svg"),
                _ => return Ok(None),
            };
            return Ok(Some(Cow::Borrowed(bytes)));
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

static APP_ICON: LazyLock<Arc<RgbaImage>> = LazyLock::new(|| {
    let png = include_bytes!("../../../data/icons/hicolor/128x128/apps/com.rocketvibe.app.png");
    Arc::new(image::load_from_memory(png).map(|icon| icon.into_rgba8()).unwrap_or_default())
});

static APP_PICTURE: LazyLock<Arc<RenderImage>> =
    LazyLock::new(|| crate::media::render_image(APP_ICON.as_ref().clone().into()));

/// The app's icon, as a window takes it.
pub fn app_icon() -> Arc<RgbaImage> {
    APP_ICON.clone()
}

/// The app's icon, as the interface draws it.
pub fn app_picture() -> Arc<RenderImage> {
    APP_PICTURE.clone()
}

pub fn play() -> Icon {
    Icon::empty().path(PLAY)
}
