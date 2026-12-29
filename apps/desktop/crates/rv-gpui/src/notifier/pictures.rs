//! The pictures a notification shows beside its text, as files the system reads.

use std::path::Path;
use std::sync::Arc;

use image::imageops::FilterType;
use rv_core::notify::Incoming;
use rv_core::session::Session;
pub use rv_desktop::notifications::Pictures;

/// The notification's pictures, fetched with the session's credentials.
pub async fn fetch(session: Arc<Session>, incoming: &Incoming) -> Pictures {
    rv_desktop::notifications::pictures::fetch(session, incoming, write_png).await
}

/// Decoded, scaled into `size`×`size` and written as PNG.
fn write_png(bytes: &[u8], size: u32, file: &Path) -> Option<()> {
    let picture = image::load_from_memory(bytes).ok()?.resize(size, size, FilterType::Triangle);
    std::fs::create_dir_all(file.parent()?).ok()?;
    picture.save_with_format(file, image::ImageFormat::Png).ok()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_picture_is_scaled_into_its_box() {
        let dir = std::env::temp_dir().join(format!("rv-gpui-pictures-{}", std::process::id()));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(400, 1000).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let file = dir.join("tall.png");
        write_png(bytes.get_ref(), 128, &file).unwrap();
        assert_eq!(image::image_dimensions(&file).unwrap(), (51, 128));
        assert!(write_png(b"not a picture", 128, &dir.join("bad.png")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
