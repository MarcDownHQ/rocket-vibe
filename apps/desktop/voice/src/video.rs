//! Video: this side's camera and screen to the room, and every frame the app
//! shows (the room's cameras and screen, this side's previews) to the app, over
//! the loopback stream of `rv_voice_protocol::frames`.
//!
//! Captures run on their own threads (a camera handle is not `Send`, a desktop
//! capturer is polled) and report to the main loop through [`Internal`].
//! `RV_VOICE_FAKE_VIDEO=pattern` replaces the camera and the screen with a
//! moving test pattern, for headless tests.
use livekit::webrtc::desktop_capturer::{
    CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions, DesktopFrame,
};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::video_frame::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_stream::native::NativeVideoStream;
use livekit::webrtc::video_track::RtcVideoTrack;
use rv_voice_protocol::frames::{self, Header, Source};
use rv_voice_protocol::{Event, ScreenKind, ScreenQuality, ScreenSource, thumbnail};
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

const FRAME_INTERVAL: Duration = Duration::from_millis(66);
/// What the app receives at most: cards are small, a screen fills the stage.
const CAMERA_FIT: (u32, u32) = (640, 480);
const SCREEN_FIT: (u32, u32) = (1920, 1080);
/// What this side's camera publishes at most.
const PUBLISH_FIT: (u32, u32) = (1920, 1080);
/// A share picker's thumbnail.
const THUMBNAIL_FIT: (u32, u32) = (320, 180);

/// Where a capture also hands its pictures, for a call that encodes them itself.
pub type Tap = Arc<Mutex<Option<std::sync::mpsc::SyncSender<(Source, I420Buffer)>>>>;

/// A capture thread's news for the main loop.
pub enum Internal {
    /// The camera delivers frames: publish its track.
    CameraReady,
    /// The first screen frame: publish the screen track.
    ScreenReady,
    /// The capture stopped on its own (`camera_unavailable`, `screen_cancelled`...).
    Failed(Source, &'static str),
}

/// The latest message per track, waiting for the writer thread: a track the app
/// reads too slowly loses frames, never its end marker.
#[derive(Default)]
struct Mailbox {
    pending: HashMap<(Source, String), Vec<u8>>,
    order: VecDeque<(Source, String)>,
    closed: bool,
}

pub struct Frames {
    mailbox: Mutex<Mailbox>,
    ready: Condvar,
}

impl Frames {
    /// Connects to the app's frame listener on a thread of its own.
    pub fn connect(address: String, token: String) -> Arc<Self> {
        let frames = Arc::new(Self { mailbox: Mutex::default(), ready: Condvar::new() });
        let writer = frames.clone();
        std::thread::spawn(move || {
            let stream = TcpStream::connect(&address).and_then(|mut stream| {
                stream.set_nodelay(true)?;
                stream.write_all(&frames::handshake(&token))?;
                Ok(stream)
            });
            let Ok(mut stream) = stream else {
                eprintln!("rv-voice: video stream unavailable");
                return writer.close();
            };
            while let Some(message) = writer.next() {
                if stream.write_all(&message).is_err() {
                    return writer.close();
                }
            }
        });
        frames
    }

