//! WhatsApp calls carried by the app. The library speaks the call
//! (signalling, relay, MLow, H.264 packets); its audio is 16 kHz mono in 60 ms
//! frames, which this engine serves on a socket of its own on 127.0.0.1 so that
//! the app's audio engine (the voice sidecar, Android's recorder and player) can
//! carry it whichever process holds the engine. Each frame is 960 samples,
//! little-endian i16 (1920 bytes), both ways; the first line the client sends
//! is the token the `call` frame gave it. A second connection, `<token> video`,
//! carries the video ([`crate::call_video`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use whatsapp_rust::async_channel;
use whatsapp_rust::types::call::CallAction;
use whatsapp_rust::voip::CallHandle;

use crate::call_video::{self, Down, Link, News, Up};
use crate::engine::{Engine, Ringing};
use crate::wire::{Call, Command, Frame};

/// One frame of a call's audio: 60 ms at 16 kHz, mono.
pub const FRAME_SAMPLES: usize = 960;
const FRAME_BYTES: usize = FRAME_SAMPLES * 2;
const HEALTH_EVERY: Duration = Duration::from_secs(30);

/// Frames that crossed the app's socket, each way.
#[derive(Default)]
struct Flow {
    microphone: AtomicU32,
    speaker: AtomicU32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Sample {
    microphone: u32,
    speaker: u32,
    rtp: u32,
    srtp_failed: u32,
    delivered: u32,
    concealed: u32,
    sink_dropped: u32,
}

impl Sample {
    fn of(handle: &CallHandle, flow: &Flow) -> Self {
        let stats = handle.media_stats();
        Self {
            microphone: flow.microphone.load(Ordering::Relaxed),
            speaker: flow.speaker.load(Ordering::Relaxed),
            rtp: stats.rtp_received,
            srtp_failed: stats.srtp_unprotect_failed,
            delivered: stats.audio_frames_delivered,
            concealed: stats.audio_frames_concealed,
            sink_dropped: stats.audio_sink_dropped,
        }
    }
}

/// One line on each hop of the call's audio over the last window, a warning
/// naming the hops that carried nothing.
fn health(before: &Sample, after: &Sample) -> (log::Level, String) {
    let microphone = after.microphone.saturating_sub(before.microphone);
    let speaker = after.speaker.saturating_sub(before.speaker);
    let rtp = after.rtp.saturating_sub(before.rtp);
    let delivered = after.delivered.saturating_sub(before.delivered);
    let line = format!(
        "call audio: app microphone +{microphone}, relay RTP +{rtp} (SRTP failed +{}), \
         delivered +{delivered} (concealed +{}, sink dropped +{}), app speaker +{speaker}",
        after.srtp_failed.saturating_sub(before.srtp_failed),
        after.concealed.saturating_sub(before.concealed),
        after.sink_dropped.saturating_sub(before.sink_dropped),
    );
    let idle: Vec<&str> = [
        (microphone, "app microphone"),
        (rtp, "relay RTP"),
        (delivered, "delivered"),
        (speaker, "app speaker"),
    ]
    .into_iter()
    .filter(|(moved, _)| *moved == 0)
    .map(|(_, hop)| hop)
    .collect();
    if idle.is_empty() {
        (log::Level::Info, line)
    } else {
        (
            log::Level::Warn,
            format!("{line}; nothing on {}", idle.join(", ")),
        )
    }
}

/// The call's socket and video, from answering or placing it to running it.
struct Media {
    address: String,
    flow: Arc<Flow>,
    up: async_channel::Receiver<Up>,
    down: async_channel::Sender<Down>,
    link: Link,
    video_call: bool,
}

/// The call carried here, at most one.
pub(crate) struct Active {
    pub id: String,
    pub handle: CallHandle,
    pub group: bool,
}

/// The call's socket: where the app connects, and the library's ends.
struct Bridge {
    address: String,
    flow: Arc<Flow>,
    microphone: async_channel::Receiver<Vec<i16>>,
    speaker: async_channel::Sender<Vec<i16>>,
    up: async_channel::Receiver<Up>,
    down: async_channel::Sender<Down>,
}

/// Listens on 127.0.0.1 until the call stops: the app's first connection with
/// the token carries the audio, its microphone into the library and the
/// library's playout out; one with `<token> video` carries the video.
async fn bridge(stopped: tokio::sync::watch::Receiver<bool>) -> std::io::Result<Bridge> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let token = crate::engine::random_token();
    let address = format!("{}#{token}", listener.local_addr()?);
    let (mic_tx, microphone) = async_channel::bounded::<Vec<i16>>(8);
    let (speaker, spk_rx) = async_channel::bounded::<Vec<i16>>(8);
    let (up_tx, up) = async_channel::bounded::<Up>(8);
    let (down, down_rx) = async_channel::bounded::<Down>(16);
    let audio = Arc::new(std::sync::Mutex::new(Some((mic_tx, spk_rx))));
    let video = Arc::new(std::sync::Mutex::new(Some((up_tx, down_rx))));
    let flow = Arc::new(Flow::default());
    let carried = flow.clone();
    let mut stopped_listen = stopped.clone();
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                _ = stopped_listen.changed() => return,
            };
            let Ok((socket, _)) = accepted else { return };
            let (token, audio, video, stopped, flow) = (
                token.clone(),
                audio.clone(),
                video.clone(),
                stopped.clone(),
                carried.clone(),
            );
            tokio::spawn(async move {
                let _ = socket.set_nodelay(true);
                let (read, write) = socket.into_split();
                let mut read = BufReader::new(read);
                let mut line = String::new();
                let said =
                    tokio::time::timeout(Duration::from_secs(5), read.read_line(&mut line)).await;
                if !matches!(said, Ok(Ok(_))) {
                    return;
                }
                let line = line.trim_end();
                if line == token {
                    let ends = audio.lock().expect("audio").take();
                    if let Some((mic_tx, spk_rx)) = ends {
                        carry_audio(read, write, mic_tx, spk_rx, stopped, flow).await;
                    }
                } else if line.strip_suffix(" video") == Some(token.as_str()) {
                    let ends = video.lock().expect("video").take();
                    if let Some((up_tx, down_rx)) = ends {
                        let mut stopped = stopped;
                        tokio::select! {
                            _ = call_video::pump(read, write, up_tx, down_rx) => {}
                            _ = stopped.changed() => {}
                        }
                    }
                }
            });
        }
    });
    Ok(Bridge {
        address,
        flow,
        microphone,
        speaker,
        up,
        down,
    })
}

