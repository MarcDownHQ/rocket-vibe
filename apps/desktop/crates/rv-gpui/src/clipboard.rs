//! What GPUI does not do with the clipboard on Linux: a picture put in it, the
//! files a file manager put there.

/// `png` replaces what the clipboard holds.
#[cfg(not(target_os = "linux"))]
pub fn copy_picture(png: Vec<u8>, cx: &mut gpui_kit::App) {
    use gpui_kit::{ClipboardItem, Image, ImageFormat};
    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png)));
}

#[cfg(target_os = "linux")]
pub fn copy_picture(png: Vec<u8>, _: &mut gpui_kit::App) {
    use arboard::SetExtLinux;
    // The picture is given out from here until something else is copied.
    std::thread::spawn(move || {
        let Ok(picture) = image::load_from_memory(&png) else { return };
        let picture = picture.into_rgba8();
        let image = arboard::ImageData {
            width: picture.width() as usize,
            height: picture.height() as usize,
            bytes: picture.into_raw().into(),
        };
        if let Err(error) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set().wait().image(image)) {
            eprintln!("Picture not copied: {error}");
        }
    });
}

/// The files copied in a file manager.
#[cfg(target_os = "linux")]
pub async fn files() -> Vec<std::path::PathBuf> {
    let read = || arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get().file_list()).unwrap_or_default();
    tokio::task::spawn_blocking(read).await.unwrap_or_default()
}
