//! A sound file played back, to be listened to before it is sent.

use std::path::Path;

use gstreamer as gst;
use gstreamer::prelude::*;

pub struct Playback {
    pipeline: gst::Element,
    playing: bool,
}

impl Playback {
    pub fn start(path: &Path) -> Result<Self, String> {
        gst::init().map_err(|e| e.to_string())?;
        let uri = url::Url::from_file_path(path).map_err(|()| "no such file".to_owned())?;
        let pipeline = gst::ElementFactory::make("playbin3")
            .property("uri", uri.as_str())
            .build()
            .map_err(|e| e.to_string())?;
        let mut playback = Playback { pipeline, playing: false };
        playback.toggle();
        Ok(playback)
    }

    pub fn toggle(&mut self) {
        self.playing = !self.playing;
        let state = if self.playing { gst::State::Playing } else { gst::State::Paused };
        self.playing &= self.pipeline.set_state(state).is_ok();
    }

    /// Whether it plays. Once it has, or if it cannot, it is back at its start.
    pub fn playing(&mut self) -> bool {
        let over = [gst::MessageType::Eos, gst::MessageType::Error];
        if self.playing && self.pipeline.bus().is_some_and(|bus| bus.pop_filtered(&over).is_some()) {
            self.playing = false;
            let _ = self.pipeline.set_state(gst::State::Ready);
        }
        self.playing
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