/// The app's microphone into the library, the library's playout out, in frames
/// of [`FRAME_BYTES`], until either side closes.
async fn carry_audio(
    mut read: BufReader<tokio::net::tcp::OwnedReadHalf>,
    mut write: tokio::net::tcp::OwnedWriteHalf,
    mic_tx: async_channel::Sender<Vec<i16>>,
    spk_rx: async_channel::Receiver<Vec<i16>>,
    stopped: tokio::sync::watch::Receiver<bool>,
    flow: Arc<Flow>,
) {
    let mut stopped_in = stopped.clone();
    let flow_in = flow.clone();
    let inbound = async move {
        let mut bytes = vec![0u8; FRAME_BYTES];
        loop {
            tokio::select! {
                read = read.read_exact(&mut bytes) => {
                    if read.is_err() { return; }
                    let frame = bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
                    flow_in.microphone.fetch_add(1, Ordering::Relaxed);
                    // A full queue drops the frame: the library is behind, not the app.
                    let _ = mic_tx.try_send(frame);
                }
                _ = stopped_in.changed() => return,
            }
        }
    };
    let mut stopped_out = stopped;
    let outbound = async move {
        loop {
            tokio::select! {
                frame = spk_rx.recv() => {
                    let Ok(frame) = frame else { return };
                    let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
                    if write.write_all(&bytes).await.is_err() { return; }
                    flow.speaker.fetch_add(1, Ordering::Relaxed);
                }
                _ = stopped_out.changed() => return,
            }
        }
    };
    tokio::join!(inbound, outbound);
}

impl Engine {
    fn call_frame(&self, id: &str, from: &str, state: &str, audio: &str, reason: &str) {
        let call = Call {
            id: id.to_owned(),
            from: from.to_owned(),
            group: String::new(),
            video: false,
            members: None,
            state: state.to_owned(),
            audio: audio.to_owned(),
            reason: reason.to_owned(),
        };
        self.emit(Frame::Call { call });
    }