    fn next(&self) -> Option<Vec<u8>> {
        let mut mailbox = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if mailbox.closed {
                return None;
            }
            if let Some(key) = mailbox.order.pop_front() {
                return mailbox.pending.remove(&key);
            }
            mailbox = self.ready.wait(mailbox).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn close(&self) {
        let mut mailbox = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
        mailbox.closed = true;
        mailbox.pending.clear();
        mailbox.order.clear();
    }

    fn put(&self, header: Header, pixels: &[u8]) {
        self.put_if(header, pixels, || true);
    }

    /// `current` is asked under the mailbox's lock.
    fn put_if(&self, header: Header, pixels: &[u8], current: impl FnOnce() -> bool) {
        let key = (header.source, header.identity.clone());
        let message = frames::message(&header, pixels);
        let mut mailbox = self.mailbox.lock().unwrap_or_else(|e| e.into_inner());
        if mailbox.closed || !current() {
            return;
        }
        if mailbox.pending.insert(key.clone(), message).is_none() {
            mailbox.order.push_back(key);
        }
        drop(mailbox);
        self.ready.notify_one();
    }

    /// The track ended: the app drops its last frame.
    pub fn end(&self, source: Source, identity: &str) {
        self.put(Header { source, identity: identity.into(), width: 0, height: 0 }, &[]);
    }

    /// A frame for the app, scaled to fit what it shows, at most every `FRAME_INTERVAL`.
    pub fn show(&self, source: Source, identity: &str, buffer: &I420Buffer) {
        self.show_within(source, identity, buffer, fit_of(source));
    }

    fn show_within(&self, source: Source, identity: &str, buffer: &I420Buffer, fit: (u32, u32)) {
        self.show_if(source, identity, buffer, fit, || true);
    }

    fn show_if(
        &self,
        source: Source,
        identity: &str,
        buffer: &I420Buffer,
        fit: (u32, u32),
        current: impl FnOnce() -> bool,
    ) {
        let (width, height) = fitted(buffer.width(), buffer.height(), fit);
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let scaled;
        let buffer = if (width, height) == (buffer.width(), buffer.height()) {
            buffer
        } else {
            // `scale` needs a mutable handle; a copy keeps the caller's buffer as it was.
            let mut copy = copy_i420(buffer);
            scaled = copy.scale(width as i32, height as i32);
            &scaled
        };
        let (y, u, v) = buffer.data();
        let (sy, su, sv) = buffer.strides();
        yuv_helper::i420_to_abgr(y, sy, u, su, v, sv, &mut pixels, width * 4, width as i32, height as i32);
        self.put_if(Header { source, identity: identity.into(), width, height }, &pixels, current);
    }
}

fn fit_of(source: Source) -> (u32, u32) {
    if source == Source::Camera { CAMERA_FIT } else { SCREEN_FIT }
}

/// The largest even size within `fit` with the frame's proportions, never larger than the frame.
pub fn fitted(width: u32, height: u32, fit: (u32, u32)) -> (u32, u32) {
    let (width, height) = (width.max(2), height.max(2));
    let scale = (fit.0 as f64 / width as f64).min(fit.1 as f64 / height as f64).min(1.0);
    let even = |v: f64| ((v as u32) & !1).max(2);
    (even(width as f64 * scale), even(height as f64 * scale))
}

fn copy_i420(buffer: &I420Buffer) -> I420Buffer {
    let mut copy = I420Buffer::new(buffer.width(), buffer.height());
    let (sy, su, sv) = buffer.strides();
    let (dy, du, dv) = copy.strides();
    let (y, u, v) = buffer.data();
    let (cy, cu, cv) = copy.data_mut();
    let rows = |src: &[u8], src_stride: u32, dst: &mut [u8], dst_stride: u32, width: u32, height: u32| {
        for row in 0..height as usize {
            let (s, d) = (row * src_stride as usize, row * dst_stride as usize);
            dst[d..d + width as usize].copy_from_slice(&src[s..s + width as usize]);
        }
    };
    let (cw, ch) = (buffer.chroma_width(), buffer.chroma_height());
    rows(y, sy, cy, dy, buffer.width(), buffer.height());
    rows(u, su, cu, du, cw, ch);
    rows(v, sv, cv, dv, cw, ch);
    copy
}

/// RGBA (or BGRA when `bgra`) to I420, at most `fit`.
fn to_i420(pixels: &[u8], stride: u32, width: u32, height: u32, bgra: bool, fit: (u32, u32)) -> I420Buffer {
    let (even_w, even_h) = (width & !1, height & !1);
    let mut buffer = I420Buffer::new(even_w.max(2), even_h.max(2));
    let (dy, du, dv) = buffer.strides();
    let (y, u, v) = buffer.data_mut();
    let convert = if bgra { yuv_helper::argb_to_i420 } else { yuv_helper::abgr_to_i420 };
    convert(pixels, stride, y, dy, u, du, v, dv, even_w as i32, even_h as i32);
    let (fit_w, fit_h) = fitted(even_w, even_h, fit);
    if (fit_w, fit_h) == (even_w, even_h) { buffer } else { buffer.scale(fit_w as i32, fit_h as i32) }
}

/// Where one remote track's pictures go. Aborting a task does not stop the
/// picture it is converting: once over, that one is refused.
struct Screening {
    frames: Arc<Frames>,
    source: Source,
    identity: String,
    over: AtomicBool,
}

impl Screening {
    fn show(&self, buffer: &I420Buffer) {
        let current = || !self.over.load(Ordering::SeqCst);
        self.frames.show_if(self.source, &self.identity, buffer, fit_of(self.source), current);
    }

