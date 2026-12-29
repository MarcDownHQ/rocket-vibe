//! A sound or a video being played: GStreamer's playbin, its pictures handed
//! to a `Screen` and its state kept for the controls.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::*;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::frames::{Feed, Frame, Screen};
use crate::ui::Tasks;

/// How often the position is read while playing.
const TICK: u64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    Ready,
    Ended,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Audio,
    Video,
}

pub struct Stream {
    track: Track,
    playbin: Option<gst::Element>,
    screen: Entity<Screen>,
    ready: bool,
    playing: bool,
    ended: bool,
    failed: bool,
    seekable: bool,
    duration: Duration,
    position: Duration,
    muted: bool,
    volume: f64,
    ticking: bool,
}

impl Stream {
    /// Opens the file, paused on its first picture, or played at once.
    pub fn open(path: PathBuf, track: Track, play: bool, window: &Window, cx: &mut Context<Self>) -> Self {
        let screen = cx.new(|cx| Screen::new(window, cx));
        cx.observe(&screen, |_, _, cx| cx.notify()).detach();
        let feed = screen.read(cx).feed();
        cx.work(
            async move { tokio::task::spawn_blocking(move || prepare(&path, feed)).await.ok() },
            |this: &mut Self, made, cx| match made {
                Some(Ok((playbin, said))) => {
                    playbin.set_property("mute", this.muted);
                    playbin.set_property("volume", this.volume);
                    this.playbin = Some(playbin);
                    this.listen(said, cx);
                    if this.playing {
                        this.run(cx);
                    }
                }
                Some(Err(error)) => {
                    eprintln!("Media not opened: {error}");
                    this.fail(cx);
                }
                None => this.fail(cx),
            },
        );
        Stream {
            playbin: None,
            screen,
            ready: false,
            playing: play,
            ended: false,
            failed: false,
            track,
            seekable: false,
            duration: Duration::ZERO,
            position: Duration::ZERO,
            muted: false,
            volume: 1.,
            ticking: false,
        }
    }

