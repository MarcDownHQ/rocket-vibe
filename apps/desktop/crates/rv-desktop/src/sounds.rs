//! The app's sounds (`assets/sounds`), embedded and played through GStreamer's
//! playbin: one-shot cues, and the ringtone, the ringback or the hold music in a loop.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gstreamer as gst;
use gstreamer::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Ringtone,
    Ringback,
    /// While nobody else is in the call.
    HoldMusic,
    Join,
    Leave,
    Mute,
    Unmute,
    Missed,
    /// A notification for a new message, where the app plays its own (Windows).
    Message,
}

impl Sound {
    fn file(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Ringtone => ("ringtone.ogg", include_bytes!("../../../../../assets/sounds/ringtone.ogg")),
            Self::Ringback => ("ringback.ogg", include_bytes!("../../../../../assets/sounds/ringback.ogg")),
            Self::HoldMusic => ("hold-music.ogg", include_bytes!("../../../../../assets/sounds/hold-music.ogg")),
            Self::Join => ("cue-join.ogg", include_bytes!("../../../../../assets/sounds/cue-join.ogg")),
            Self::Leave => ("cue-leave.ogg", include_bytes!("../../../../../assets/sounds/cue-leave.ogg")),
            Self::Mute => ("cue-mute.ogg", include_bytes!("../../../../../assets/sounds/cue-mute.ogg")),
            Self::Unmute => ("cue-unmute.ogg", include_bytes!("../../../../../assets/sounds/cue-unmute.ogg")),
            Self::Missed => ("cue-missed.ogg", include_bytes!("../../../../../assets/sounds/cue-missed.ogg")),
            Self::Message => ("cue-message.ogg", include_bytes!("../../../../../assets/sounds/cue-message.ogg")),
        }
    }
}

/// playbin reads a file: the sound is written once to the cache, again when it changed.
fn path(sound: Sound) -> Option<PathBuf> {
    let (name, bytes) = sound.file();
    let dir = glib::user_cache_dir().join("rocket-vibe-rs").join("sounds");
    let path = dir.join(name);
    if std::fs::read(&path).is_ok_and(|b| b == bytes) {
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

/// A looping sound: it stops when dropped.
pub struct Player {
    stopped: Arc<AtomicBool>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

fn run(sound: Sound, looped: bool, stopped: &AtomicBool) -> Option<()> {
    let uri = glib::filename_to_uri(path(sound)?, None).ok()?;
    let playbin = gst::ElementFactory::make("playbin").build().ok()?;
    playbin.set_property("uri", uri.as_str());
    let bus = playbin.bus()?;
    let started = playbin.set_state(gst::State::Playing).is_ok();
    while started && !stopped.load(Ordering::Relaxed) {
        let message = bus
            .timed_pop_filtered(gst::ClockTime::from_mseconds(100), &[gst::MessageType::Eos, gst::MessageType::Error]);
        match message.as_ref().map(|m| m.view()) {
            None => {}
            Some(gst::MessageView::Eos(_)) if looped => {
                let _ = playbin.seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::ZERO);
            }
            Some(_) => break,
        }
    }
    let _ = playbin.set_state(gst::State::Null);
    Some(())
}

/// The sound has a thread of its own until its end: no interface's main loop to rely on.
fn start(sound: Sound, looped: bool) -> Option<Arc<AtomicBool>> {
    gst::init().ok()?;
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = stopped.clone();
    std::thread::Builder::new().name("sound".into()).spawn(move || run(sound, looped, &flag)).ok()?;
    Some(stopped)
}

/// Once, to its end. Without an audio device it stays silent.
pub fn play(sound: Sound) {
    start(sound, false);
}

/// Over and over until the player is dropped.
pub fn looped(sound: Sound) -> Option<Player> {
    start(sound, true).map(|stopped| Player { stopped })
}
