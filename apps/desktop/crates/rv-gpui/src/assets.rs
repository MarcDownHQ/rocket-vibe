//! The icons the interface draws and the app's own pictures.

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};

use gpui_kit::assets::{AllAssets, IconName};
use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, RenderImage, Result, SharedString};
use image::RgbaImage;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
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