    fn end(&self) {
        let header = Header { source: self.source, identity: self.identity.clone(), width: 0, height: 0 };
        self.frames.put_if(header, &[], || !self.over.swap(true, Ordering::SeqCst));
    }
}

/// A remote camera or screen shown by the app, until dropped.
pub struct Watched {
    task: tokio::task::JoinHandle<()>,
    screening: Arc<Screening>,
}

impl Watched {
    pub fn start(track: RtcVideoTrack, source: Source, identity: String, frames: Arc<Frames>, external: bool) -> Self {
        let interval = if external && source == Source::Screen { FRAME_INTERVAL / 2 } else { FRAME_INTERVAL };
        let screening = Arc::new(Screening { frames, source, identity, over: AtomicBool::new(false) });
        Self { task: tokio::spawn(watch(track, screening.clone(), interval)), screening }
    }

    pub fn source(&self) -> Source {
        self.screening.source
    }

    pub fn is(&self, source: Source, identity: &str) -> bool {
        self.screening.source == source && self.screening.identity == identity
    }

    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        self.task.abort();
        self.screening.end();
    }
}

async fn watch(track: RtcVideoTrack, screening: Arc<Screening>, interval: Duration) {
    use futures_util::StreamExt;
    let mut stream = NativeVideoStream::new(track);
    let mut next = Instant::now();
    while let Some(frame) = stream.next().await {
        let now = Instant::now();
        if now < next {
            continue;
        }
        next = (next + interval).max(now + interval / 2);
        let buffer = frame.buffer.to_i420();
        screening.show(&buffer);
    }
    screening.end();
}

/// A running capture; dropping it stops the thread.
pub struct Capture {
    stop: Arc<AtomicBool>,
    pub source: NativeVideoSource,
    tap: Tap,
    size: Arc<AtomicU64>,
}

impl Capture {
    pub fn idle_camera() -> Self {
        Self {
            stop: Arc::default(),
            source: NativeVideoSource::new(VideoResolution { width: 1280, height: 720 }, false),
            tap: Tap::default(),
            size: Arc::default(),
        }
    }

    /// The last picture's width and height.
    pub fn size(&self) -> (u32, u32) {
        let size = self.size.load(Ordering::Relaxed);
        ((size >> 32) as u32, size as u32)
    }