    pub(crate) fn finish_ring(&self, id: &str) {
        let ringing = self.calls.lock().expect("calls").remove(id);
        if let Some(ringing) = ringing {
            self.call_frame(id, &ringing.creator.to_string(), "ended", "", "");
        }
    }

    /// Answers the call ringing here (`cmd.id`), a video call with this side's
    /// camera off: `connecting` with the call's socket, `active` once the media
    /// flows, `ended` when it stops.
    pub(crate) async fn accept_call(self: Arc<Self>, cmd: Command) {
        let ringing = self.calls.lock().expect("calls").remove(&cmd.id);
        let (
            Some(Ringing {
                creator, incoming, ..
            }),
            Some(client),
        ) = (ringing, self.ready())
        else {
            return self.call_frame(&cmd.id, "", "ended", "", "not_ringing");
        };
        let peer = self.canonical(&creator).await.to_string();
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let Ok(bridge) = bridge(stopped).await else {
            return self.call_frame(&cmd.id, &peer, "ended", "", "audio_failed");
        };
        let video_call = matches!(&incoming.action, CallAction::Offer { is_video: true, .. });
        let link = Link::new();
        let Bridge {
            address,
            flow,
            microphone,
            speaker,
            up,
            down,
        } = bridge;
        let voip = client.voip();
        let accept = voip.accept(&incoming).audio(microphone, speaker);
        let accept = if video_call {
            let (source, sink) = link.endpoints();
            accept.video(source, sink)
        } else {
            accept
        };
        match accept.start().await {
            Ok(handle) => {
                let media = Media {
                    address,
                    flow,
                    up,
                    down,
                    link,
                    video_call,
                };
                self.run_call(cmd.id, peer, handle, media, stop).await
            }
            Err(e) => {
                log::warn!("call not accepted: {e}");
                let _ = stop.send(true);
                self.call_frame(&cmd.id, &peer, "ended", "", "accept_failed");
            }
        }
    }

    /// Calls one person audio first, or the selected group members with video.
    pub(crate) async fn place_call(self: Arc<Self>, cmd: Command) {
        let Some(peer) = crate::content::valid_chat(&cmd.chat) else {
            return self.call_frame(&cmd.id, &cmd.chat, "ended", "", "not_callable");
        };
        let Some(client) = self.ready() else {
            return self.call_frame(&cmd.id, &cmd.chat, "ended", "", "not_connected");
        };
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let Ok(bridge) = bridge(stopped).await else {
            return self.call_frame(&cmd.id, &cmd.chat, "ended", "", "audio_failed");
        };
        let Bridge {
            address,
            flow,
            microphone,
            speaker,
            up,
            down,
        } = bridge;
        let link = Link::new();
        let video_call = crate::content::is_group(&cmd.chat);
        let started = if video_call {
            let Some(targets) = self.selected_members(&peer, &cmd.members).await else {
                return self.call_frame(&cmd.id, &cmd.chat, "ended", "", "invalid_members");
            };
            let (source, sink) = link.endpoints();
            client
                .voip()
                .group_call(&targets)
                .group(peer)
                .audio(microphone, speaker)
                .video(source, sink)
                .start()
                .await
        } else {
            client
                .voip()
                .call(&peer)
                .audio(microphone, speaker)
                .start()
                .await
        };
        match started {
            Ok(handle) => {
                let id = handle.call_id().to_owned();
                // The app knows the call by the id it asked with until this frame names the real one.
                self.call_frame(&cmd.id, &cmd.chat, "placed", &id, "");
                let media = Media {
                    address,
                    flow,
                    up,
                    down,
                    link,
                    video_call,
                };
                self.run_call(id, cmd.chat, handle, media, stop).await;
            }
            Err(e) => {
                log::warn!("call not placed: {e}");
                let _ = stop.send(true);
                self.call_frame(&cmd.id, &cmd.chat, "ended", "", "place_failed");
            }
        }
    }

