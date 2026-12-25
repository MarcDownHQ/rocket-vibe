//! Protected images (avatars, attachments, server emoji), fetched and decoded
//! once. A view asks for an image each time it draws; it is drawn again once
//! the image is there. An image with no picture (a placeholder, bytes that do
//! not decode) is remembered as such; a failed download is not.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, RgbaImage};
pub use rv_desktop::media::*;

/// A download that failed for a reason that may pass is tried again after
/// these waits, then left uncached so the next drawing tries again.
const FETCH_RETRIES: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(10)];
/// What the frames of one GIF may take in memory.
const ANIMATION_BUDGET: usize = 48 << 20;
/// What all the images kept may take in memory.
const MEMORY: usize = 256 << 20;
/// The longest side an image is kept at.
const LONGEST: u32 = 2560;
/// How long an answer about an image's authority stands.
const AUTHORITY: Duration = Duration::from_millis(500);
/// A failed image is asked again no sooner than this.
const REST: Duration = Duration::from_secs(30);

struct Entry {
    image: Option<Arc<RenderImage>>,
    cost: usize,
    used: u64,
    checked: Instant,
    current: bool,
}

#[derive(Default)]
struct Images {
    entries: HashMap<String, Entry>,
    waiting: HashMap<String, HashSet<EntityId>>,
    failed: HashMap<String, Instant>,
    bytes: usize,
    clock: u64,
}

impl Global for Images {}

fn bgra(mut picture: RgbaImage) -> RgbaImage {
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    picture
}

fn fitted(picture: DynamicImage, longest: u32) -> DynamicImage {
    if picture.width().max(picture.height()) <= longest {
        return picture;
    }
    picture.resize(longest, longest, image::imageops::FilterType::Triangle)
}

/// Decodes an image upright, its longest side at most `longest`; a GIF keeps its frames.
pub fn decode(bytes: &[u8], longest: u32) -> Option<Arc<RenderImage>> {
    if let Some(animation) = rv_core::animation::decode(bytes, ANIMATION_BUDGET) {
        let (width, height) = (animation.width, animation.height);
        let frames: Vec<Frame> = animation
            .frames
            .into_iter()
            .filter_map(|frame| {
                let picture = bgra(RgbaImage::from_raw(width, height, frame.rgba)?);
                let delay = image::Delay::from_numer_denom_ms(frame.delay_ms, 1);
                Some(Frame::from_parts(picture, 0, 0, delay))
            })
            .collect();
        return (!frames.is_empty()).then(|| Arc::new(RenderImage::new(frames)));
    }
    if rv_core::animation::is_gif(bytes) {
        return None;
    }
    Some(render_image(fitted(upright(bytes)?, longest)))
}

/// A picture as it was held when taken.
fn upright(bytes: &[u8]) -> Option<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    Some(picture)
}

/// The picture at `path` in its own size, as a PNG to copy or save.
pub async fn png(provider: Provider, path: String) -> Option<Vec<u8>> {
    let media = provider.fetch(&path).await.ok()?;
    tokio::task::spawn_blocking(move || to_png(&media.bytes)).await.ok().flatten()
}

fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(bytes.to_vec());
    }
    let mut out = Cursor::new(Vec::new());
    upright(bytes)?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

pub fn render_image(picture: DynamicImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(bgra(picture.into_rgba8()))]))
}

/// A server's icon as a square at most 88 pixels wide (twice the rail's tile).
pub fn decode_icon(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    const SIDE: u32 = 88;
    let picture = image::load_from_memory(bytes).ok()?;
    let edge = picture.width().min(picture.height());
    let square = picture.crop_imm((picture.width() - edge) / 2, (picture.height() - edge) / 2, edge, edge);
    Some(render_image(if edge > SIDE { square.thumbnail_exact(SIDE, SIDE) } else { square }))
}

fn cost(picture: &RenderImage) -> usize {
    (0..picture.frame_count()).filter_map(|at| picture.as_bytes(at)).map(<[u8]>::len).sum()
}

impl Images {
    fn put(&mut self, key: String, image: Option<Arc<RenderImage>>) -> Vec<Arc<RenderImage>> {
        self.clock += 1;
        let cost = image.as_deref().map_or(0, cost);
        self.bytes += cost;
        let entry = Entry { image, cost, used: self.clock, checked: Instant::now(), current: true };
        let mut dropped = Vec::new();
        if let Some(old) = self.entries.insert(key, entry) {
            self.bytes -= old.cost;
            dropped.extend(old.image);
        }
        // What the last drawings used is never the one that goes.
        while self.bytes > MEMORY {
            let recent = self.clock.saturating_sub(200);
            let oldest = self.entries.iter().filter(|(_, e)| e.cost > 0 && e.used < recent).min_by_key(|(_, e)| e.used);
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else { break };
            if let Some(old) = self.entries.remove(&oldest) {
                self.bytes -= old.cost;
                dropped.extend(old.image);
            }
        }
        dropped
    }
}