    /// Its pictures to `to` too, at most every `FRAME_INTERVAL`.
    pub fn tap(&self, to: std::sync::mpsc::SyncSender<(Source, I420Buffer)>) {
        *self.tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(to);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// What a capture thread shares: where frames go, and how to say it stopped.
struct Sink {
    stop: Arc<AtomicBool>,
    source: NativeVideoSource,
    frames: Option<Arc<Frames>>,
    identity: String,
    kind: Source,
    internal: UnboundedSender<Internal>,
    shown: Option<Instant>,
    tap: Tap,
    tapped: Option<Instant>,
    size: Arc<AtomicU64>,
    /// What is published at most, and how often a screen is captured.
    fit: (u32, u32),
    interval: Duration,
}

impl Sink {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
    /// To the room, and as a preview to the app.
    fn push(&mut self, buffer: I420Buffer) {
        if self.stopped() {
            return;
        }
        if let Some(frames) = &self.frames
            && self.shown.is_none_or(|at| at.elapsed() >= FRAME_INTERVAL)
        {
            self.shown = Some(Instant::now());
            frames.show(self.kind, &self.identity, &buffer);
        }
        if self.tapped.is_none_or(|at| at.elapsed() >= FRAME_INTERVAL)
            && let Some(tap) = self.tap.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            && tap.try_send((self.kind, copy_i420(&buffer))).is_ok()
        {
            self.tapped = Some(Instant::now());
        }
        self.size.store(u64::from(buffer.width()) << 32 | u64::from(buffer.height()), Ordering::Relaxed);
        self.source.capture_frame(&VideoFrame::new(VideoRotation::VideoRotation0, buffer));
    }
    fn fail(&self, code: &'static str) {
        if !self.stopped() {
            let _ = self.internal.send(Internal::Failed(self.kind, code));
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        if let Some(frames) = &self.frames {
            frames.end(self.kind, &self.identity);
        }
    }
}

fn start(
    kind: Source,
    fake: bool,
    chosen: Option<String>,
    (quality, external): (ScreenQuality, bool),
    frames: Option<Arc<Frames>>,
    identity: String,
    internal: UnboundedSender<Internal>,
) -> Capture {
    let stop = Arc::new(AtomicBool::new(false));
    // A screen's width follows its height; a very wide one is capped at twice 16:9.
    let screen_fit = if external {
        (SCREEN_FIT.0, quality.height.min(SCREEN_FIT.1))
    } else {
        (quality.height * 32 / 9, quality.height)
    };
    let (resolution, screencast, fit, interval) = match kind {
        Source::Camera => (VideoResolution { width: 1280, height: 720 }, false, PUBLISH_FIT, FRAME_INTERVAL),
        Source::Screen => (
            VideoResolution { width: screen_fit.1 * 16 / 9, height: screen_fit.1 },
            true,
            screen_fit,
            Duration::from_millis(1000 / quality.fps.max(1) as u64),
        ),
    };
    let source = NativeVideoSource::new(resolution, screencast);
    let tap = Tap::default();
    let size = Arc::new(AtomicU64::new(0));
    let sink = Sink {
        stop: stop.clone(),
        source: source.clone(),
        frames,
        identity,
        kind,
        internal,
        shown: None,
        tap: tap.clone(),
        tapped: None,
        size: size.clone(),
        fit,
        interval,
    };
    std::thread::spawn(move || match (kind, fake) {
        (Source::Screen, true) if !fake_sources().iter().any(|s| Some(&s.id) == chosen.as_ref()) => {
            sink.fail(SCREEN_UNCHOSEN);
        }
        (_, true) => pattern(sink, chosen.as_deref()),
        (Source::Camera, false) => camera::run(sink),
        (Source::Screen, false) => desktop(sink, chosen),
    });
    Capture { stop, source, tap, size }
}

pub fn camera(
    fake: bool,
    frames: Option<Arc<Frames>>,
    identity: String,
    internal: UnboundedSender<Internal>,
) -> Capture {
    start(Source::Camera, fake, None, (ScreenQuality::DEFAULT, false), frames, identity, internal)
}

/// `chosen`: an id from [`list_screens`]. None is the portal's picker on
/// Wayland; elsewhere nothing is captured until something is chosen.
pub fn screen(
    fake: bool,
    chosen: Option<String>,
    quality: ScreenQuality,
    external: bool,
    frames: Option<Arc<Frames>>,
    identity: String,
    internal: UnboundedSender<Internal>,
) -> Capture {
    start(Source::Screen, fake, chosen, (quality, external), frames, identity, internal)
}

/// Wayland: the portal is the picker, and lists nothing beforehand.
fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// libwebrtc reaches the portal with GDBus calls whose replies arrive only
/// through GLib's default main context, which nothing else here runs: without
/// it the picker never opens and the capture waits forever, silently.
#[cfg(target_os = "linux")]
fn run_glib() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| glib::MainLoop::new(None, false).run());
    });
}

fn capturer(kind: DesktopCaptureSourceType) -> Option<DesktopCapturer> {
    let mut options = DesktopCapturerOptions::new(kind);
    options.set_include_cursor(true);
    DesktopCapturer::new(options)
}

/// A source id: its kind, then libwebrtc's id (a window handle for a window).
fn source_id(kind: ScreenKind, id: u64) -> String {
    match kind {
        ScreenKind::Screen => format!("screen:{id}"),
        ScreenKind::Window => format!("window:{id}"),
    }
}

fn parse_source(id: &str) -> Option<(ScreenKind, u64)> {
    let (kind, number) = id.split_once(':')?;
    let kind = match kind {
        "screen" => ScreenKind::Screen,
        "window" => ScreenKind::Window,
        _ => return None,
    };
    Some((kind, number.parse().ok()?))
}

/// Nothing to capture was named, or it is gone: the app asks again.
const SCREEN_UNCHOSEN: &str = "screen_unchosen";

/// How long a share outlives its last picture.
const BLANK: Duration = Duration::from_secs(10);

/// What a fake session can share, as on a system without its own picker.
fn fake_sources() -> Vec<ScreenSource> {
    vec![
        ScreenSource { id: "screen:0".into(), kind: ScreenKind::Screen, title: String::new() },
        ScreenSource { id: "window:1".into(), kind: ScreenKind::Window, title: "Test window".into() },
        ScreenSource { id: "screen:2".into(), kind: ScreenKind::Screen, title: "1080p motion".into() },
        ScreenSource { id: "window:3".into(), kind: ScreenKind::Window, title: "Text and resize".into() },
    ]
}