    async fn run_call(
        self: Arc<Self>,
        id: String,
        peer: String,
        handle: CallHandle,
        media: Media,
        stop: tokio::sync::watch::Sender<bool>,
    ) {
        let group = handle.group_state().is_some();
        if let Some(previous) = self.active.lock().await.replace(Active {
            group,
            id: id.clone(),
            handle: handle.clone(),
        }) {
            let _ = previous.handle.terminate().await;
        }
        self.emit(Frame::Call {
            call: Call {
                id: id.clone(),
                from: peer.clone(),
                group: String::new(),
                members: group.then(Vec::new),
                video: media.video_call,
                state: "connecting".into(),
                audio: media.address,
                reason: String::new(),
            },
        });
        let (news_tx, news) = async_channel::bounded::<News>(8);
        let video = tokio::spawn(call_video::drive(
            media.link,
            handle.clone(),
            media.up,
            media.down,
            news,
            media.video_call,
            group.then(|| self.clone()),
        ));
        let health_handle = handle.clone();
        let flow = media.flow.clone();
        let health_check = tokio::spawn(async move {
            let mut every =
                tokio::time::interval_at(tokio::time::Instant::now() + HEALTH_EVERY, HEALTH_EVERY);
            let mut before = Sample::of(&health_handle, &flow);
            loop {
                every.tick().await;
                let after = Sample::of(&health_handle, &flow);
                let (level, line) = health(&before, &after);
                log::log!(level, "{line}");
                before = after;
            }
        });
        let mut events = handle.take_events();
        let engine = Arc::clone(&self);
        let (watch_id, watch_peer) = (id.clone(), peer.clone());
        let watcher = tokio::spawn(async move {
            let Some(events) = events.as_mut() else {
                return;
            };
            let mut active = false;
            let mut foreign = 0u32;
            let mut dropped = 0u64;
            while let Ok(event) = events.recv().await {
                use whatsapp_rust::voip::CallEvent;
                match event {
                    CallEvent::MediaConnected if !active && !group => {
                        active = true;
                        engine.call_frame(&watch_id, &watch_peer, "active", "", "");
                    }
                    CallEvent::PeerVideoStateChanged {
                        state,
                        upgrade_token,
                        ..
                    } if !group => {
                        let _ = news_tx.try_send(News::Peer {
                            state,
                            token: upgrade_token,
                        });
                    }
                    CallEvent::VideoKeyframeNeeded => {
                        let _ = news_tx.try_send(News::KeyframeNeeded);
                    }
                    CallEvent::RelayAllocated => log::info!("call relay allocated"),
                    CallEvent::RelayAllocateFailed(code) => {
                        log::warn!("call relay allocate failed: {code}");
                    }
                    CallEvent::RelayAllocateTimedOut => log::warn!("call relay allocate timed out"),
                    CallEvent::RelayReconnectTimedOut => {
                        log::warn!("call relay reconnect timed out");
                    }
                    CallEvent::MediaSetupFailed(why) => {
                        log::warn!("call media setup failed: {why}")
                    }
                    CallEvent::OutboundMediaDropped { packets, .. } => {
                        dropped += u64::from(packets);
                        if dropped == u64::from(packets) {
                            log::warn!(
                                "call media held back by the relay: {packets} packets dropped"
                            );
                        }
                    }
                    CallEvent::Closed(reason) => {
                        log::info!("call media closed: {reason:?}");
                        return;
                    }
                    CallEvent::AudioCodecSwitched {
                        from,
                        to,
                        source,
                        packets_observed,
                    } => {
                        log::info!(
                            "call audio codec {from:?} -> {to:?} ({source:?}, after {packets_observed} packets)"
                        );
                    }
                    CallEvent::AudioCodecSourceIsFixed {
                        sending,
                        peer_expects,
                        ..
                    } => {
                        log::warn!(
                            "call audio sends {sending:?}, the peer expects {peer_expects:?}"
                        );
                    }
                    CallEvent::ForeignAudio(_) => {
                        foreign += 1;
                        if foreign == 1 {
                            log::warn!("call audio: standard Opus arrives and nothing decodes it");
                        }
                    }
                    CallEvent::AudioSilent {
                        silent_for_ms,
                        rtp_received,
                        frames_produced,
                        dominant_reason,
                    } => {
                        log::warn!(
                            "call audio silent for {silent_for_ms:?}: {rtp_received} packets, {frames_produced} frames, {dominant_reason:?}"
                        );
                    }
                    CallEvent::AudioReceptionStalled { silent_for_ms } => {
                        log::warn!("call audio stopped arriving for {silent_for_ms:?}");
                    }
                    CallEvent::AudioFormatMismatch {
                        expected_rate,
                        received_rates,
                    } => {
                        log::warn!(
                            "call audio rate {expected_rate} offered, the peer chose {received_rates:?}"
                        );
                    }
                    _ => {}
                }
            }
        });
        handle.wait_ended().await;
        health_check.abort();
        watcher.abort();
        video.abort();
        let _ = stop.send(true);
        let mut active = self.active.lock().await;
        if active.as_ref().is_some_and(|a| a.id == id) {
            *active = None;
        }
        drop(active);
        self.call_frame(&id, &peer, "ended", "", "over");
    }

