//! Pictures that change all the time (a video, the people of a call), drawn
//! through one GPU texture updated in place. The only file that touches
//! GPUI's dynamic textures.
//!
//! A producer on any thread pushes its frames in a `Feed`, which keeps the
//! latest one only; a `Screen` uploads it on the main thread and draws it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::*;
use tokio::sync::Notify;

/// One picture, its pixels in BGRA, 4 bytes each, `stride` bytes a row.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub pixels: Box<dyn AsRef<[u8]> + Send>,
}

impl Frame {
    /// A frame whose pixels come as RGBA, as the calls' sidecar sends them.
    pub fn from_rgba(width: u32, height: u32, mut pixels: Vec<u8>) -> Self {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Frame { width, height, stride: width * 4, pixels: Box::new(pixels) }
    }

    /// Whether the pixels really cover the size said: a producer is not trusted.
    fn whole(&self) -> bool {
        let row = u64::from(self.width) * 4;
        let needed = u64::from(self.stride) * u64::from(self.height.saturating_sub(1)) + row;
        self.width > 0
            && self.height > 0
            && u64::from(self.stride) >= row
            && self.pixels.as_ref().as_ref().len() as u64 >= needed
    }
}

#[derive(Default)]
struct Slot {
    latest: Mutex<Option<Frame>>,
    arrived: Notify,
}

/// Where a producer leaves its frames.
#[derive(Clone, Default)]
pub struct Feed(Arc<Slot>);

impl Feed {
    /// Replaces a frame not drawn yet.
    pub fn push(&self, frame: Frame) {
        if frame.whole() {
            *self.0.latest.lock().unwrap_or_else(|gone| gone.into_inner()) = Some(frame);
            self.0.arrived.notify_one();
        }
    }

    fn take(&self) -> Option<Frame> {
        self.0.latest.lock().unwrap_or_else(|gone| gone.into_inner()).take()
    }

    /// Back in its place, unless a newer one came.
    fn give_back(&self, frame: Frame) {
        self.0.latest.lock().unwrap_or_else(|gone| gone.into_inner()).get_or_insert(frame);
        self.0.arrived.notify_one();
    }
}

/// Draws a feed. Notifies when its picture changes size or comes for the first time.
pub struct Screen {
    feed: Feed,
    shown: Option<(DynamicTexture, Size<DevicePixels>)>,
    /// Another window drawing the same picture (fullscreen).
    other: Option<AnyWindowHandle>,
}

impl Screen {
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let feed = Feed::default();
        let slot = feed.0.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                slot.arrived.notified().await;
                let Ok(taken) = this.update_in(cx, |this, window, cx| this.upload(window, cx)) else { return };
                if !taken {
                    // The renderer still holds what a window not drawn left it.
                    cx.background_executor().timer(Duration::from_millis(40)).await;
                }
            }
        })
        .detach();
        Screen { feed, shown: None, other: None }
    }

    pub fn feed(&self) -> Feed {
        self.feed.clone()
    }

    /// The picture's own size, None before the first one.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.shown.map(|(_, size)| (size.width.0 as u32, size.height.0 as u32))
    }

    /// Draws again `window` too at each frame, or no other.
    pub fn follow(&mut self, window: Option<AnyWindowHandle>) {
        self.other = window;
    }

    /// Forgets the picture, for one that may not be seen any more.
    pub fn blank(&mut self, cx: &mut Context<Self>) {
        self.feed.take();
        if let Some((texture, _)) = self.shown.take() {
            texture.remove();
        }
        cx.notify();
    }

    fn upload(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(frame) = self.feed.take() else { return true };
        let real = size(DevicePixels(frame.width as i32), DevicePixels(frame.height as i32));
        let pixels = frame.pixels.as_ref().as_ref();
        let sent = match self.shown {
            Some((texture, known)) if known == real => {
                window.update_dynamic_texture(texture, Bounds::new(Point::default(), real), pixels, frame.stride)
            }
            _ => window.create_dynamic_texture(real, pixels, frame.stride).map(|texture| {
                if let Some((old, _)) = self.shown.replace((texture, real)) {
                    old.remove();
                }
                cx.notify();
            }),
        };
        if sent.is_err() {
            self.feed.give_back(frame);
            return false;
        }
        if let Some(other) = self.other {
            cx.defer(move |cx| {
                let _ = other.update(cx, |_, window, _| window.refresh());
            });
        }
        true
    }

    /// The picture, whole and centred in the room it is given (or filling it, cut, when `cover`).
    pub fn picture(&self, cover: bool) -> impl IntoElement {
        let shown = self.shown;
        canvas(
            |_, _, _| (),
            move |room, _, window, _| {
                let Some((texture, real)) = shown else { return };
                let _ = window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
                    window.paint_dynamic_texture(fitted(room, real, cover), texture)
                });
            },
        )
        .size_full()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if let Some((texture, _)) = self.shown.take() {
            texture.remove();
        }
    }
}

/// Where a picture of size `real` goes in `room`, keeping its proportions.
pub fn fitted(room: Bounds<Pixels>, real: Size<DevicePixels>, cover: bool) -> Bounds<Pixels> {
    let (width, height) = (real.width.0.max(1) as f32, real.height.0.max(1) as f32);
    let (across, down) = (f32::from(room.size.width) / width, f32::from(room.size.height) / height);
    let scale = if cover { across.max(down) } else { across.min(down) };
    let drawn = size(px(width * scale), px(height * scale));
    let left = (room.size.width - drawn.width) / 2.;
    let top = (room.size.height - drawn.height) / 2.;
    Bounds::new(room.origin + point(left, top), drawn)
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn frame(width: u32, height: u32, bytes: usize) -> Frame {
        Frame { width, height, stride: width * 4, pixels: Box::new(vec![0u8; bytes]) }
    }

    #[test]
    fn a_feed_keeps_its_latest_whole_frame() {
        let feed = Feed::default();
        feed.push(frame(2, 2, 16));
        feed.push(frame(4, 2, 32));
        feed.push(frame(4, 4, 60));
        feed.push(frame(0, 4, 60));
        let latest = feed.take().unwrap();
        assert_eq!((latest.width, latest.height), (4, 2));
        assert!(feed.take().is_none());
        feed.push(frame(1, 1, 4));
        feed.give_back(latest);
        assert_eq!(feed.take().unwrap().width, 1);
    }

    #[test]
    fn rgba_becomes_bgra() {
        let frame = Frame::from_rgba(1, 1, vec![1, 2, 3, 4]);
        assert_eq!(frame.pixels.as_ref().as_ref(), &[3, 2, 1, 4]);
    }

    #[test]
    fn a_picture_keeps_its_proportions() {
        let room = Bounds::new(point(px(10.), px(0.)), size(px(200.), px(100.)));
        let real = size(DevicePixels(100), DevicePixels(100));
        assert_eq!(fitted(room, real, false), Bounds::new(point(px(60.), px(0.)), size(px(100.), px(100.))));
        assert_eq!(fitted(room, real, true), Bounds::new(point(px(10.), px(-50.)), size(px(200.), px(200.))));
    }
}