/// Screens, then windows, as [`Event::Screens`]; then each one's thumbnail on
/// the frame stream. On a thread: a capture per source takes a moment.
pub fn list_screens(fake: bool, frames: Option<Arc<Frames>>) {
    if fake {
        return crate::emit(Event::Screens { screens: fake_sources() });
    }
    if wayland() {
        return crate::emit(Event::Screens { screens: vec![] });
    }
    std::thread::spawn(move || {
        let mut found = vec![];
        for (kind, type_) in [
            (ScreenKind::Screen, DesktopCaptureSourceType::Screen),
            (ScreenKind::Window, DesktopCaptureSourceType::Window),
        ] {
            let Some(capturer) = capturer(type_) else { continue };
            for source in capturer.get_source_list() {
                let title = if kind == ScreenKind::Window { source.title() } else { String::new() };
                // Untitled windows are tool and helper windows, nothing to share.
                if kind == ScreenKind::Window && title.trim().is_empty() {
                    continue;
                }
                found.push((ScreenSource { id: source_id(kind, source.id()), kind, title }, type_, source));
            }
        }
        crate::emit(Event::Screens { screens: found.iter().map(|(s, ..)| s.clone()).collect() });
        let Some(frames) = frames else { return };
        for (screen, type_, source) in found {
            let Some(mut capturer) = capturer(type_) else { continue };
            let latest: Arc<Mutex<Option<Captured>>> = Arc::default();
            let slot = latest.clone();
            capturer.start_capture(Some(source), move |result: Result<DesktopFrame, CaptureError>| {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(copy(result));
            });
            // A minimised window gives nothing: it goes without a thumbnail.
            for _ in 0..4 {
                capturer.capture_frame();
                let taken = latest.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(Ok((pixels, stride, width, height))) = taken
                    && width >= 2
                    && height >= 2
                {
                    let buffer = to_i420(&pixels, stride, width, height, true, THUMBNAIL_FIT);
                    frames.show_within(Source::Screen, &thumbnail(&screen.id), &buffer, THUMBNAIL_FIT);
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    });
}

/// The process showing a shared window (Windows), whose sound alone the share carries.
#[cfg(windows)]
pub fn window_process(id: &str) -> Option<u32> {
    let (ScreenKind::Window, handle) = parse_source(id)? else { return None };
    let mut pid = 0u32;
    // SAFETY: a lookup on a window handle libwebrtc listed; a stale one fails and leaves `pid` 0.
    #[allow(unsafe_code)]
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
            windows::Win32::Foundation::HWND(handle as usize as *mut std::ffi::c_void),
            Some(&mut pid),
        );
    }
    (pid != 0).then_some(pid)
}

#[cfg(not(windows))]
pub fn window_process(_id: &str) -> Option<u32> {
    None
}

fn text_page(width: u32, height: u32, dark: bool) -> I420Buffer {
    let mut buffer = I420Buffer::new(width, height);
    let stride = buffer.strides().0 as usize;
    let (y, u, v) = buffer.data_mut();
    let (paper, ink) = if dark { (24, 228) } else { (228, 24) };
    y.fill(paper);
    u.fill(128);
    v.fill(128);
    let letters = if dark { "TEXT TEST   " } else { "SHARE HERE  " };
    for top in (12..(height as usize).saturating_sub(13)).step_by(18) {
        for (left, letter) in (12..(width as usize).saturating_sub(8)).step_by(8).zip(letters.chars().cycle()) {
            let glyph = match letter {
                'A' => [14, 17, 17, 31, 17, 17, 17],
                'E' => [31, 16, 16, 30, 16, 16, 31],
                'H' => [17, 17, 17, 31, 17, 17, 17],
                'R' => [30, 17, 17, 30, 20, 18, 17],
                'S' => [15, 16, 16, 14, 1, 1, 30],
                'T' => [31, 4, 4, 4, 4, 4, 4],
                'X' => [17, 17, 10, 4, 10, 17, 17],
                _ => continue,
            };
            for row in 0..10 {
                for col in 0..5 {
                    if glyph[row * 7 / 10] & (16 >> col) != 0 {
                        y[(top + row) * stride + left + col] = ink;
                    }
                }
            }
        }
    }
    buffer
}

fn pattern(mut sink: Sink, chosen: Option<&str>) {
    let camera = sink.kind == Source::Camera;
    let _ = sink.internal.send(if camera { Internal::CameraReady } else { Internal::ScreenReady });
    let started = Instant::now();
    let mut page = None;
    let mut tick = 0usize;
    while !sink.stopped() {
        let began = Instant::now();
        let change = started.elapsed().as_secs() / 5;
        let (width, height) = match chosen {
            _ if camera => (640, 480),
            Some("window:3") if change % 3 == 2 => fitted(1920, 800, sink.fit),
            Some("screen:2" | "window:3") => fitted(1920, 1080, sink.fit),
            _ => (1280, 720),
        };
        if chosen == Some("window:3") {
            if page.as_ref().is_none_or(|(number, _)| *number != change) {
                page = Some((change, text_page(width, height, change % 2 == 1)));
            }
            sink.push(copy_i420(&page.as_ref().unwrap().1));
        } else {
            let mut buffer = I420Buffer::new(width, height);
            let stride = buffer.strides().0 as usize;
            let (y, u, v) = buffer.data_mut();
            let ramp: Vec<u8> = (0..width + 256).map(|x| x as u8).collect();
            for (row, line) in y.chunks_exact_mut(stride).enumerate() {
                let start = (row + tick * 4) % 256;
                line[..width as usize].copy_from_slice(&ramp[start..start + width as usize]);
            }
            u.fill(if camera { 90 } else { 200 });
            v.fill(if camera { 200 } else { 90 });
            sink.push(buffer);
        }
        tick = tick.wrapping_add(1);
        std::thread::sleep(sink.interval.saturating_sub(began.elapsed()));
    }
}

/// A copied screen frame (BGRA, its stride, width, height), or why there is none.
type Captured = Result<(Vec<u8>, u32, u32, u32), CaptureError>;

fn copy(result: Result<DesktopFrame, CaptureError>) -> Captured {
    result
        .map(|frame| (frame.data().to_vec(), frame.stride(), frame.width().max(0) as u32, frame.height().max(0) as u32))
}

/// A screen or a window: the portal's picker on Wayland (PipeWire), else the
/// chosen source, while it is still there.
fn desktop(sink: Sink, chosen: Option<String>) {
    let wayland = wayland();
    let wanted = if wayland { None } else { chosen.as_deref().and_then(parse_source) };
    if wanted.is_none() && !wayland {
        return sink.fail(SCREEN_UNCHOSEN);
    }
    let kind = match wanted {
        Some((ScreenKind::Window, _)) => DesktopCaptureSourceType::Window,
        _ => DesktopCaptureSourceType::Screen,
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let kind = if wayland { DesktopCaptureSourceType::Generic } else { kind };
    #[cfg(target_os = "linux")]
    if wayland {
        run_glib();
    }
    let Some(mut capturer) = capturer(kind) else {
        return sink.fail("screen_unavailable");
    };
    let chosen = match wanted {
        None => None,
        Some((_, id)) => match capturer.get_source_list().into_iter().find(|s| s.id() == id) {
            Some(source) => Some(source),
            None => return sink.fail(SCREEN_UNCHOSEN),
        },
    };
    let latest: Arc<Mutex<Option<Captured>>> = Arc::default();
    let slot = latest.clone();
    capturer.start_capture(chosen, move |result: Result<DesktopFrame, CaptureError>| {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(copy(result));
    });
    let grab = || {
        capturer.capture_frame();
        latest.lock().unwrap_or_else(|e| e.into_inner()).take()
    };
    // Until the portal's picker is answered, no picture is no failure.
    relay(sink, grab, wayland, BLANK);
}

/// What `grab` captures to `sink`, until it is stopped, over, or without a
/// picture for `blank`; `picking`: the first one waits for the user.
fn relay(mut sink: Sink, mut grab: impl FnMut() -> Option<Captured>, picking: bool, blank: Duration) {
    let mut started = false;
    let mut last = Instant::now();
    while !sink.stopped() {
        let began = Instant::now();
        match grab() {
            Some(Ok((pixels, stride, width, height))) if width >= 2 && height >= 2 => {
                if !started {
                    started = true;
                    let _ = sink.internal.send(Internal::ScreenReady);
                }
                last = began;
                let fit = sink.fit;
                sink.push(to_i420(&pixels, stride, width, height, true, fit));
            }
            // The portal's picker was closed, or the stream stopped from outside.
            Some(Err(CaptureError::Permanent)) => {
                return sink.fail(if started { "screen_ended" } else { "screen_cancelled" });
            }
            _ if last.elapsed() >= blank && (started || !picking) => return sink.fail("screen_blank"),
            _ => {}
        }
        std::thread::sleep(sink.interval.saturating_sub(began.elapsed()));
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod camera {
    use super::*;
    use nokhwa::Camera;
    use nokhwa::pixel_format::RgbAFormat;
    use nokhwa::utils::{CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution};

    #[cfg(target_os = "macos")]
    fn allowed() -> bool {
        if nokhwa::nokhwa_check() {
            return true;
        }
        let (granted, answer) = std::sync::mpsc::channel();
        nokhwa::nokhwa_initialize(move |yes| {
            let _ = granted.send(yes);
        });
        answer.recv_timeout(std::time::Duration::from_secs(120)).unwrap_or(false)
    }

    #[cfg(not(target_os = "macos"))]
    fn allowed() -> bool {
        true
    }

    /// The default camera, closest to 1280 by 720 at 30 frames a second, in
    /// MJPEG where it has it (USB cameras), else NV12 or YUYV (macOS's own).
    pub(super) fn run(mut sink: Sink) {
        if !allowed() {
            return sink.fail("camera_unavailable");
        }
        let opened = [FrameFormat::MJPEG, FrameFormat::NV12, FrameFormat::YUYV].into_iter().find_map(|format| {
            let wanted = CameraFormat::new(Resolution::new(1280, 720), format, 30);
            let requested = RequestedFormat::new::<RgbAFormat>(RequestedFormatType::Closest(wanted));
            Camera::new(CameraIndex::Index(0), requested).ok()
        });
        let Some(mut camera) = opened else {
            return sink.fail("camera_unavailable");
        };
        if camera.open_stream().is_err() {
            return sink.fail("camera_unavailable");
        }
        let mut ready = false;
        while !sink.stopped() {
            let Ok(frame) = camera.frame() else {
                let _ = camera.stop_stream();
                return sink.fail("camera_unavailable");
            };
            let resolution = frame.resolution();
            let rgba = if frame.source_frame_format() == FrameFormat::MJPEG {
                image::load_from_memory_with_format(frame.buffer(), image::ImageFormat::Jpeg)
                    .ok()
                    .map(|image| image.into_rgba8().into_raw())
            } else {
                frame.decode_image::<RgbAFormat>().ok().map(|image| image.into_raw())
            };
            // A corrupt frame now and then is skipped.
            let Some(rgba) = rgba else { continue };
            let (width, height) = (resolution.width(), resolution.height());
            if rgba.len() < (width * height * 4) as usize {
                continue;
            }
            if !ready {
                ready = true;
                let _ = sink.internal.send(Internal::CameraReady);
            }
            sink.push(to_i420(&rgba, width * 4, width, height, false, PUBLISH_FIT));
        }
        let _ = camera.stop_stream();
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod camera {
    use super::*;
    pub(super) fn run(sink: Sink) {
        sink.fail("camera_unavailable");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_fit_even_sizes_without_growing() {
        assert_eq!(fitted(1280, 720, CAMERA_FIT), (640, 360));
        assert_eq!(fitted(320, 240, CAMERA_FIT), (320, 240));
        assert_eq!(fitted(2560, 1440, SCREEN_FIT), (1920, 1080));
        assert_eq!(fitted(1001, 333, CAMERA_FIT), (640, 212));
        assert_eq!(fitted(0, 0, CAMERA_FIT), (2, 2));
    }

    #[test]
    fn a_picture_still_converting_when_its_track_ends_is_not_shown() {
        let frames = Arc::new(Frames { mailbox: Mutex::default(), ready: Condvar::new() });
        let screening = |frames: &Arc<Frames>| Screening {
            frames: frames.clone(),
            source: Source::Screen,
            identity: "alice".into(),
            over: AtomicBool::new(false),
        };
        let waiting = || frames.mailbox.lock().unwrap().pending.values().cloned().collect::<Vec<_>>();
        let end =
            frames::message(&Header { source: Source::Screen, identity: "alice".into(), width: 0, height: 0 }, &[]);
        let picture = I420Buffer::new(16, 16);

        let first = screening(&frames);
        first.show(&picture);
        assert_ne!(waiting(), [end.clone()]);
        first.end();
        first.show(&picture);
        assert_eq!(waiting(), [end.clone()], "the end marker stays the last word");

        let second = screening(&frames);
        second.show(&picture);
        first.end();
        assert_ne!(waiting(), [end], "an ended track does not end the next one");
    }

    #[test]
    fn nothing_is_captured_until_something_that_is_there_is_chosen() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _reactor = runtime.enter();
        let news = |chosen: Option<&str>| {
            let (internal, mut news) = tokio::sync::mpsc::unbounded_channel();
            let (pictures, captured) = std::sync::mpsc::sync_channel(8);
            let chosen = chosen.map(str::to_owned);
            let capture = screen(true, chosen, ScreenQuality::DEFAULT, true, None, "me".into(), internal);
            capture.tap(pictures);
            let first = news.blocking_recv().unwrap();
            (first, captured.recv_timeout(Duration::from_millis(500)).is_ok())
        };
        for refused in [None, Some("screen:7"), Some("window:9"), Some("tab:1")] {
            let (first, picture) = news(refused);
            assert!(matches!(first, Internal::Failed(Source::Screen, "screen_unchosen")), "{refused:?}");
            assert!(!picture, "{refused:?} captured something");
        }
        for there in ["screen:0", "window:1"] {
            let (first, picture) = news(Some(there));
            assert!(matches!(first, Internal::ScreenReady), "{there}");
            assert!(picture, "{there} captured nothing");
        }
    }

    /// What a share says of a source giving `picture(n)` at its nth capture:
    /// whether it started, and why and after how long it stopped, if it did.
    fn shared(picking: bool, mut picture: impl FnMut(u32) -> Option<Captured>) -> (bool, Option<(&'static str, u128)>) {
        const BLANK: Duration = Duration::from_millis(200);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _reactor = runtime.enter();
        let (internal, mut news) = tokio::sync::mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let sink = Sink {
            stop: stop.clone(),
            source: NativeVideoSource::new(VideoResolution { width: 16, height: 16 }, true),
            frames: None,
            identity: "me".into(),
            kind: Source::Screen,
            internal,
            shown: None,
            tap: Tap::default(),
            tapped: None,
            size: Arc::default(),
            fit: SCREEN_FIT,
            interval: Duration::from_millis(10),
        };
        let began = Instant::now();
        let mut count = 0;
        let grab = || {
            count += 1;
            if began.elapsed() > 5 * BLANK {
                stop.store(true, Ordering::SeqCst);
            }
            picture(count)
        };
        relay(sink, grab, picking, BLANK);
        let after = began.elapsed().as_millis();
        let mut started = false;
        while let Ok(news) = news.try_recv() {
            match news {
                Internal::Failed(_, code) => return (started, Some((code, after))),
                _ => started = true,
            }
        }
        (started, None)
    }

    #[test]
    fn a_share_ends_once_its_source_gives_nothing_for_a_while() {
        let still = || Some(Ok((vec![7u8; 16 * 16 * 4], 64, 16, 16)));
        let failing = || Some(Err(CaptureError::Temporary));
        for nothing in [failing, || None, || Some(Ok((vec![0u8; 4], 4, 1, 1)))] {
            let (started, end) = shared(false, |_| nothing());
            let (code, after) = end.expect("an end");
            assert!(!started && code == "screen_blank" && (200..600).contains(&after), "{code} after {after} ms");
        }
        let (started, end) = shared(false, |n| if n <= 20 { still() } else { failing() });
        let (code, after) = end.expect("an end");
        assert!(started && code == "screen_blank" && after >= 390, "{code} after {after} ms");
        assert_eq!(shared(false, |_| still()), (true, None), "a still source goes on");
        assert_eq!(shared(false, |n| if n % 5 == 0 { still() } else { failing() }), (true, None), "misses go by");
        assert_eq!(shared(true, |_| failing()), (false, None), "the system's picker is given the time it takes");
        let (started, end) = shared(true, |n| if n == 1 { still() } else { failing() });
        assert!(started && end.is_some_and(|(code, _)| code == "screen_blank"), "but not once it was answered");
    }

    #[test]
    fn share_sources_round_trip_their_ids() {
        assert_eq!(parse_source(&source_id(ScreenKind::Window, 4242)), Some((ScreenKind::Window, 4242)));
        assert_eq!(parse_source(&source_id(ScreenKind::Screen, 0)), Some((ScreenKind::Screen, 0)));
        assert_eq!(parse_source("tab:1"), None);
        assert_eq!(parse_source("window:x"), None);
    }
}