    /// Hangs up the call carried here.
    pub(crate) async fn hangup_call(self: Arc<Self>, cmd: Command) {
        let active = self
            .active
            .lock()
            .await
            .take_if(|a| cmd.id.is_empty() || a.id == cmd.id);
        if let Some(active) = active {
            let _ = active.handle.terminate().await;
        }
    }

    /// Mutes (`text` "on") or unmutes the call carried here; the other side is told.
    pub(crate) async fn mute_call(self: Arc<Self>, cmd: Command) {
        let handle = self
            .active
            .lock()
            .await
            .as_ref()
            .filter(|a| a.id == cmd.id)
            .map(|a| a.handle.clone());
        if let Some(handle) = handle {
            let _ = handle.set_muted(cmd.text == "on").await;
        }
    }

    /// The other side ended or refused the call carried here.
    pub(crate) async fn remote_ended(&self, id: &str) {
        let handle = self
            .active
            .lock()
            .await
            .as_ref()
            .filter(|a| a.id == id)
            .map(|a| a.handle.clone());
        if let Some(handle) = handle {
            handle.hangup_local().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(n: u32) -> Sample {
        Sample {
            microphone: n,
            speaker: n,
            rtp: n,
            srtp_failed: 0,
            delivered: n,
            concealed: 0,
            sink_dropped: 0,
        }
    }

    #[test]
    fn a_window_where_every_hop_moved_is_information() {
        let (level, line) = health(&sample(0), &sample(500));
        assert_eq!(level, log::Level::Info);
        assert!(line.contains("relay RTP +500"), "{line}");
    }

    #[test]
    fn a_window_where_the_relay_went_quiet_names_the_dead_hops() {
        let before = sample(500);
        let after = Sample {
            microphone: 1000,
            srtp_failed: 3,
            ..before
        };
        let (level, line) = health(&before, &after);
        assert_eq!(level, log::Level::Warn);
        assert!(
            line.ends_with("nothing on relay RTP, delivered, app speaker"),
            "{line}"
        );
        assert!(line.contains("SRTP failed +3"), "{line}");
    }

    #[tokio::test]
    async fn a_video_connection_reaches_the_video_link_and_a_wrong_token_nothing() {
        let (_stop, stopped) = tokio::sync::watch::channel(false);
        let bridge = bridge(stopped).await.unwrap();
        let (host, token) = bridge.address.split_once('#').unwrap();
        let mut stranger = tokio::net::TcpStream::connect(host).await.unwrap();
        stranger.write_all(b"nope video\n").await.unwrap();
        let mut socket = tokio::net::TcpStream::connect(host).await.unwrap();
        socket
            .write_all(format!("{token} video\n").as_bytes())
            .await
            .unwrap();
        socket
            .write_all(&[call_video::UP_SENDING, 1, 0, 0, 0, 1])
            .await
            .unwrap();
        assert_eq!(bridge.up.recv().await.unwrap(), Up::Sending(true));
        bridge.down.send(Down::Peer(true)).await.unwrap();
        let mut message = [0u8; 6];
        socket.read_exact(&mut message).await.unwrap();
        assert_eq!(message, [call_video::DOWN_PEER, 1, 0, 0, 0, 1]);
    }
}