/// The image at `path`, None until it is loaded (the view drawing it is then
/// drawn again), when there is none, or once the account may not see it any more.
pub fn image(provider: &Provider, path: &str, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = provider.key(path);
    let images = cx.default_global::<Images>();
    images.clock += 1;
    let clock = images.clock;
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.used = clock;
        if entry.checked.elapsed() > AUTHORITY {
            entry.checked = Instant::now();
            entry.current = provider.current(path);
        }
        return entry.image.clone().filter(|_| entry.current);
    }
    if images.failed.get(&key).is_some_and(|at| at.elapsed() < REST) || !provider.current(path) {
        return None;
    }
    let view = window.current_view();
    let first = !images.waiting.contains_key(&key);
    images.waiting.entry(key.clone()).or_default().insert(view);
    if !first {
        return None;
    }
    let (provider, path) = (provider.clone(), path.to_owned());
    cx.spawn(async move |cx| {
        let (source, at) = (provider.clone(), path.clone());
        let loaded = rv_desktop::on_tokio(async move {
            let mut media = source.fetch(&at).await;
            for wait in FETCH_RETRIES {
                if !matches!(media, Err(true)) {
                    break;
                }
                tokio::time::sleep(wait).await;
                media = source.fetch(&at).await;
            }
            match media {
                Ok(media) if media.is_placeholder() => Ok(None),
                Ok(media) => {
                    Ok(tokio::task::spawn_blocking(move || decode(&media.bytes, LONGEST)).await.ok().flatten())
                }
                Err(false) => Ok(None),
                Err(true) => Err(()),
            }
        })
        .await;
        cx.update(|cx| {
            let same = provider.current(&path) && provider.key(&path) == key;
            let images = cx.default_global::<Images>();
            let views = images.waiting.remove(&key).unwrap_or_default();
            let dropped = match loaded {
                Ok(image) if same => images.put(key, image),
                Ok(_) => Vec::new(),
                Err(()) => {
                    images.failed.insert(key, Instant::now());
                    Vec::new()
                }
            };
            for image in dropped {
                cx.drop_image(image, None);
            }
            for view in views {
                cx.notify(view);
            }
        });
    })
    .detach();
    None
}

/// The picture of bytes held in memory (a WhatsApp photo), decoded once.
pub fn of_bytes(bytes: &Arc<[u8]>, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = format!("bytes:{:x}:{}", bytes.as_ptr() as usize, bytes.len());
    let images = cx.default_global::<Images>();
    images.clock += 1;
    let clock = images.clock;
    if let Some(entry) = images.entries.get_mut(&key) {
        entry.used = clock;
        return entry.image.clone();
    }
    let image = decode(bytes, LONGEST);
    let dropped = images.put(key, image.clone());
    for image in dropped {
        cx.drop_image(image, None);
    }
    image
}

/// Forgets everything: a new session may see different files.
pub fn clear(cx: &mut App) {
    let images = std::mem::take(cx.default_global::<Images>());
    for entry in images.entries.into_values() {
        if let Some(image) = entry.image {
            cx.drop_image(image, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let picture = RgbaImage::from_pixel(width, height, image::Rgba([0xFF, 0x5F, 0xA2, 0xFF]));
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn an_icon_is_a_small_square_whatever_its_file() {
        let icon = decode_icon(&png(300, 192)).unwrap();
        assert_eq!((icon.size(0).width.0, icon.size(0).height.0), (88, 88));
    }

    #[test]
    fn a_picture_is_kept_in_the_order_the_renderer_reads_and_within_bounds() {
        let picture = decode(&png(3000, 10), 1500).unwrap();
        assert_eq!(picture.size(0).width.0, 1500);
        assert_eq!(&picture.as_bytes(0).unwrap()[..4], &[0xA2, 0x5F, 0xFF, 0xFF]);
        assert!(decode(b"no picture", 100).is_none());
    }

    #[test]
    fn a_picture_is_copied_as_a_png_in_its_own_size() {
        let known = png(3000, 10);
        assert_eq!(to_png(&known).unwrap(), known);
        let mut bitmap = Cursor::new(Vec::new());
        RgbaImage::new(3000, 10).write_to(&mut bitmap, image::ImageFormat::Bmp).unwrap();
        let again = image::load_from_memory(&to_png(bitmap.get_ref()).unwrap()).unwrap();
        assert_eq!((again.width(), again.height()), (3000, 10));
        assert!(to_png(b"no picture").is_none());
    }
}