    pub fn screen(&self) -> &Entity<Screen> {
        &self.screen
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Opened, with a video's first picture on screen.
    pub fn ready(&self, cx: &App) -> bool {
        self.ready && (self.track == Track::Audio || self.screen.read(cx).has_picture())
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn volume(&self) -> f64 {
        self.volume
    }

    /// Where it is, and how long it lasts (zero when unknown).
    pub fn at(&self) -> (Duration, Duration) {
        (self.position, self.duration)
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.playing { self.pause(cx) } else { self.play(cx) }
    }

    pub fn play(&mut self, cx: &mut Context<Self>) {
        if self.failed {
            return;
        }
        self.playing = true;
        self.run(cx);
        cx.notify();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        let Some(playbin) = self.playbin.clone() else { return };
        if std::mem::take(&mut self.ended) {
            let _ = playbin.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, gst::ClockTime::ZERO);
            self.position = Duration::ZERO;
        }
        if playbin.set_state(gst::State::Playing).is_err() {
            return self.fail(cx);
        }
        if !self.ticking {
            self.ticking = true;
            self.tick(cx);
        }
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.playing = false;
        if let Some(playbin) = &self.playbin {
            let _ = playbin.set_state(gst::State::Paused);
        }
        cx.notify();
    }

    pub fn seek(&mut self, to: Duration, cx: &mut Context<Self>) {
        let Some(playbin) = self.playbin.as_ref().filter(|_| self.seekable) else { return };
        let to = to.min(self.duration);
        let at = gst::ClockTime::from_nseconds(to.as_nanos() as u64);
        if playbin.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, at).is_ok() {
            self.ended = false;
            self.position = to;
            cx.notify();
        }
    }

    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        self.muted = muted;
        if let Some(playbin) = &self.playbin {
            playbin.set_property("mute", muted);
        }
        cx.notify();
    }

    pub fn set_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        self.volume = volume.clamp(0., 1.);
        self.muted = false;
        if let Some(playbin) = &self.playbin {
            playbin.set_property("volume", self.volume);
            playbin.set_property("mute", false);
        }
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        cx.later(TICK, |this, cx| {
            if !this.playing {
                this.ticking = false;
                return;
            }
            if let Some(at) = this.playbin.as_ref().and_then(|p| p.query_position::<gst::ClockTime>()) {
                this.position = at.into();
                cx.notify();
            }
            this.tick(cx);
        });
    }

    fn fail(&mut self, cx: &mut Context<Self>) {
        self.failed = true;
        self.playing = false;
        close(self.playbin.take());
        cx.notify();
    }

    fn listen(&mut self, mut said: UnboundedReceiver<Said>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(said) = said.recv().await {
                if this.update(cx, |this, cx| this.hear(said, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn hear(&mut self, said: Said, cx: &mut Context<Self>) {
        let Some(playbin) = self.playbin.clone() else { return };
        match said {
            Said::Ready if self.ready => return,
            Said::Ready => {
                if self.track == Track::Video && playbin.property::<i32>("n-video") == 0 {
                    return self.fail(cx);
                }
                self.ready = true;
                let mut seeking = gst::query::Seeking::new(gst::Format::Time);
                self.seekable = playbin.query(&mut seeking) && seeking.result().0;
                self.duration = playbin.query_duration::<gst::ClockTime>().map(Into::into).unwrap_or_default();
            }
            Said::Ended => {
                self.playing = false;
                self.ended = true;
                self.position = self.duration;
                let _ = playbin.set_state(gst::State::Paused);
            }
            Said::Failed => return self.fail(cx),
        }
        cx.notify();
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        close(self.playbin.take());
    }
}

/// Stopping waits for the decoders, never on the main thread.
fn close(playbin: Option<gst::Element>) {
    if let Some(playbin) = playbin {
        rv_desktop::runtime().spawn_blocking(move || {
            let _ = playbin.set_state(gst::State::Null);
        });
    }
}

type Prepared = (gst::Element, UnboundedReceiver<Said>);

fn prepare(path: &Path, feed: Feed) -> Result<Prepared, String> {
    gst::init().map_err(|e| e.to_string())?;
    let uri = gst::glib::filename_to_uri(path, None).map_err(|e| e.to_string())?;
    let playbin = gst::ElementFactory::make("playbin").build().map_err(|e| e.to_string())?;
    playbin.set_property("uri", uri.as_str());
    // A phone's video says how it was held.
    if let Ok(upright) = gst::ElementFactory::make("videoflip").property_from_str("video-direction", "auto").build() {
        playbin.set_property("video-filter", &upright);
    }
    let sink = gst_app::AppSink::builder()
        .caps(&gst_video::VideoCapsBuilder::new().format(gst_video::VideoFormat::Bgra).build())
        .max_buffers(2)
        .drop(true)
        .build();
    let first = feed.clone();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_preroll(move |sink| {
                hand_over(sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?, &first);
                Ok(gst::FlowSuccess::Ok)
            })
            .new_sample(move |sink| {
                hand_over(sink.pull_sample().map_err(|_| gst::FlowError::Eos)?, &feed);
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    playbin.set_property("video-sink", &sink);
    let (told, said) = unbounded_channel();
    let bus = playbin.bus().ok_or("playbin without a bus")?;
    bus.set_sync_handler(move |_, message| {
        relay(message, &told);
        gst::BusSyncReply::Drop
    });
    if playbin.set_state(gst::State::Paused).is_err() {
        let _ = playbin.set_state(gst::State::Null);
        return Err("it does not play".into());
    }
    Ok((playbin, said))
}

fn relay(message: &gst::Message, told: &UnboundedSender<Said>) {
    let _ = match message.view() {
        gst::MessageView::AsyncDone(_) => told.send(Said::Ready),
        gst::MessageView::Eos(_) => told.send(Said::Ended),
        gst::MessageView::Error(error) => {
            eprintln!("Media not played: {}", error.error());
            told.send(Said::Failed)
        }
        _ => return,
    };
}

/// The picture's own memory, held mapped until it is uploaded.
struct Mapped(gst::MappedBuffer<gst::buffer::Readable>, usize);

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        self.0.get(self.1..).unwrap_or_default()
    }
}

fn hand_over(sample: gst::Sample, feed: &Feed) {
    let Some(info) = sample.caps().and_then(|caps| gst_video::VideoInfo::from_caps(caps).ok()) else { return };
    let Some(buffer) = sample.buffer_owned() else { return };
    let laid = buffer.meta::<gst_video::VideoMeta>().map(|meta| (meta.stride()[0], meta.offset()[0]));
    let (stride, offset) = laid.unwrap_or((info.stride()[0], info.offset()[0]));
    let (Ok(mapped), Ok(stride)) = (buffer.into_mapped_buffer_readable(), u32::try_from(stride)) else { return };
    feed.push(Frame { width: info.width(), height: info.height(), stride, pixels: Box::new(Mapped(mapped, offset)) });
}

/// `1:05`, `1:02:03`.
pub fn clock(at: Duration) -> String {
    let seconds = at.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_clock_shows_hours_only_past_one() {
        assert_eq!(clock(Duration::from_millis(65_900)), "1:05");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(clock(Duration::ZERO), "0:00");
    }
}
