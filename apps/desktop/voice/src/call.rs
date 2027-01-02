//! A call carried natively for a provider other than LiveKit: rv-call speaks the
//! provider's signalling (Jitsi Meet, Chime), this drives one libwebrtc peer
//! connection with it, and the audio goes through the same chain as LiveKit's
//! (audio.rs: devices, echo canceller, noise remover, per-person mix). Video goes
//! through video.rs as LiveKit's does: this side's camera and screen captures as
//! tracks of the peer connection, the remote ones to the app's frame stream.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::ceiling::Ceiling;
use crate::pcm_rate::{Decimator, upsampled};

use livekit::webrtc::audio_source::AudioSourceOptions;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::ice_candidate::IceCandidate;
use livekit::webrtc::media_stream_track::MediaStreamTrack;
use livekit::webrtc::peer_connection::{
    AnswerOptions, IceGatheringState, OfferOptions, PeerConnection, PeerConnectionState, SignalingState,
};
use livekit::webrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
use livekit::webrtc::peer_connection_factory::{IceServer, IceTransportsType, PeerConnectionFactory, RtcConfiguration};
use livekit::webrtc::rtp_parameters::DegradationPreference;
use livekit::webrtc::rtp_sender::RtpSender;
use livekit::webrtc::session_description::{SdpType, SessionDescription};
use livekit::webrtc::stats::{IceCandidateType, IceServerTransportProtocol, RtcStats};
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_track::RtcVideoTrack;
use rv_call::{CallSignaling, Candidate, Event as CallEvent, LocalVideo, Member as CallMember, RemoteVideo, VideoKind};
use rv_voice_protocol::frames::Source;
use rv_voice_protocol::{
    CandidateKind, Command, ConnectionState as State, Event, MediaPath, MediaSample, MediaState, Participant, Picture,
    ScreenQuality, Transport,
};
use tokio::sync::mpsc;

use crate::gathering::Gathering;
use crate::pcm_video::{self, PcmVideo};
use crate::recovery::{Next, Recovery};
use crate::video::{self, Capture, Frames, Internal, Watched};
use crate::{RECOVERY, audio, diagnose, emit, error, level, report};

/// Where a call's video goes: the app's frame stream, once it said, and
/// whether captures are the test pattern (`RV_VOICE_FAKE_VIDEO=pattern`).
#[derive(Clone)]
pub struct VideoOut {
    pub frames: Option<Arc<Frames>>,
    pub fake: bool,
    pub external: bool,
}

enum Peer {
    Candidate(IceCandidate),
    /// A relay, by its URL, that one of the networks could not use.
    Refused(String),
    State(PeerConnectionState),
    Gathered,
    Track {
        stream: String,
        id: String,
        track: livekit::webrtc::audio_track::RtcAudioTrack,
    },
    Video {
        stream: String,
        id: String,
        track: RtcVideoTrack,
    },
}

/// How long an offer waits for ICE gathering before it goes with what was found.
const GATHERING: Duration = Duration::from_secs(5);
/// How long it waits once a candidate exists: gathering may never say it is done,
/// and one relay candidate is all a relayed call needs.
const FIRST_CANDIDATE: Duration = Duration::from_millis(500);
/// [`GATHERING`] for a session that [`CallSignaling::leaves_early`]: with the
/// loop's tick, its descriptions are out within 1.5 s.
const LEAVES_BY: Duration = Duration::from_millis(1300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Renewal {
    #[default]
    Change,
    Restart,
    Fresh,
}

/// The loudness, as the provider reports it, above which a member speaks.
const SPEAKING: f32 = 0.15;

/// How often a lost call is joined again before it is given up, and the pause
/// before each try.
const REJOIN_DELAYS: [u64; 5] = [1, 2, 4, 8, 15];

/// How one joined session stopped.
enum Stop {
    /// This side hung up or the app went away: the call is over.
    Left,
    /// The connection, the media or the conference went away: worth joining again.
    Lost(String),
    /// The provider ended it for good: joining again would not bring it back.
    Over(String),
}

/// Runs one call until it ends, then reports `Disconnected`. A call lost on the
/// way (the signalling socket dropped, the media failed, the focus ended or
/// replaced the session) is joined again with a new peer connection while the
/// window shows `Reconnecting`, keeping the microphone and deafen choices; it is
/// reported ended only when every rejoin failed, with the last reason.
pub async fn run<S, J, F>(
    join: J,
    fake: bool,
    video_out: VideoOut,
    commands: &mut mpsc::UnboundedReceiver<Result<Command, ()>>,
) where
    S: CallSignaling + Send + 'static,
    J: Fn() -> F,
    F: std::future::Future<Output = Result<S, rv_call::Error>>,
{
    emit(Event::State { state: State::Connecting });
    let mut session = match join().await {
        Ok(session) => session,
        Err(e) => {
            diagnose(&format!("call: join failed: {e}"));
            emit(Event::State { state: State::Disconnected });
            emit(Event::Disconnected { reason: "connect_failed".into() });
            return;
        }
    };
    let mix = audio::Mix::new();
    let (mut sound, input, output) = audio::Audio::start(mix.clone(), fake, "", "");
    report((input, output));
    let (mut factory, mut microphone) = media(&sound);
    let (internal, mut captures) = mpsc::unbounded_channel();
    let mut call = Call::new(mix);
    call.video = Some(Videos { apart: session.screen_apart(), ..Videos::new(video_out, internal) });
    emit(Event::CallVideo { camera: session.can_send(VideoKind::Camera), screen: session.can_send(VideoKind::Screen) });
    let mut tries = 0;
    let reason = loop {
        let stop =
            joined(&mut session, &mut factory, &mut microphone, &mut sound, &mut call, commands, &mut captures).await;
        call.reset();
        let reason = match stop {
            Stop::Left => break "client_initiated".to_owned(),
            Stop::Over(reason) => break reason,
            Stop::Lost(reason) if session.rejoinable() => reason,
            Stop::Lost(reason) => break reason,
        };
        (factory, microphone) = media(&sound);
        diagnose(&format!("call: lost ({reason}), joining again"));
        if call.connected {
            tries = 0;
        }
        call.connected = false;
        let Some(delay) = REJOIN_DELAYS.get(tries) else { break reason };
        tries += 1;
        emit(Event::State { state: State::Reconnecting });
        if !wait(Duration::from_secs(*delay), commands, &mut call, &microphone, &mut sound, &mut captures).await {
            break "client_initiated".to_owned();
        }
        match join().await {
            Ok(next) => {
                session = next;
                if !call.microphone {
                    let _ = session.set_muted(true).await;
                }
            }
            Err(e) => {
                diagnose(&format!("call: rejoin failed: {e}"));
                if tries >= REJOIN_DELAYS.len() {
                    break reason;
                }
            }
        }
    };
    call.video = None;
    drop(sound);
    diagnose(&format!("call: ended ({reason})"));
    emit(Event::State { state: State::Disconnected });
    emit(Event::Disconnected { reason });
}

/// Waits `delay` between two tries, still taking the window's commands: false
/// when the user hung up meanwhile.
async fn wait(
    delay: Duration,
    commands: &mut mpsc::UnboundedReceiver<Result<Command, ()>>,
    call: &mut Call,
    microphone: &livekit::webrtc::audio_track::RtcAudioTrack,
    sound: &mut audio::Audio,
    captures: &mut mpsc::UnboundedReceiver<Internal>,
) -> bool {
    let deadline = tokio::time::sleep(delay);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return true,
            command = commands.recv() => match command {
                None | Some(Ok(Command::Disconnect)) => return false,
                Some(command) => local(command, call, microphone, sound),
            },
            Some(news) = captures.recv() => {
                if let Some(video) = &mut call.video {
                    video.news(news);
                }
            }
        }
    }
}

/// A window command that needs no session: devices, volumes, deafen, the
/// microphone's own state (told to the room on the next join).
fn local(
    command: Result<Command, ()>,
    call: &mut Call,
    microphone: &livekit::webrtc::audio_track::RtcAudioTrack,
    sound: &mut audio::Audio,
) {
    match command {
        Err(()) => error("invalid_command"),
        Ok(Command::SetMicrophone { enabled }) => {
            call.microphone = enabled;
            call.apply(microphone);
        }
        Ok(Command::SetDeafened { deafened }) => {
            call.deafened = deafened;
            call.apply(microphone);
        }
        Ok(Command::ListDevices) => {
            let (inputs, outputs) = audio::devices();
            emit(Event::Devices { inputs, outputs });
        }
        Ok(Command::SetInput { device }) => report((sound.set_input(&device), audio::Opened::Chosen)),
        Ok(Command::SetOutput { device }) => report((audio::Opened::Chosen, sound.set_output(&device))),
        Ok(Command::SetParticipantVolume { identity, volume, muted }) => call.mix.set_gain(&identity, volume, muted),
        Ok(Command::SetInputVolume { volume }) => call.mix.set_input_volume(volume),
        Ok(Command::SetOutputVolume { volume }) => call.mix.set_output_volume(volume),
        Ok(Command::SetNoiseSuppression { enabled }) => call.mix.set_denoise(enabled),
        Ok(Command::ListScreens) => {
            if let Some(video) = &call.video {
                video::list_screens(video.out.fake, video.out.frames.clone());
            }
        }
        Ok(Command::SetCamera { .. } | Command::StartScreenShare { .. }) if call.mix.held() => {}
        Ok(Command::SetCamera { enabled }) => {
            if let Some(video) = &mut call.video {
                video.want(Source::Camera, enabled, None, None);
            }
        }
        Ok(Command::StartScreenShare { source, quality, .. }) => {
            if let Some(video) = &mut call.video {
                video.want(Source::Screen, true, source, quality);
            }
        }
        Ok(Command::SetScreenSound { enabled }) => {
            if let Some(video) = &mut call.video
                && video.out.external
                && let Some(local) = &mut video.screen
            {
                local.sound = enabled && local.attached;
            }
            call.sync_sound();
        }
        Ok(Command::StopScreenShare) => {
            call.mix.stop_program();
            if let Some(video) = &mut call.video {
                video.want(Source::Screen, false, None, None);
            }
        }
        Ok(Command::RemoteVideos { .. } | Command::SendData { .. }) => {}
        Ok(_) => error("unsupported"),
    }
}

/// One joined session, until it stops; this side's screen shared apart goes with it.
async fn joined<S: CallSignaling + Send + 'static>(
    session: &mut S,
    factory: &mut PeerConnectionFactory,
    microphone: &mut livekit::webrtc::audio_track::RtcAudioTrack,
    sound: &mut audio::Audio,
    call: &mut Call,
    commands: &mut mpsc::UnboundedReceiver<Result<Command, ()>>,
    captures: &mut mpsc::UnboundedReceiver<Internal>,
) -> Stop {
    let mut share = None;
    let stop = session_loop(session, factory, microphone, sound, call, commands, captures, &mut share).await;
    if let Some(share) = share {
        share.close();
    }
    stop
}

#[allow(clippy::too_many_arguments)]
async fn session_loop<S: CallSignaling + Send + 'static>(
    session: &mut S,
    factory: &mut PeerConnectionFactory,
    microphone: &mut livekit::webrtc::audio_track::RtcAudioTrack,
    sound: &mut audio::Audio,
    call: &mut Call,
    commands: &mut mpsc::UnboundedReceiver<Result<Command, ()>>,
    captures: &mut mpsc::UnboundedReceiver<Internal>,
    share: &mut Option<Share<S>>,
) -> Stop {
    let (peer_tx, mut peer_rx) = mpsc::unbounded_channel();
    let mut activity = tokio::time::interval(Duration::from_millis(100));
    activity.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stats = tokio::time::interval(Duration::from_secs(5));
    let mut samples = tokio::time::interval_at(tokio::time::Instant::now() + SAMPLE_EVERY, SAMPLE_EVERY);
    samples.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut sampler = Sampler::default();
    let mut look = tokio::time::interval(Duration::from_secs(1));
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None | Some(Ok(Command::Disconnect)) => {
                    session.leave().await;
                    return Stop::Left;
                }
                Some(Ok(Command::SetCallHeld { held, request })) => {
                    if !call.video.as_ref().is_some_and(|video| video.out.external) {
                        error("unsupported");
                        continue;
                    }
                    if let Err(e) = call.set_held(held, microphone, factory) {
                        diagnose(&format!("call: hold audio: {e:?}"));
                        return Stop::Over("publish_failed".to_owned());
                    }
                    sync_video(session, factory, call, share).await;
                    emit(Event::CallHeld { request });
                }
                Some(Ok(Command::SetMicrophone { enabled })) => {
                    local(Ok(Command::SetMicrophone { enabled }), call, microphone, sound);
                    let _ = session.set_muted(!enabled).await;
                }
                Some(Ok(command @ (Command::SetCamera { .. } | Command::StartScreenShare { .. } | Command::StopScreenShare))) => {
                    let (kind, starting) = match &command {
                        Command::SetCamera { enabled } => (VideoKind::Camera, *enabled),
                        Command::StartScreenShare { .. } => (VideoKind::Screen, true),
                        _ => (VideoKind::Screen, false),
                    };
                    if starting && !session.can_send(kind) {
                        error(if kind == VideoKind::Camera { "camera_unavailable" } else { "screen_unavailable" });
                        continue;
                    }
                    local(Ok(command), call, microphone, sound);
                    sync_video(session, factory, call, share).await;
                }
                Some(Ok(Command::RemoteOffer { sdp, fresh, data_channel })) => {
                    if fresh {
                        call.data_label = data_channel;
                        if call.pc.is_some() {
                            debug("a new connection offered: answered on a new peer connection");
                            call.retire();
                            call.recovery.renewing(tokio::time::Instant::now());
                        }
                    }
                    if !call.ensure_pc(factory, false, &peer_tx, microphone, &*session) {
                        session.leave().await;
                        return Stop::Over("connect_failed".to_owned());
                    }
                    let Some(pc) = &call.pc else { continue };
                    let yielded = pc.signaling_state() == SignalingState::HaveLocalOffer;
                    match negotiate(pc, &sdp).await {
                        Ok(answer) => {
                            call.answering = Some((answer, tokio::time::Instant::now()));
                            // A new offer on a running call gathers nothing more.
                            if (call.connected && !fresh) || pc.ice_gathering_state() == IceGatheringState::Complete {
                                send_answer(call);
                            }
                            if yielded {
                                debug("offers crossed: this side's goes again");
                                call.offering = None;
                                call.deferred = !call.recovery.again(tokio::time::Instant::now());
                            }
                            sync_video(session, factory, call, share).await;
                            if offer_deferred(session, call).await.is_err() {
                                return Stop::Lost("other".to_owned());
                            }
                        }
                        Err(e) => {
                            diagnose(&format!("call: remote offer: {e}"));
                            if !call.connected {
                                session.leave().await;
                                return Stop::Over("connect_failed".to_owned());
                            }
                        }
                    }
                }
                Some(Ok(Command::RemoteAnswer { sdp })) => {
                    if let Err(e) = set_answer(call, &sdp).await {
                        diagnose(&format!("call: answer: {e}"));
                        // A late answer to a new offer leaves the running call as it was.
                        if !call.connected {
                            session.leave().await;
                            return Stop::Over("connect_failed".to_owned());
                        }
                    }
                    sync_video(session, factory, call, share).await;
                    if offer_deferred(session, call).await.is_err() {
                        return Stop::Lost("other".to_owned());
                    }
                }
                Some(Ok(Command::NewOffer)) => {
                    debug("the call goes on with someone else: a new peer connection offered");
                    call.data_label = None;
                    if !offer_anew(factory, call, &peer_tx, microphone, session).await {
                        session.leave().await;
                        return Stop::Over("connect_failed".to_owned());
                    }
                }
                Some(Ok(Command::OfferRejected { again })) => {
                    if let Some(pc) = &call.pc
                        && pc.signaling_state() == SignalingState::HaveLocalOffer
                        && let Ok(rollback) = SessionDescription::parse("", SdpType::Rollback)
                    {
                        let _ = pc.set_local_description(rollback).await;
                    }
                    call.offering = None;
                    call.deferred = false;
                    debug("offer refused: back to the last one agreed");
                    let now = tokio::time::Instant::now();
                    if !again {
                        call.recovery.refused(now);
                    } else if !call.recovery.again(now) && reoffer(session, call).await.is_err() {
                        return Stop::Lost("other".to_owned());
                    }
                }
                Some(Ok(Command::Signalling { up })) => {
                    debug(if up { "signalling back" } else { "signalling lost" });
                    call.recovery.signalling(up, tokio::time::Instant::now());
                }
                Some(Ok(Command::RemoteVideos { videos })) => {
                    if let Some(video) = &mut call.video {
                        video.remote = videos
                            .into_iter()
                            .map(|v| RemoteVideo {
                                track: v.stream,
                                member: v.member,
                                kind: if v.screen { VideoKind::Screen } else { VideoKind::Camera },
                            })
                            .collect();
                        video.listed = true;
                        video.show();
                    }
                    call.publish(session.local_id());
                }
                Some(Ok(Command::ScreenWanted { blocks, rate, bits, fresh })) => {
                    if let Some(video) = &mut call.video {
                        video.ceiling = Ceiling { blocks, rate, bits };
                        video.hold_down(fresh);
                    }
                    call.sync_sound();
                }
                Some(Ok(Command::SendData { data })) => {
                    call.outbox.push((data, true));
                    call.flush();
                }
                Some(Ok(Command::RemoteRoster { members })) => {
                    call.roster = members
                        .into_iter()
                        .map(|m| CallMember { id: m.id, name: m.name, muted: m.muted })
                        .collect();
                    call.publish(session.local_id());
                }
                Some(Ok(Command::RemoteEnded { reason })) => {
                    session.leave().await;
                    return Stop::Over(reason);
                }
                Some(command) => local(command, call, microphone, sound),
            },
            event = session.next_event() => match event {
                None => return Stop::Lost("other".to_owned()),
                Some(CallEvent::Ended(reason)) => return Stop::Lost(reason),
                Some(CallEvent::Over(reason)) => return Stop::Over(reason),
                Some(CallEvent::IceServers(servers)) => {
                    call.ice = servers
                        .into_iter()
                        .map(|s| IceServer { urls: s.urls, username: s.username, password: s.credential })
                        .collect();
                }
                Some(CallEvent::OfferWanted { relay_only }) => {
                    call.relay_only = relay_only;
                    if !call.ensure_pc(factory, relay_only, &peer_tx, microphone, &*session) {
                        session.leave().await;
                        return Stop::Lost("connect_failed".to_owned());
                    }
                    // An answer still waiting for its candidates goes first.
                    if session.offers_in_turn()
                        && (call.answering.is_some()
                            || call.pc.as_ref().is_some_and(|pc| pc.signaling_state() != SignalingState::Stable))
                    {
                        call.deferred = true;
                        continue;
                    }
                    call.add_receivers(session.receive_videos());
                    let Some(pc) = &call.pc else { continue };
                    match offer(pc, session.offers_to_receive_video()).await {
                        Ok(sdp) => {
                            call.offering = Some((sdp, tokio::time::Instant::now()));
                            // A renegotiation gathers nothing new: waiting would only
                            // leave room for the server's own offer to cross it.
                            if call.connected {
                                if send_offer(session, call).await.is_err() {
                                    return Stop::Lost("other".to_owned());
                                }
                            } else if pc.ice_gathering_state() == IceGatheringState::Complete {
                                let _ = peer_tx.send(Peer::Gathered);
                            }
                        }
                        Err(e) => {
                            diagnose(&format!("call: offer: {e}"));
                            session.leave().await;
                            return Stop::Lost("connect_failed".to_owned());
                        }
                    }
                }
                Some(CallEvent::Answer { sdp }) => {
                    // The answer to an offer rolled back when offers crossed comes too late.
                    if call.connected && call.pc.as_ref().is_some_and(|pc| pc.signaling_state() == SignalingState::Stable) {
                        debug("an answer to no offer, dropped");
                        continue;
                    }
                    if let Err(e) = set_answer(call, &sdp).await {
                        diagnose(&format!("call: answer: {e}"));
                        if std::env::var("RV_CALL_DEBUG").as_deref() == Ok("2") {
                            debug(&format!("offer {}\nanswer {}", media_lines(&call.sent), media_lines(&sdp)));
                        }
                        // An answer to an offer that crossed the server's: offering
                        // again settles it, the call goes on meanwhile.
                        if call.connected && call.reoffers < REOFFERS {
                            call.reoffers += 1;
                            if reoffer(session, call).await.is_err() {
                                return Stop::Lost("other".to_owned());
                            }
                            continue;
                        }
                        session.leave().await;
                        return Stop::Lost("connect_failed".to_owned());
                    }
                    call.reoffers = 0;
                    sync_video(session, factory, call, share).await;
                }
                Some(CallEvent::Levels(levels)) => {
                    call.levels = levels.into_iter().collect();
                }
                Some(CallEvent::Offer { sdp }) => {
                    if !call.ensure_pc(factory, false, &peer_tx, microphone, &*session) {
                        session.leave().await;
                        return Stop::Lost("connect_failed".to_owned());
                    }
                    let Some(pc) = &call.pc else { continue };
                    let yielded = pc.signaling_state() == SignalingState::HaveLocalOffer;
                    match negotiate(pc, &sdp).await {
                        Ok(answer) => {
                            if session.answer(&answer).await.is_err() {
                                return Stop::Lost("other".to_owned());
                            }
                            if yielded {
                                debug("offers crossed: this side's goes again");
                                call.offering = None;
                                if reoffer(session, call).await.is_err() {
                                    return Stop::Lost("other".to_owned());
                                }
                            }
                            sync_video(session, factory, call, share).await;
                        }
                        Err(e) => diagnose(&format!("call: negotiation: {e}")),
                    }
                }
                Some(CallEvent::RemoteCandidate(c)) => {
                    if let (Some(pc), Ok(candidate)) = (&call.pc, IceCandidate::parse(&c.mid, 0, &c.line)) {
                        let _ = pc.add_ice_candidate(candidate).await;
                    }
                }
                Some(CallEvent::Roster(members)) => {
                    call.roster = members;
                    call.publish(session.local_id());
                }
                Some(CallEvent::DataMessage(text)) => {
                    call.outbox.push((text.into_bytes(), false));
                    call.flush();
                }
                Some(CallEvent::Videos(videos)) => {
                    if let Some(video) = &mut call.video {
                        video.remote = videos;
                        video.listed = true;
                        video.show();
                    }
                    call.publish(session.local_id());
                }
                Some(CallEvent::MediaEnded) => {
                    diagnose("call: media session ended by the server, still in the call");
                    call.drop_media();
                    (*factory, *microphone) = media(sound);
                    call.apply(microphone);
                }
            },
            Some(peer) = peer_rx.recv() => match peer {
                Peer::Candidate(c) => {
                    let candidate = Candidate { mid: c.sdp_mid(), line: c.candidate() };
                    call.gathering.add(candidate.clone());
                    let _ = session.local_candidate(candidate).await;
                }
                Peer::Refused(url) => call.gathering.refuse(&url),
                Peer::Gathered => {
                    send_answer(call);
                    if send_offer(session, call).await.is_err() || offer_deferred(session, call).await.is_err() {
                        return Stop::Lost("other".to_owned());
                    }
                }
                Peer::State(state) => {
                    debug(&format!("peer connection {state:?}"));
                    emit(Event::MediaState { state: media_state(state) });
                    match state {
                        PeerConnectionState::Connected => {
                            call.recovery.recovered();
                            call.settle();
                            call.connected = true;
                            emit(Event::State { state: State::Connected });
                        }
                        PeerConnectionState::Disconnected | PeerConnectionState::Failed
                            if session.restarts_ice() && call.connected =>
                        {
                            emit(Event::State { state: State::Reconnecting });
                            let now = tokio::time::Instant::now();
                            if state == PeerConnectionState::Failed {
                                call.recovery.failed(now);
                            } else {
                                call.recovery.cut(now, call.through_server(&*session));
                            }
                        }
                        PeerConnectionState::Failed => {
                            session.leave().await;
                            return Stop::Lost("connection_failed".to_owned());
                        }
                        _ => {}
                    }
                }
                Peer::Track { stream, id, track } => {
                    debug(&format!("track {id} of {stream}"));
                    call.stream = Some(stream.clone());
                    let task = sound.listen_rtc(id.clone(), stream, true, track);
                    if let Some(old) = call.heard.insert(id, task) {
                        old.abort();
                    }
                }
                Peer::Video { stream, id, track } => {
                    debug(&format!("video track {id} of {stream}"));
                    if let Some(video) = &mut call.video {
                        if let Some((member, kind)) = session.video_of(&id, &stream) {
                            video.named.insert(id.clone(), RemoteVideo { track: id.clone(), member, kind });
                        }
                        video.watched.remove(&id);
                        video.tracks.insert(id, (stream, track));
                        video.show();
                    }
                    call.publish(session.local_id());
                }
            },
            Some(news) = captures.recv() => {
                if let Some(video) = &mut call.video {
                    video.news(news);
                }
                sync_video(session, factory, call, share).await;
            }
            news = share_news(share) => {
                let Some(current) = share.as_mut() else { continue };
                let screen = call.video.as_ref().and_then(|v| v.screen.as_ref()).map(|l| l.capture.source.clone());
                match current.step(news, factory, screen).await {
                    Step::Going => {}
                    Step::Connected => {
                        if let Some(video) = &mut call.video {
                            video.shared = true;
                        }
                        sync_video(session, factory, call, share).await;
                    }
                    Step::Failed => {
                        let started = current.connected;
                        if let Some(share) = share.take() {
                            share.close();
                        }
                        if let Some(video) = &mut call.video {
                            video.shared = false;
                            video.want(Source::Screen, false, None, None);
                        }
                        error(if started { "screen_ended" } else { "screen_unavailable" });
                        sync_video(session, factory, call, share).await;
                    }
                }
            }
            _ = stats.tick(), if debugging() => {
                if let Some(pc) = &call.pc {
                    print_stats(pc).await;
                }
            }
            _ = samples.tick(), if call.connected => {
                if let Some(pc) = &call.pc
                    && let Ok(stats) = pc.get_stats().await
                {
                    let sample = sampler.sample(&stats, |track| call.is_screen(track));
                    emit(Event::Media { sample });
                }
            }
            _ = look.tick(), if call.connected && call.through_server(&*session) && call.sees_screen() => {
                if let Some(pc) = &call.pc
                    && let Ok(stats) = pc.get_stats().await
                {
                    let (pictures, packets) = shared_screen(&stats, |track| call.is_screen(track));
                    emit(Event::SharedScreen { pictures, packets });
                }
            }
            _ = activity.tick() => {
                let kept = match call.recovery.next(tokio::time::Instant::now()) {
                    Next::Wait => true,
                    Next::Restart => restart(session, factory, call, &peer_tx, microphone).await,
                    Next::GiveUp => false,
                };
                if !kept {
                    session.leave().await;
                    return Stop::Lost("connection_failed".to_owned());
                }
                let early = session.leaves_early();
                if call.answering.as_ref().is_some_and(|(_, at)| call.waited(at.elapsed(), early)) {
                    send_answer(call);
                    if offer_deferred(session, call).await.is_err() {
                        return Stop::Lost("other".to_owned());
                    }
                }
                if call.offering.as_ref().is_some_and(|(_, at)| {
                    call.waited(at.elapsed(), early)
                        || (call.relay_only && !call.gathering.found.is_empty() && at.elapsed() > FIRST_CANDIDATE)
                }) && send_offer(session, call).await.is_err()
                {
                    return Stop::Lost("other".to_owned());
                }
                if let Some(current) = share.as_mut()
                    && current.offer_due()
                    && current.send_offer().await.is_err()
                {
                    debug("screen: the offer could not go");
                }
                call.tick(session.local_id());
            }
        }
    }
}

fn media_lines(sdp: &str) -> String {
    sdp.lines()
        .filter(|l| {
            l.starts_with("m=")
                || l.starts_with("a=mid")
                || matches!(*l, "a=sendrecv" | "a=sendonly" | "a=recvonly" | "a=inactive")
                || l.starts_with("a=msid")
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// How many times in a row a refused answer is answered by offering again.
const REOFFERS: u8 = 3;

/// This side's offer anew, the one waiting rolled back first.
async fn reoffer<S: CallSignaling>(session: &mut S, call: &mut Call) -> Result<(), rv_call::Error> {
    call.add_receivers(session.receive_videos());
    let Some(pc) = &call.pc else { return Ok(()) };
    if pc.signaling_state() == SignalingState::HaveLocalOffer
        && let Ok(rollback) = SessionDescription::parse("", SdpType::Rollback)
    {
        let _ = pc.set_local_description(rollback).await;
    }
    match offer(pc, session.offers_to_receive_video()).await {
        Ok(sdp) => {
            call.offering = Some((sdp, tokio::time::Instant::now()));
            send_offer(session, call).await
        }
        Err(e) => {
            diagnose(&format!("call: offer: {e}"));
            Ok(())
        }
    }
}

/// The remote answer set on the peer connection.
async fn set_answer(call: &Call, sdp: &str) -> Result<(), String> {
    let Some(pc) = &call.pc else { return Ok(()) };
    let answer = SessionDescription::parse(sdp, SdpType::Answer).map_err(|e| format!("{e:?}"))?;
    pc.set_remote_description(answer).await.map_err(|e| format!("{e:?}"))
}

/// The signalling of a call the app speaks itself: this side offers, and the
/// app answers through the window's commands, or the app's offer comes first
/// (`answering`). With `video` the other side takes this side's camera and
/// screen, and each start or stop is offered anew, unless `video_up_front`
/// put their sections in the first offer. It cannot be joined again from here.
pub struct External {
    identity: String,
    answering: bool,
    video: bool,
    data_channel: Option<String>,
    receive_videos: usize,
    video_up_front: bool,
    ice: Vec<rv_call::IceServer>,
    started: u8,
    offer_wanted: bool,
}

impl External {
    pub fn new(
        identity: String,
        answering: bool,
        video: bool,
        data_channel: Option<String>,
        receive_videos: usize,
        video_up_front: bool,
        ice: Vec<rv_call::IceServer>,
    ) -> Self {
        External {
            identity,
            answering,
            video,
            data_channel,
            receive_videos,
            video_up_front: video && video_up_front,
            ice,
            started: 0,
            offer_wanted: false,
        }
    }
}

impl CallSignaling for External {
    /// The engine's loop drops and calls this again on everything else it does,
    /// so it may be called any number of times: each step once.
    async fn next_event(&mut self) -> Option<CallEvent> {
        match self.started {
            0 => {
                self.started = 1;
                Some(CallEvent::IceServers(self.ice.clone()))
            }
            1 if !self.answering => {
                self.started = 2;
                Some(CallEvent::OfferWanted { relay_only: false })
            }
            _ if self.offer_wanted => {
                self.offer_wanted = false;
                Some(CallEvent::OfferWanted { relay_only: false })
            }
            _ => std::future::pending().await,
        }
    }

    async fn answer(&mut self, _sdp: &str) -> Result<(), rv_call::Error> {
        Ok(())
    }

    async fn offer(&mut self, sdp: &str) -> Result<(), rv_call::Error> {
        emit(Event::LocalOffer { sdp: sdp.to_owned(), restart: false, fresh: false });
        Ok(())
    }

    async fn local_candidate(&mut self, _candidate: Candidate) -> Result<(), rv_call::Error> {
        Ok(())
    }

    async fn set_muted(&mut self, _muted: bool) -> Result<(), rv_call::Error> {
        Ok(())
    }

    async fn leave(&mut self) {}

    fn local_id(&self) -> &str {
        &self.identity
    }

    fn rejoinable(&self) -> bool {
        false
    }

    fn restarts_ice(&self) -> bool {
        true
    }

    fn leaves_early(&self) -> bool {
        true
    }

    fn data_channel(&self) -> Option<&str> {
        self.data_channel.as_deref()
    }

    fn forwards_data(&self) -> bool {
        true
    }

    fn receive_videos(&self) -> usize {
        self.receive_videos
    }

    fn video_up_front(&self) -> bool {
        self.video_up_front
    }

    fn ice_servers(&self) -> Vec<rv_call::IceServer> {
        self.ice.clone()
    }

    fn can_send(&self, _kind: VideoKind) -> bool {
        self.video
    }

    fn video_stream(&self, kind: VideoKind) -> String {
        match kind {
            VideoKind::Camera => format!("{}-camera", self.identity),
            VideoKind::Screen => format!("{}-screen", self.identity),
        }
    }

    fn reuses_section(&self, kind: VideoKind) -> bool {
        kind == VideoKind::Camera
    }

    fn offers_in_turn(&self) -> bool {
        true
    }

    fn offers_to_receive_video(&self) -> bool {
        self.video
    }

    async fn set_video(&mut self, _video: LocalVideo) -> Result<(), rv_call::Error> {
        self.offer_wanted = self.video && !self.video_up_front;
        Ok(())
    }
}

/// The offer the provider wanted while the last one waited, once the
/// connection is stable again.
async fn offer_deferred<S: CallSignaling>(session: &mut S, call: &mut Call) -> Result<(), rv_call::Error> {
    if !call.deferred
        || call.answering.is_some()
        || call.pc.as_ref().is_none_or(|pc| pc.signaling_state() != SignalingState::Stable)
    {
        return Ok(());
    }
    call.deferred = false;
    reoffer(session, call).await
}

/// The answer waiting for gathering, with the candidates found so far.
fn send_answer(call: &mut Call) {
    let Some((sdp, _)) = call.answering.take() else { return };
    emit(Event::LocalAnswer { sdp: rv_call::sdp_with_candidates(&sdp, &call.gathering.home_first()) });
}

/// The offer waiting for gathering, with the candidates found so far.
async fn send_offer<S: CallSignaling>(session: &mut S, call: &mut Call) -> Result<(), rv_call::Error> {
    let Some((sdp, _)) = call.offering.take() else { return Ok(()) };
    call.sent = sdp.clone();
    let sdp = rv_call::sdp_with_candidates(&sdp, &call.gathering.home_first());
    match std::mem::take(&mut call.renewal) {
        Renewal::Change => session.offer(&sdp).await,
        renewal => {
            emit(Event::LocalOffer { sdp, restart: renewal == Renewal::Restart, fresh: renewal == Renewal::Fresh });
            Ok(())
        }
    }
}

async fn restart<S: CallSignaling>(
    session: &mut S,
    factory: &PeerConnectionFactory,
    call: &mut Call,
    events: &mpsc::UnboundedSender<Peer>,
    microphone: &livekit::webrtc::audio_track::RtcAudioTrack,
) -> bool {
    call.recovery.renewing(tokio::time::Instant::now());
    let fresh = call.through_server(&*session);
    debug(if fresh {
        "connection cut: restarted on a new peer connection"
    } else {
        "connection cut: its ICE restarted"
    });
    if fresh {
        return offer_anew(factory, call, events, microphone, session).await;
    }
    let Some(pc) = &call.pc else { return false };
    if pc.signaling_state() == SignalingState::HaveLocalOffer
        && let Ok(rollback) = SessionDescription::parse("", SdpType::Rollback)
    {
        let _ = pc.set_local_description(rollback).await;
    }
    call.gathering = Gathering::default();
    renewed(call, offer_with(pc, session.offers_to_receive_video(), true).await, Renewal::Restart)
}

/// An offer of a new peer connection, the running one kept until it connects.
async fn offer_anew<S: CallSignaling>(
    factory: &PeerConnectionFactory,
    call: &mut Call,
    events: &mpsc::UnboundedSender<Peer>,
    microphone: &livekit::webrtc::audio_track::RtcAudioTrack,
    session: &S,
) -> bool {
    call.retire();
    if !call.ensure_pc(factory, call.relay_only, events, microphone, session) {
        return false;
    }
    if call.through_server(session) {
        call.add_receivers(session.receive_videos());
    }
    let Some(pc) = &call.pc else { return false };
    renewed(call, offer(pc, session.offers_to_receive_video()).await, Renewal::Fresh)
}

fn renewed(call: &mut Call, offer: Result<String, String>, renewal: Renewal) -> bool {
    match offer {
        Ok(sdp) => {
            call.offering = Some((sdp, tokio::time::Instant::now()));
            call.renewal = renewal;
            call.deferred = false;
            true
        }
        Err(e) => {
            diagnose(&format!("call: restart offer: {e}"));
            false
        }
    }
}

/// `RV_CALL_DEBUG=1` prints the peer connection's states, to stderr.
fn debug(what: &str) {
    if debugging() {
        eprintln!("rv-voice: {what}");
    }
}

fn debugging() -> bool {
    matches!(std::env::var("RV_CALL_DEBUG").as_deref(), Ok("1" | "2"))
}

fn media_state(state: PeerConnectionState) -> MediaState {
    match state {
        PeerConnectionState::New => MediaState::New,
        PeerConnectionState::Connecting => MediaState::Connecting,
        PeerConnectionState::Connected => MediaState::Connected,
        PeerConnectionState::Disconnected => MediaState::Disconnected,
        PeerConnectionState::Failed => MediaState::Failed,
        PeerConnectionState::Closed => MediaState::Closed,
    }
}

/// How often the app is told how the media does.
const SAMPLE_EVERY: Duration = Duration::from_secs(10);
/// The mean energy under which a sound counts as silence: -60 dB of full scale.
const SILENCE: f64 = 1e-6;

/// A sound's energy and duration so far.
#[derive(Debug, Clone, Copy, Default)]
struct Heard {
    energy: f64,
    seconds: f64,
}

impl Heard {
    fn silent_since(self, before: Heard) -> bool {
        let seconds = self.seconds - before.seconds;
        seconds <= 0.0 || (self.energy - before.energy) / seconds < SILENCE
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Totals {
    sent: u64,
    received: u64,
    lost: i64,
    microphone: Heard,
    sound: Heard,
}

/// Tells what the media did since the last look, from libwebrtc's running totals.
#[derive(Debug, Default)]
struct Sampler(Totals);

impl Sampler {
    fn sample(&mut self, stats: &[RtcStats], is_screen: impl Fn(&str) -> bool) -> MediaSample {
        let mut now = Totals::default();
        let mut sample = MediaSample::default();
        let mut selected = None;
        for stat in stats {
            match stat {
                RtcStats::OutboundRtp(s) if s.stream.kind == "audio" => now.sent += s.sent.packets_sent,
                RtcStats::OutboundRtp(s) => {
                    let screen = stats.iter().any(|stat| {
                        matches!(stat, RtcStats::MediaSource(m)
                            if m.rtc.id == s.outbound.media_source_id && m.source.track_identifier == SCREEN_TRACK)
                    });
                    if screen {
                        sample.screen_sent =
                            picture(s.outbound.frame_width, s.outbound.frame_height, s.outbound.frames_per_second);
                    }
                }
                RtcStats::InboundRtp(s) if s.stream.kind == "audio" => {
                    now.received += s.received.packets_received;
                    now.lost += s.received.packets_lost;
                    now.sound.energy += s.inbound.total_audio_energy;
                    now.sound.seconds += s.inbound.total_samples_duration;
                }
                RtcStats::InboundRtp(s) if is_screen(&s.inbound.track_identifier) => {
                    let shown = picture(s.inbound.frame_width, s.inbound.frame_height, s.inbound.frames_per_second);
                    sample.screen_received = shown.or(sample.screen_received);
                }
                RtcStats::RemoteInboundRtp(s) if s.stream.kind == "audio" && s.remote_inbound.round_trip_time > 0.0 => {
                    sample.round_trip_ms = Some((s.remote_inbound.round_trip_time * 1000.0).round() as u32);
                }
                RtcStats::MediaSource(s) if s.source.kind == "audio" => {
                    now.microphone.energy += s.audio.total_audio_energy;
                    now.microphone.seconds += s.audio.total_samples_duration;
                }
                RtcStats::Transport(s) if !s.transport.selected_candidate_pair_id.is_empty() => {
                    selected = Some(s.transport.selected_candidate_pair_id.as_str());
                }
                _ => {}
            }
        }
        sample.path = selected.and_then(|pair| path(stats, pair));
        // A new connection counts from zero again.
        let before = if now.sent < self.0.sent || now.received < self.0.received { Totals::default() } else { self.0 };
        sample.sent = now.sent - before.sent;
        sample.received = now.received - before.received;
        sample.lost = now.lost - before.lost;
        sample.microphone_silent = now.microphone.silent_since(before.microphone);
        sample.sound_silent = now.sound.silent_since(before.sound);
        self.0 = now;
        sample
    }
}

/// The pictures decoded and the packets received of the others' shared screen.
fn shared_screen(stats: &[RtcStats], is_screen: impl Fn(&str) -> bool) -> (u64, u64) {
    stats.iter().fold((0, 0), |(pictures, packets), stat| match stat {
        RtcStats::InboundRtp(s) if is_screen(&s.inbound.track_identifier) => {
            (pictures + u64::from(s.inbound.frames_decoded), packets + s.received.packets_received)
        }
        _ => (pictures, packets),
    })
}

fn picture(width: u32, height: u32, rate: f64) -> Option<Picture> {
    (width > 0 && height > 0).then(|| Picture { width, height, rate: rate.round() as u32 })
}

fn path(stats: &[RtcStats], pair: &str) -> Option<MediaPath> {
    let pair = stats.iter().find_map(|stat| match stat {
        RtcStats::CandidatePair(s) if s.rtc.id == pair => Some(&s.candidate_pair),
        _ => None,
    })?;
    let candidate = |id: &str| {
        stats.iter().find_map(|stat| match stat {
            RtcStats::LocalCandidate(s) if s.rtc.id == id => Some(&s.local_candidate),
            RtcStats::RemoteCandidate(s) if s.rtc.id == id => Some(&s.remote_candidate),
            _ => None,
        })
    };
    let (local, remote) = (candidate(&pair.local_candidate_id)?, candidate(&pair.remote_candidate_id)?);
    let kind = |candidate: IceCandidateType| match candidate {
        IceCandidateType::Host => CandidateKind::Host,
        IceCandidateType::Srflx => CandidateKind::Srflx,
        IceCandidateType::Prflx => CandidateKind::Prflx,
        IceCandidateType::Relay => CandidateKind::Relay,
    };
    let transport = match local.relay_protocol {
        Some(IceServerTransportProtocol::Udp) => Transport::Udp,
        Some(IceServerTransportProtocol::Tcp) => Transport::Tcp,
        Some(IceServerTransportProtocol::Tls) => Transport::Tls,
        None if local.protocol.eq_ignore_ascii_case("tcp") => Transport::Tcp,
        None => Transport::Udp,
    };
    Some(MediaPath { local: kind(local.candidate_type?), remote: kind(remote.candidate_type?), transport })
}

/// `RV_CALL_DEBUG=1`: what the media is doing, to tell a lossy path from a local stall.
async fn print_stats(pc: &PeerConnection) {
    let Ok(stats) = pc.get_stats().await else { return };
    for stat in stats {
        match stat {
            RtcStats::OutboundRtp(s) if s.stream.kind == "video" => debug(&format!(
                "stats video {} sent {} packets, {} frames encoded, {} key, {}x{}, target {} bit/s, limited by {:?}, asked again {}",
                s.outbound.mid,
                s.sent.packets_sent,
                s.outbound.frames_encoded,
                s.outbound.key_frames_encoded,
                s.outbound.frame_width,
                s.outbound.frame_height,
                s.outbound.target_bitrate,
                s.outbound.quality_limitation_reason,
                s.outbound.pli_count,
            )),
            RtcStats::OutboundRtp(s) => debug(&format!("stats sent {} packets", s.sent.packets_sent)),
            RtcStats::RemoteInboundRtp(s) => debug(&format!(
                "stats sent, seen by the far side: lost {}, jitter {:.3}, rtt {:.3}",
                s.received.packets_lost, s.received.jitter, s.remote_inbound.round_trip_time,
            )),
            RtcStats::InboundRtp(s) if s.stream.kind == "video" => debug(&format!(
                "stats video {} received {} packets, lost {}, {} frames, {} decoded, {} key, {} dropped, asked again {}",
                s.inbound.mid,
                s.received.packets_received,
                s.received.packets_lost,
                s.inbound.frames_received,
                s.inbound.frames_decoded,
                s.inbound.key_frames_decoded,
                s.inbound.frames_dropped,
                s.inbound.pli_count,
            )),
            RtcStats::InboundRtp(s) => debug(&format!(
                "stats received {} packets, lost {}, jitter {:.3}",
                s.received.packets_received, s.received.packets_lost, s.received.jitter,
            )),
            RtcStats::LocalCandidate(s) => debug(&format!("stats local candidate {:?}", s.local_candidate)),
            _ => {}
        }
    }
}

fn open(
    factory: &PeerConnectionFactory,
    ice_servers: Vec<IceServer>,
    relay_only: bool,
    events: mpsc::UnboundedSender<Peer>,
) -> Result<PeerConnection, String> {
    let mut config = RtcConfiguration::default();
    config.ice_servers = ice_servers;
    if relay_only {
        config.ice_transport_type = IceTransportsType::Relay;
    }
    let pc = factory.create_peer_connection(config).map_err(|e| format!("{e:?}"))?;
    let tx = events.clone();
    pc.on_ice_gathering_state_change(Some(Box::new(move |state| {
        if state == IceGatheringState::Complete {
            let _ = tx.send(Peer::Gathered);
        }
    })));
    let tx = events.clone();
    pc.on_ice_candidate(Some(Box::new(move |c| {
        let _ = tx.send(Peer::Candidate(c));
    })));
    let tx = events.clone();
    pc.on_ice_candidate_error(Some(Box::new(move |error| {
        let _ = tx.send(Peer::Refused(error.url));
    })));
    let tx = events.clone();
    pc.on_connection_state_change(Some(Box::new(move |state| {
        let _ = tx.send(Peer::State(state));
    })));
    pc.on_track(Some(Box::new(move |event| {
        let stream = event.streams.first().map(|s| s.id()).unwrap_or_default();
        match event.track {
            MediaStreamTrack::Audio(track) => {
                let id = track.id();
                let _ = events.send(Peer::Track { stream, id, track });
            }
            MediaStreamTrack::Video(track) => {
                let id = track.id();
                let _ = events.send(Peer::Video { stream, id, track });
            }
        }
    })));
    Ok(pc)
}

/// The local offer made and set: its SDP, which goes out once gathering completed.
async fn offer(pc: &PeerConnection, video: bool) -> Result<String, String> {
    offer_with(pc, video, false).await
}

async fn offer_with(pc: &PeerConnection, video: bool, ice_restart: bool) -> Result<String, String> {
    let options = OfferOptions { ice_restart, offer_to_receive_audio: true, offer_to_receive_video: video };
    let offer = pc.create_offer(options).await.map_err(|e| format!("create: {e:?}"))?;
    let sdp = offer.to_string();
    pc.set_local_description(offer).await.map_err(|e| format!("local: {e:?}"))?;
    Ok(sdp)
}

/// A peer connection factory and the microphone track made from it, for one
/// media session: a second peer connection on a factory whose first one closed
/// receives the remote tracks but never plays them (seen on meet.barrut.me).
fn media(sound: &audio::Audio) -> (PeerConnectionFactory, livekit::webrtc::audio_track::RtcAudioTrack) {
    let factory = PeerConnectionFactory::default();
    let microphone = factory.create_audio_track("microphone", sound.source.clone());
    (factory, microphone)
}

/// The remote offer set, and the local answer made and set: its SDP. An
/// offer of this side's own still waiting for its answer is rolled back first:
/// this side yields when both offer at once, and offers again once answered.
async fn negotiate(pc: &PeerConnection, offer: &str) -> Result<String, String> {
    if pc.signaling_state() == SignalingState::HaveLocalOffer {
        let rollback = SessionDescription::parse("", SdpType::Rollback).map_err(|e| format!("rollback: {e:?}"))?;
        pc.set_local_description(rollback).await.map_err(|e| format!("rollback: {e:?}"))?;
    }
    let offer = SessionDescription::parse(offer, SdpType::Offer).map_err(|e| format!("offer: {e:?}"))?;
    pc.set_remote_description(offer).await.map_err(|e| format!("remote: {e:?}"))?;
    let answer = pc.create_answer(AnswerOptions::default()).await.map_err(|e| format!("answer: {e:?}"))?;
    let sdp = answer.to_string();
    pc.set_local_description(answer).await.map_err(|e| format!("local: {e:?}"))?;
    Ok(sdp)
}

struct Call {
    mix: std::sync::Arc<audio::Mix>,
    pc: Option<PeerConnection>,
    audio_sender: Option<RtpSender>,
    ice: Vec<IceServer>,
    roster: Vec<CallMember>,
    heard: HashMap<String, tokio::task::JoinHandle<()>>,
    /// Each member's loudness when the provider says it (Chime mixes the audio).
    levels: HashMap<String, f32>,
    /// Answers refused in a row, each answered by offering again.
    reoffers: u8,
    /// The last offer sent, for the debug log.
    sent: String,
    /// The data channel the provider wants open, kept for the call's life,
    /// and the messages waiting for it to open.
    channel: Option<livekit::webrtc::data_channel::DataChannel>,
    /// Each message and whether it is binary.
    outbox: Vec<(Vec<u8>, bool)>,
    /// An offer set, waiting for gathering to complete before it goes out, and since when.
    offering: Option<(String, tokio::time::Instant)>,
    /// An offer the provider wanted while the last one waited for its answer.
    deferred: bool,
    /// The same for an answer to an offer from the app.
    answering: Option<(String, tokio::time::Instant)>,
    /// The local candidates so far, which an offer that waited carries.
    gathering: Gathering,
    relay_only: bool,
    /// The stream of the last remote track.
    stream: Option<String>,
    microphone: bool,
    deafened: bool,
    connected: bool,
    input_level: f32,
    last: Option<Vec<Participant>>,
    /// The call's video, where the app shows any (not a call carried as PCM).
    video: Option<Videos>,
    /// The receive-only video sections added for [`CallSignaling::receive_videos`].
    receivers: usize,
    /// A call carried as PCM: what its video shows.
    pcm_video: Option<Arc<pcm_video::Flags>>,
    old: Option<(PeerConnection, HashMap<String, tokio::task::JoinHandle<()>>)>,
    recovery: Recovery,
    renewal: Renewal,
    data_label: Option<String>,
}

fn silent_track(factory: &PeerConnectionFactory) -> livekit::webrtc::audio_track::RtcAudioTrack {
    let options = AudioSourceOptions { echo_cancellation: false, noise_suppression: false, auto_gain_control: false };
    // A buffered source would generate silence packets even without any input.
    factory.create_audio_track("microphone", NativeAudioSource::new(options, 48_000, 1, 0))
}

fn set_active(sender: &RtpSender, active: bool) {
    let mut parameters = sender.parameters();
    if parameters.encodings.iter().all(|encoding| encoding.active == active) {
        return;
    }
    for encoding in &mut parameters.encodings {
        encoding.active = active;
    }
    if let Err(e) = sender.set_parameters(parameters) {
        diagnose(&format!("call: sender active={active}: {e}"));
    }
}

impl Call {
    fn new(mix: std::sync::Arc<audio::Mix>) -> Self {
        Call {
            mix,
            pc: None,
            audio_sender: None,
            ice: Vec::new(),
            roster: Vec::new(),
            heard: HashMap::new(),
            levels: HashMap::new(),
            reoffers: 0,
            sent: String::new(),
            channel: None,
            outbox: Vec::new(),
            offering: None,
            deferred: false,
            answering: None,
            gathering: Gathering::default(),
            relay_only: false,
            stream: None,
            microphone: true,
            deafened: false,
            connected: false,
            input_level: 0.0,
            last: None,
            video: None,
            receivers: 0,
            pcm_video: None,
            old: None,
            recovery: Recovery::default(),
            renewal: Renewal::Change,
            data_label: None,
        }
    }

    /// Whether a description that waited this long goes now.
    fn waited(&self, waited: Duration, early: bool) -> bool {
        waited > GATHERING
            || (early
                && (self.gathering.settled(&self.ice) || (waited > LEAVES_BY && !self.gathering.found.is_empty())))
    }

    /// Forgets one session's media: its peer connection, the tracks heard, the roster.
    fn reset(&mut self) {
        self.drop_media();
        self.roster.clear();
        self.last = None;
    }

    /// Forgets the peer connection and the tracks heard; the next offer opens a new one.
    fn drop_media(&mut self) {
        self.mix.stop_program();
        for (_, task) in self.heard.drain() {
            task.abort();
        }
        self.audio_sender = None;
        if let Some(pc) = self.pc.take() {
            pc.close();
        }
        self.settle();
        self.recovery.recovered();
        self.renewal = Renewal::Change;
        if let Some(video) = &mut self.video {
            video.drop_media();
        }
        self.levels.clear();
        self.stream = None;
        self.channel = None;
        self.outbox.clear();
        self.offering = None;
        self.deferred = false;
        self.answering = None;
        self.gathering = Gathering::default();
        self.receivers = 0;
    }

    fn retire(&mut self) {
        self.mix.stop_program();
        self.audio_sender = None;
        let Some(pc) = self.pc.take() else { return };
        pc.on_connection_state_change(None);
        pc.on_ice_candidate(None);
        pc.on_ice_gathering_state_change(None);
        pc.on_ice_candidate_error(None);
        pc.on_track(None);
        self.settle();
        self.old = Some((pc, std::mem::take(&mut self.heard)));
        if let Some(video) = &mut self.video {
            video.drop_media();
        }
        self.stream = None;
        self.channel = None;
        self.offering = None;
        self.deferred = false;
        self.answering = None;
        self.gathering = Gathering::default();
        self.receivers = 0;
    }

    fn settle(&mut self) {
        if let Some((pc, heard)) = self.old.take() {
            for (_, task) in heard {
                task.abort();
            }
            pc.close();
        }
    }

    fn through_server<S: CallSignaling>(&self, session: &S) -> bool {
        self.data_label.is_some() || session.data_channel().is_some()
    }

    fn is_screen(&self, track: &str) -> bool {
        self.video.as_ref().is_some_and(|v| v.watched.get(track).is_some_and(|w| w.source() == Source::Screen))
    }

    fn sees_screen(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.watched.values().any(|w| w.source() == Source::Screen))
    }

    /// Receive-only video sections on the peer connection until there are `wanted`.
    fn add_receivers(&mut self, wanted: usize) {
        let Some(pc) = &self.pc else { return };
        while self.receivers < wanted {
            let init = livekit::webrtc::rtp_transceiver::RtpTransceiverInit {
                direction: livekit::webrtc::rtp_transceiver::RtpTransceiverDirection::RecvOnly,
                stream_ids: Vec::new(),
                send_encodings: Vec::new(),
            };
            if let Err(e) = pc.add_transceiver_for_media(livekit::webrtc::MediaType::Video, init) {
                diagnose(&format!("call: video receiver: {e:?}"));
                return;
            }
            self.receivers += 1;
        }
    }

    /// The peer connection, opened with the microphone on first need; false
    /// when it cannot be.
    fn ensure_pc<S: CallSignaling>(
        &mut self,
        factory: &PeerConnectionFactory,
        relay_only: bool,
        events: &mpsc::UnboundedSender<Peer>,
        microphone: &livekit::webrtc::audio_track::RtcAudioTrack,
        session: &S,
    ) -> bool {
        if self.pc.is_some() {
            return true;
        }
        if self.ice.is_empty() {
            self.ice = session
                .ice_servers()
                .into_iter()
                .map(|s| IceServer { urls: s.urls, username: s.username, password: s.credential })
                .collect();
        }
        match open(factory, self.ice.clone(), relay_only, events.clone()) {
            Ok(pc) => {
                let audio = if self.mix.held() { silent_track(factory) } else { microphone.clone() };
                match pc.add_track(MediaStreamTrack::Audio(audio), &[session.local_id()]) {
                    Ok(sender) => self.audio_sender = Some(sender),
                    Err(_) => error("publish_failed"),
                }
                if let Some(video) = &mut self.video {
                    if session.video_up_front() {
                        video.prepare(&pc, &|kind| session.video_stream(kind));
                    }
                    video.attach(&pc, factory, session);
                }
                if let Some(label) = self.data_label.clone().or_else(|| session.data_channel().map(str::to_owned)) {
                    let label = label.as_str();
                    let init = livekit::webrtc::data_channel::DataChannelInit {
                        protocol: session.data_protocol().to_owned(),
                        ..Default::default()
                    };
                    match pc.create_data_channel(label, init) {
                        Ok(dc) => {
                            if session.forwards_data() {
                                dc.on_message(Some(Box::new(|message| {
                                    emit(Event::Data { data: message.data.to_vec() });
                                })));
                            }
                            self.channel = Some(dc);
                        }
                        Err(e) => diagnose(&format!("call: data channel: {e:?}")),
                    }
                }
                self.pc = Some(pc);
                self.apply(microphone);
                true
            }
            Err(e) => {
                diagnose(&format!("call: peer connection: {e}"));
                false
            }
        }
    }

    fn set_held(
        &mut self,
        held: bool,
        track: &livekit::webrtc::audio_track::RtcAudioTrack,
        factory: &PeerConnectionFactory,
    ) -> Result<(), livekit::webrtc::RtcError> {
        if self.mix.held() == held {
            return Ok(());
        }
        self.mix.set_held(held);
        if held {
            self.apply(track);
            self.settle();
        }
        if let Some(sender) = &self.audio_sender {
            let audio = if held { silent_track(factory) } else { track.clone() };
            sender.set_track(Some(MediaStreamTrack::Audio(audio)))?;
        }
        if !held {
            self.apply(track);
        }
        if let Some(video) = &mut self.video {
            video.set_held(held);
        }
        Ok(())
    }

    fn apply(&self, track: &livekit::webrtc::audio_track::RtcAudioTrack) {
        let listening = !self.deafened && !self.mix.held();
        self.mix.set_deafened(!listening);
        let sending = self.microphone && listening;
        self.mix.set_sending(sending);
        track.set_enabled(sending);
        self.sync_sound();
    }

    fn sync_sound(&self) {
        if self.microphone
            && !self.deafened
            && !self.mix.held()
            && let Some(video) = &self.video
            && video.out.external
            && !video.ceiling.paused()
            && video.sending().screen
            && let Some(local) = &video.screen
            && local.sound
            && local.attached
        {
            self.mix.start_program(video.out.fake, local.chosen.as_deref());
        } else {
            self.mix.stop_program();
        }
    }

    /// The provider's messages, once its data channel is open.
    fn flush(&mut self) {
        let Some(channel) = &self.channel else { return };
        if channel.state() != livekit::webrtc::data_channel::DataChannelState::Open {
            return;
        }
        for (data, binary) in self.outbox.drain(..) {
            if let Err(e) = channel.send(&data, binary) {
                diagnose(&format!("call: data channel: {e:?}"));
            }
        }
    }

    fn tick(&mut self, me: &str) {
        self.flush();
        let level_now = (self.mix.input_level() * 50.0).round() / 50.0;
        if level_now != self.input_level {
            self.input_level = level_now;
            emit(Event::InputLevel { level: level_now });
        }
        if let Some(video) = &mut self.video {
            video.hold_down(false);
        }
        self.publish(me);
    }

    fn pcm_flag(&self, flag: impl Fn(&pcm_video::Flags) -> &std::sync::atomic::AtomicBool) -> bool {
        self.pcm_video.as_ref().is_some_and(|f| flag(f).load(std::sync::atomic::Ordering::SeqCst))
    }

    fn publish(&mut self, me: &str) {
        let (speaking, loud) = self.mix.activity("", true);
        let muted = !self.microphone || self.deafened || self.mix.held();
        let mut participants = vec![Participant {
            identity: me.to_owned(),
            local: true,
            muted,
            deafened: self.deafened,
            speaking: speaking && !muted,
            level: if muted { 0.0 } else { level(loud) },
            camera: self.video.as_ref().is_some_and(|v| v.told.camera) || self.pcm_flag(|f| &f.camera),
            screen: self.video.as_ref().is_some_and(|v| v.told.screen) || self.pcm_flag(|f| &f.screen),
            name: None,
        }];
        for m in &self.roster {
            let (speaking, loud) = match self.levels.get(&m.id) {
                Some(level) => (*level > SPEAKING && !m.muted, *level),
                // One mixed stream and one person: its loudness is theirs.
                None => match (&self.stream, self.roster.len()) {
                    (Some(stream), 1) if self.mix.activity(&m.id, false) == (false, 0.0) => {
                        self.mix.activity(stream, false)
                    }
                    _ => self.mix.activity(&m.id, false),
                },
            };
            participants.push(Participant {
                identity: m.id.clone(),
                local: false,
                muted: m.muted,
                deafened: false,
                speaking,
                level: level(loud),
                camera: self.video.as_ref().is_some_and(|v| v.shows(&m.id, Source::Camera))
                    || self.pcm_video.as_ref().is_some_and(|f| f.shows(&m.id)),
                screen: self.video.as_ref().is_some_and(|v| v.shows(&m.id, Source::Screen)),
                name: Some(m.name.clone()).filter(|n| !n.is_empty()),
            });
        }
        if self.last.as_ref() != Some(&participants) {
            self.last = Some(participants.clone());
            emit(Event::Participants { participants });
        }
    }
}

/// A local video track on the peer connection: on the first unused section
/// when `reuse` (the provider's offer carries this side's), else on one of its own.
fn add_video(
    pc: &PeerConnection,
    track: RtcVideoTrack,
    stream: String,
    reuse: bool,
) -> Result<RtpSender, livekit::webrtc::RtcError> {
    if reuse {
        return pc.add_track(MediaStreamTrack::Video(track), &[stream]);
    }
    let init = livekit::webrtc::rtp_transceiver::RtpTransceiverInit {
        direction: livekit::webrtc::rtp_transceiver::RtpTransceiverDirection::SendOnly,
        stream_ids: vec![stream],
        send_encodings: Vec::new(),
    };
    pc.add_transceiver(MediaStreamTrack::Video(track), init).map(|t| t.sender())
}

/// This side's camera and screen on the peer connection, or the screen on a
/// session of its own, then the provider told what is sent; the participants
/// show the change.
async fn sync_video<S: CallSignaling + Send + 'static>(
    session: &mut S,
    factory: &PeerConnectionFactory,
    call: &mut Call,
    share: &mut Option<Share<S>>,
) {
    let Call { video: Some(video), pc, .. } = call else { return };
    let Some(pc) = pc.as_ref() else { return };
    if video.apart {
        let ready = video.screen.as_ref().is_some_and(|local| local.ready);
        if ready && share.is_none() {
            *share = session.screen_session().map(Share::new);
        } else if video.screen.is_none()
            && let Some(stopped) = share.take()
        {
            stopped.close();
            video.shared = false;
        }
    }
    video.attach(pc, factory, session);
    let now = video.sending();
    if !now.screen || video.screen.is_none() {
        call.mix.stop_program();
    }
    if now != video.told {
        video.told = now;
        if let Err(e) = session.set_video(now).await {
            diagnose(&format!("call: video: {e}"));
        }
    }
    call.publish(session.local_id());
}

/// One of this side's captures: its frames start, then its track goes on the
/// peer connection, made anew for each media session's factory.
struct Local {
    capture: Capture,
    chosen: Option<String>,
    sound: bool,
    ready: bool,
    track: Option<RtcVideoTrack>,
    attached: bool,
}

struct Videos {
    out: VideoOut,
    internal: mpsc::UnboundedSender<Internal>,
    on_hold: bool,
    camera: Option<Local>,
    screen: Option<Local>,
    /// The peer connection's senders of this side's video, kept across a
    /// capture stopped and started again, and whether each carries a track.
    senders: HashMap<Source, (RtpSender, bool)>,
    /// What the media server takes of the screen, and what its sender was last
    /// held to, with the scale it goes out at.
    ceiling: Ceiling,
    held: Option<(Ceiling, f64)>,
    quality: ScreenQuality,
    /// What the provider was last told is sent.
    told: LocalVideo,
    /// Whether the screen goes on a session of its own
    /// ([`CallSignaling::screen_apart`]), and whether that one sends.
    apart: bool,
    shared: bool,
    /// The provider's remote videos, once it named any, and the tracks it
    /// named by their own ids.
    remote: Vec<RemoteVideo>,
    listed: bool,
    named: HashMap<String, RemoteVideo>,
    /// Every remote video track received, by id: its stream and the track.
    tracks: HashMap<String, (String, RtcVideoTrack)>,
    /// The ones shown, by track id.
    watched: HashMap<String, Watched>,
}

/// This side's shared screen's track, by which its statistics are known.
const SCREEN_TRACK: &str = "screen";

fn source_of(kind: VideoKind) -> Source {
    match kind {
        VideoKind::Camera => Source::Camera,
        VideoKind::Screen => Source::Screen,
    }
}

fn kind_of(source: Source) -> VideoKind {
    match source {
        Source::Camera => VideoKind::Camera,
        Source::Screen => VideoKind::Screen,
    }
}

impl Videos {
    fn new(out: VideoOut, internal: mpsc::UnboundedSender<Internal>) -> Self {
        Videos {
            out,
            internal,
            on_hold: false,
            camera: None,
            screen: None,
            senders: HashMap::new(),
            ceiling: Ceiling::default(),
            held: None,
            quality: ScreenQuality::DEFAULT,
            told: LocalVideo::default(),
            apart: false,
            shared: false,
            remote: Vec::new(),
            listed: false,
            named: HashMap::new(),
            tracks: HashMap::new(),
            watched: HashMap::new(),
        }
    }

    fn set_held(&mut self, held: bool) {
        self.on_hold = held;
        if held {
            for (sender, _) in self.senders.values() {
                set_active(sender, false);
            }
            self.watched.clear();
            self.screen = None;
            if let Some(camera) = &self.camera {
                // A new idle source can queue black frames for the next resume.
                camera.capture.stop();
            }
        } else {
            if self.camera.take().is_some() {
                self.want(Source::Camera, true, None, None);
            }
            self.show();
        }
    }

    fn slot(&mut self, source: Source) -> &mut Option<Local> {
        match source {
            Source::Camera => &mut self.camera,
            Source::Screen => &mut self.screen,
        }
    }

    /// Starts or stops a capture; its track follows on the next `attach`.
    /// The previews go under the local participant's identity.
    fn want(&mut self, source: Source, on: bool, chosen: Option<String>, quality: Option<ScreenQuality>) {
        if !on {
            *self.slot(source) = None;
            return;
        }
        if self.slot(source).is_some() {
            return;
        }
        let (fake, frames, internal) = (self.out.fake, self.out.frames.clone(), self.internal.clone());
        let identity = rv_voice_protocol::frames::LOCAL_PREVIEW.to_owned();
        let capture = match source {
            Source::Camera => video::camera(fake, frames, identity, internal),
            Source::Screen => {
                self.ceiling = Ceiling::default();
                self.held = None;
                self.quality = quality.unwrap_or(ScreenQuality::DEFAULT).clamped();
                video::screen(fake, chosen.clone(), self.quality, self.out.external, frames, identity, internal)
            }
        };
        *self.slot(source) = Some(Local { capture, chosen, sound: false, ready: false, track: None, attached: false });
    }

    fn news(&mut self, news: Internal) {
        match news {
            Internal::CameraReady => {
                if let Some(local) = &mut self.camera
                    && local.capture.size() != (0, 0)
                {
                    local.ready = true;
                }
            }
            Internal::ScreenReady => {
                if let Some(local) = &mut self.screen {
                    local.ready = true;
                }
            }
            Internal::Failed(source, code) => {
                if self.slot(source).take().is_some() {
                    error(code);
                }
            }
        }
    }

    /// A sender for the camera and one for the screen, with no track yet, on
    /// sections that both send and receive.
    fn prepare(&mut self, pc: &PeerConnection, streams: &dyn Fn(VideoKind) -> String) {
        for source in [Source::Camera, Source::Screen] {
            if self.senders.contains_key(&source) {
                continue;
            }
            let init = livekit::webrtc::rtp_transceiver::RtpTransceiverInit {
                direction: livekit::webrtc::rtp_transceiver::RtpTransceiverDirection::SendRecv,
                stream_ids: vec![streams(kind_of(source))],
                send_encodings: Vec::new(),
            };
            match pc.add_transceiver_for_media(livekit::webrtc::MediaType::Video, init) {
                Ok(transceiver) => {
                    self.senders.insert(source, (transceiver.sender(), false));
                }
                Err(e) => diagnose(&format!("call: video sender: {e:?}")),
            }
        }
    }

    /// Each capture delivering frames on its sender, each stopped one off it.
    fn attach(&mut self, pc: &PeerConnection, factory: &PeerConnectionFactory, session: &impl CallSignaling) {
        let sources: &[Source] = if self.apart { &[Source::Camera] } else { &[Source::Camera, Source::Screen] };
        for &source in sources {
            let label = if source == Source::Camera { "camera" } else { SCREEN_TRACK };
            let wanted = match self.slot(source) {
                Some(local) if local.ready && !local.attached => {
                    let capture = local.capture.source.clone();
                    let track = local.track.get_or_insert_with(|| factory.create_video_track(label, capture)).clone();
                    local.attached = true;
                    Some(track)
                }
                Some(_) => continue,
                None => None,
            };
            let kind = kind_of(source);
            match (self.senders.get_mut(&source), wanted) {
                (Some((sender, live)), None) if *live => {
                    // webrtc-sys dereferences the track it is given: None would crash.
                    let idle =
                        NativeVideoSource::new(VideoResolution { width: 16, height: 16 }, source == Source::Screen);
                    let _ = sender.set_track(Some(MediaStreamTrack::Video(factory.create_video_track(label, idle))));
                    *live = false;
                }
                (existing, Some(track)) => {
                    if let Some((sender, live)) = existing {
                        if sender.set_track(Some(MediaStreamTrack::Video(track.clone()))).is_ok() {
                            *live = true;
                            continue;
                        }
                        if !session.offers_in_turn() || session.video_up_front() {
                            continue;
                        }
                        diagnose(&format!("call: replacing refused {label} sender"));
                    }
                    match add_video(pc, track, session.video_stream(kind), session.reuses_section(kind)) {
                        Ok(sender) => {
                            self.senders.insert(source, (sender, true));
                        }
                        Err(e) => {
                            diagnose(&format!("call: {label} track: {e:?}"));
                            *self.slot(source) = None;
                            error(if source == Source::Camera { "camera_unavailable" } else { "screen_unavailable" });
                        }
                    }
                }
                _ => {}
            }
        }
        if self.out.external
            && let Some((sender, true)) = self.senders.get(&Source::Camera)
            && self.camera.as_ref().is_some_and(|local| local.attached)
        {
            set_active(sender, !self.on_hold);
        }
    }

    /// The screen sent within the ceiling, as its size and its sender change;
    /// with `fresh`, a complete picture goes at once: an encoding that starts
    /// again begins with one.
    fn hold_down(&mut self, fresh: bool) {
        let (Some((sender, true)), Some(local)) = (self.senders.get(&Source::Screen), &self.screen) else { return };
        let ceiling = self.ceiling;
        let (width, height) = local.capture.size();
        let scale = ceiling.scale(width, height);
        if self.held == Some((ceiling, scale)) && !fresh {
            return;
        }
        let set = |active: bool| {
            let mut parameters = sender.parameters();
            if parameters.encodings.is_empty() {
                return false;
            }
            if self.out.external {
                parameters.set_degradation_preference(DegradationPreference::MaintainResolution);
            }
            for encoding in &mut parameters.encodings {
                encoding.active = active;
                encoding.scale_resolution_down_by = Some(scale);
                encoding.max_framerate = ceiling.rate.filter(|rate| *rate > 0).map(f64::from);
                encoding.max_bitrate = ceiling.bits.filter(|bits| *bits > 0).map(|bits| u64::from(bits) * 1000);
                if self.out.external {
                    let budget = self.quality.bitrate();
                    encoding.max_bitrate = Some(encoding.max_bitrate.unwrap_or(budget).min(budget));
                }
            }
            if let Err(e) = sender.set_parameters(parameters) {
                diagnose(&format!("call: the screen's ceiling: {e}"));
                return false;
            }
            true
        };
        if fresh && !ceiling.paused() {
            set(false);
        }
        self.held = set(!ceiling.paused()).then_some((ceiling, scale));
    }

    fn sending(&self) -> LocalVideo {
        let live = |source| self.senders.get(&source).is_some_and(|(_, live)| *live);
        LocalVideo { camera: live(Source::Camera), screen: if self.apart { self.shared } else { live(Source::Screen) } }
    }

    /// Whether someone's camera or screen is on screen here.
    fn shows(&self, member: &str, source: Source) -> bool {
        self.watched.values().any(|w| !w.is_finished() && w.is(source, member))
    }

    /// The remote tracks to the app as the provider names them: a track it
    /// does not name is shown as its stream's camera until it names any.
    fn show(&mut self) {
        if self.on_hold {
            return;
        }
        let Some(frames) = self.out.frames.clone() else { return };
        let mut wanted: HashMap<String, (Source, String)> = HashMap::new();
        for (id, (stream, _)) in &self.tracks {
            let named = self
                .remote
                .iter()
                .find(|r| &r.track == id)
                .or_else(|| self.remote.iter().find(|r| &r.track == stream))
                .or_else(|| self.named.get(id));
            match named {
                Some(r) => {
                    wanted.insert(id.clone(), (source_of(r.kind), r.member.clone()));
                }
                None if !self.listed => {
                    wanted.insert(id.clone(), (Source::Camera, stream.clone()));
                }
                None => {}
            }
        }
        self.watched.retain(|id, shown| wanted.get(id).is_some_and(|(source, member)| shown.is(*source, member)));
        for (id, (source, member)) in wanted {
            if self.watched.contains_key(&id) {
                continue;
            }
            let Some((_, track)) = self.tracks.get(&id) else { continue };
            let shown = Watched::start(track.clone(), source, member, frames.clone(), self.out.external);
            self.watched.insert(id, shown);
        }
    }

    /// A media session over: its tracks and senders go, the captures stay and
    /// go on the next peer connection.
    fn drop_media(&mut self) {
        self.watched.clear();
        self.tracks.clear();
        self.remote.clear();
        self.named.clear();
        self.listed = false;
        self.senders.clear();
        (self.ceiling, self.held) = (Ceiling::default(), None);
        self.told = LocalVideo::default();
        self.shared = false;
        for local in [&mut self.camera, &mut self.screen].into_iter().flatten() {
            local.track = None;
            local.sound = false;
            local.attached = false;
        }
    }
}

/// This side's screen on a session of its own ([`CallSignaling::screen_session`])
/// and a peer connection that sends it alone, with a silent microphone as
/// Chime's web client does.
struct Share<S> {
    session: S,
    pc: Option<PeerConnection>,
    ice: Vec<IceServer>,
    peer_tx: mpsc::UnboundedSender<Peer>,
    peers: mpsc::UnboundedReceiver<Peer>,
    offering: Option<(String, tokio::time::Instant)>,
    gathered: Vec<Candidate>,
    relay_only: bool,
    connected: bool,
}

enum ShareNews {
    Event(Option<CallEvent>),
    Peer(Peer),
}

/// What a share's news did to it.
enum Step {
    Going,
    Connected,
    Failed,
}

/// The next news of the share, if there is one; never otherwise.
async fn share_news<S: CallSignaling>(share: &mut Option<Share<S>>) -> ShareNews {
    let Some(share) = share else { return std::future::pending().await };
    tokio::select! {
        event = share.session.next_event() => ShareNews::Event(event),
        Some(peer) = share.peers.recv() => ShareNews::Peer(peer),
    }
}

impl<S: CallSignaling + Send + 'static> Share<S> {
    fn new(session: S) -> Self {
        let (peer_tx, peers) = mpsc::unbounded_channel();
        Share {
            session,
            pc: None,
            ice: Vec::new(),
            peer_tx,
            peers,
            offering: None,
            gathered: Vec::new(),
            relay_only: false,
            connected: false,
        }
    }

    async fn step(
        &mut self,
        news: ShareNews,
        factory: &PeerConnectionFactory,
        screen: Option<NativeVideoSource>,
    ) -> Step {
        match news {
            ShareNews::Event(None | Some(CallEvent::Ended(_) | CallEvent::Over(_))) => Step::Failed,
            ShareNews::Event(Some(CallEvent::IceServers(servers))) => {
                self.ice = servers
                    .into_iter()
                    .map(|s| IceServer { urls: s.urls, username: s.username, password: s.credential })
                    .collect();
                Step::Going
            }
            ShareNews::Event(Some(CallEvent::OfferWanted { relay_only })) => {
                self.relay_only = relay_only;
                if self.pc.is_none() {
                    let Some(screen) = screen else { return Step::Failed };
                    match self.open(factory, screen) {
                        Ok(pc) => self.pc = Some(pc),
                        Err(e) => {
                            diagnose(&format!("call: screen: {e}"));
                            return Step::Failed;
                        }
                    }
                }
                let Some(pc) = &self.pc else { return Step::Failed };
                match offer(pc, true).await {
                    Ok(sdp) => {
                        self.offering = Some((sdp, tokio::time::Instant::now()));
                        if self.connected || pc.ice_gathering_state() == IceGatheringState::Complete {
                            let _ = self.peer_tx.send(Peer::Gathered);
                        }
                        Step::Going
                    }
                    Err(e) => {
                        diagnose(&format!("call: screen offer: {e}"));
                        Step::Failed
                    }
                }
            }
            ShareNews::Event(Some(CallEvent::Answer { sdp })) => {
                let Some(pc) = &self.pc else { return Step::Going };
                let set = match SessionDescription::parse(&sdp, SdpType::Answer) {
                    Ok(answer) => pc.set_remote_description(answer).await.map_err(|e| format!("{e:?}")),
                    Err(e) => Err(format!("{e:?}")),
                };
                match set {
                    Ok(()) => Step::Going,
                    Err(e) => {
                        diagnose(&format!("call: screen answer: {e}"));
                        if self.connected { Step::Going } else { Step::Failed }
                    }
                }
            }
            ShareNews::Event(Some(_)) => Step::Going,
            ShareNews::Peer(Peer::Candidate(c)) => {
                self.gathered.push(Candidate { mid: c.sdp_mid(), line: c.candidate() });
                Step::Going
            }
            ShareNews::Peer(Peer::Gathered) => {
                if self.send_offer().await.is_err() {
                    Step::Failed
                } else {
                    Step::Going
                }
            }
            ShareNews::Peer(Peer::State(state)) => {
                debug(&format!("screen peer connection {state:?}"));
                match state {
                    PeerConnectionState::Connected if !self.connected => {
                        self.connected = true;
                        Step::Connected
                    }
                    PeerConnectionState::Failed => Step::Failed,
                    _ => Step::Going,
                }
            }
            ShareNews::Peer(Peer::Track { .. } | Peer::Video { .. } | Peer::Refused(_)) => Step::Going,
        }
    }

    /// The peer connection: a silent microphone, then the screen on a section
    /// that also receives, as Chime's web client offers it.
    fn open(&self, factory: &PeerConnectionFactory, screen: NativeVideoSource) -> Result<PeerConnection, String> {
        let pc = open(factory, self.ice.clone(), self.relay_only, self.peer_tx.clone())?;
        let stream = self.session.local_id().to_owned();
        let options =
            AudioSourceOptions { echo_cancellation: false, noise_suppression: false, auto_gain_control: false };
        let silence = factory.create_audio_track("content", NativeAudioSource::new(options, 48_000, 1, 100));
        pc.add_track(MediaStreamTrack::Audio(silence), &[stream]).map_err(|e| format!("audio: {e:?}"))?;
        let track = factory.create_video_track("screen", screen);
        add_video(&pc, track, self.session.video_stream(VideoKind::Screen), true)
            .map_err(|e| format!("screen: {e:?}"))?;
        Ok(pc)
    }

    fn offer_due(&self) -> bool {
        self.offering.as_ref().is_some_and(|(_, at)| {
            at.elapsed() > GATHERING || (self.relay_only && !self.gathered.is_empty() && at.elapsed() > FIRST_CANDIDATE)
        })
    }

    async fn send_offer(&mut self) -> Result<(), rv_call::Error> {
        let Some((sdp, _)) = self.offering.take() else { return Ok(()) };
        self.session.offer(&rv_call::sdp_with_candidates(&sdp, &self.gathered)).await
    }

    /// Its peer connection closed, its session left in the background.
    fn close(self) {
        let Share { mut session, pc, .. } = self;
        if let Some(pc) = pc {
            pc.close();
        }
        tokio::spawn(async move { session.leave().await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(sent: u64, received: u64, energy: f64, seconds: f64) -> Vec<RtcStats> {
        use livekit::webrtc::stats::{InboundRtpStats, MediaSourceStats, OutboundRtpStats};
        let mut out = OutboundRtpStats::default();
        out.stream.kind = "audio".into();
        out.sent.packets_sent = sent;
        let mut inbound = InboundRtpStats::default();
        inbound.stream.kind = "audio".into();
        inbound.received.packets_received = received;
        inbound.received.packets_lost = 2;
        inbound.inbound.total_samples_duration = seconds;
        let mut microphone = MediaSourceStats::default();
        microphone.source.kind = "audio".into();
        microphone.audio.total_audio_energy = energy;
        microphone.audio.total_samples_duration = seconds;
        vec![RtcStats::OutboundRtp(out), RtcStats::InboundRtp(inbound), RtcStats::MediaSource(microphone)]
    }

    #[test]
    fn a_sample_tells_what_passed_since_the_last_one() {
        let mut sampler = Sampler::default();
        let mut sample = |stats: &[RtcStats]| sampler.sample(stats, |_| false);
        let first = sample(&audio(600, 590, 1.0, 10.0));
        assert_eq!((first.sent, first.received, first.lost), (600, 590, 2));
        assert!(!first.microphone_silent && first.sound_silent);
        let second = sample(&audio(1100, 1080, 1.0, 20.0));
        assert_eq!((second.sent, second.received, second.lost), (500, 490, 0));
        assert!(second.microphone_silent, "its energy did not grow");
        let renewed = sample(&audio(40, 30, 0.1, 2.0));
        assert_eq!((renewed.sent, renewed.received), (40, 30), "a new connection counts from zero");
        assert!(!renewed.microphone_silent);
    }

    async fn next(session: &mut External) -> Option<Option<CallEvent>> {
        tokio::time::timeout(Duration::ZERO, session.next_event()).await.ok()
    }

    #[tokio::test]
    async fn an_external_call_offers_once_however_often_it_is_asked() {
        let mut session = External::new("me".into(), false, false, None, 0, false, Vec::new());
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::IceServers(_)))));
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::OfferWanted { .. }))));
        for _ in 0..1000 {
            assert!(next(&mut session).await.is_none(), "nothing more, ever");
        }
    }

    #[tokio::test]
    async fn an_external_call_starts_with_the_relays_it_was_given() {
        let relay = rv_call::IceServer {
            urls: vec!["turns:relay.example:443".into()],
            username: "u".into(),
            credential: "p".into(),
        };
        let mut session = External::new("me".into(), true, true, None, 0, false, vec![relay.clone()]);
        assert_eq!(session.ice_servers(), vec![relay.clone()], "before any event, for an offer that comes first");
        match next(&mut session).await {
            Some(Some(CallEvent::IceServers(servers))) => assert_eq!(servers, vec![relay]),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn an_answering_call_never_offers() {
        let mut session = External::new("me".into(), true, false, None, 0, false, Vec::new());
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::IceServers(_)))));
        for _ in 0..1000 {
            assert!(next(&mut session).await.is_none());
        }
    }

    #[tokio::test]
    async fn a_video_call_offers_again_for_each_change_of_what_it_sends() {
        let mut session = External::new("me".into(), true, true, None, 0, false, Vec::new());
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::IceServers(_)))));
        assert!(next(&mut session).await.is_none());
        assert!(session.can_send(VideoKind::Camera) && session.can_send(VideoKind::Screen));
        assert!(session.reuses_section(VideoKind::Camera) && !session.reuses_section(VideoKind::Screen));
        assert!(session.offers_in_turn() && session.offers_to_receive_video());
        assert_eq!(session.video_stream(VideoKind::Screen), "me-screen");
        session.set_video(LocalVideo { camera: true, screen: false }).await.unwrap();
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::OfferWanted { relay_only: false }))));
        assert!(next(&mut session).await.is_none(), "once per change");
        let mut audio = External::new("me".into(), false, false, None, 0, false, Vec::new());
        audio.set_video(LocalVideo { camera: true, screen: false }).await.unwrap();
        assert!(!audio.can_send(VideoKind::Camera) && !audio.offers_to_receive_video());
        assert!(matches!(next(&mut audio).await, Some(Some(CallEvent::IceServers(_)))));
        assert!(matches!(next(&mut audio).await, Some(Some(CallEvent::OfferWanted { .. }))));
        assert!(next(&mut audio).await.is_none(), "an audio call never offers again");
    }

    /// Each section's kind, direction and stream.
    fn sections(sdp: &str) -> Vec<(String, String, String)> {
        let mut out: Vec<(String, String, String)> = Vec::new();
        for line in sdp.lines() {
            if let Some(media) = line.strip_prefix("m=") {
                out.push((media.split(' ').next().unwrap_or("").to_owned(), String::new(), String::new()));
            } else if let Some(last) = out.last_mut() {
                if matches!(line, "a=recvonly" | "a=inactive" | "a=sendonly" | "a=sendrecv") {
                    last.1 = line[2..].to_owned();
                } else if let Some(msid) = line.strip_prefix("a=msid:") {
                    last.2 = msid.split(' ').next().unwrap_or("").to_owned();
                }
            }
        }
        out
    }

    #[tokio::test]
    async fn a_shared_screen_offers_a_silent_microphone_and_the_screen_alone() {
        let factory = PeerConnectionFactory::default();
        let screen = || Some(NativeVideoSource::new(VideoResolution { width: 16, height: 16 }, true));
        let wanted = || ShareNews::Event(Some(CallEvent::OfferWanted { relay_only: false }));
        let mut share = Share::new(External::new("me".into(), false, true, None, 0, false, Vec::new()));
        let servers = ShareNews::Event(Some(CallEvent::IceServers(Vec::new())));
        assert!(matches!(share.step(servers, &factory, screen()).await, Step::Going));
        assert!(matches!(share.step(wanted(), &factory, screen()).await, Step::Going));
        let (sdp, _) = share.offering.clone().expect("an offer waits for gathering");
        assert_eq!(
            sections(&sdp),
            [
                ("audio".to_owned(), "sendrecv".to_owned(), "me".to_owned()),
                ("video".to_owned(), "sendrecv".to_owned(), "me-screen".to_owned())
            ]
        );
        assert!(matches!(share.step(wanted(), &factory, None).await, Step::Going), "a renegotiation keeps its tracks");
        assert_eq!(sections(&share.offering.clone().unwrap().0).len(), 2);
        let connected = ShareNews::Peer(Peer::State(PeerConnectionState::Connected));
        assert!(matches!(share.step(connected, &factory, None).await, Step::Connected));
        let ended = ShareNews::Event(Some(CallEvent::Ended("connection_lost".into())));
        assert!(matches!(share.step(ended, &factory, None).await, Step::Failed));
        share.close();

        let mut bare = Share::new(External::new("me".into(), false, true, None, 0, false, Vec::new()));
        assert!(matches!(bare.step(wanted(), &factory, None).await, Step::Failed), "no screen, no share");
        assert!(matches!(bare.step(ShareNews::Event(None), &factory, None).await, Step::Failed));
    }

    fn receiving(sdp: &str) -> Vec<&str> {
        let mut video = false;
        sdp.lines()
            .filter(|line| {
                if let Some(media) = line.strip_prefix("m=") {
                    video = media.starts_with("video");
                }
                video && matches!(*line, "a=recvonly" | "a=inactive" | "a=sendonly" | "a=sendrecv")
            })
            .collect()
    }

    #[tokio::test]
    async fn offers_carry_the_receiving_sections_asked_and_keep_them() {
        let factory = PeerConnectionFactory::default();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut call = Call::new(audio::Mix::new());
        call.pc = Some(open(&factory, Vec::new(), false, tx).unwrap());
        assert!(receiving(&offer(call.pc.as_ref().unwrap(), false).await.unwrap()).is_empty());

        call.add_receivers(2);
        assert_eq!(receiving(&offer(call.pc.as_ref().unwrap(), true).await.unwrap()), ["a=recvonly", "a=recvonly"]);
        call.add_receivers(1);
        assert_eq!(receiving(&offer(call.pc.as_ref().unwrap(), true).await.unwrap()), ["a=recvonly", "a=recvonly"]);
        call.add_receivers(3);
        assert_eq!(
            receiving(&offer(call.pc.as_ref().unwrap(), true).await.unwrap()),
            ["a=recvonly", "a=recvonly", "a=recvonly"]
        );
        assert_eq!(
            receiving(&offer(call.pc.as_ref().unwrap(), false).await.unwrap()),
            ["a=inactive", "a=inactive", "a=inactive"],
            "the legacy option takes receiving away from every video section"
        );
    }

    #[tokio::test]
    async fn computer_sound_follows_microphone_mute_deafen_and_the_current_share() {
        let mix = audio::Mix::new();
        let (tap, mut frames) = mpsc::unbounded_channel();
        mix.set_tap(Some(tap));
        let (mut sound, _, _) = audio::Audio::start(mix.clone(), true, "", "");
        let (factory, microphone) = media(&sound);
        let mut call = Call::new(mix);
        let (tx, _rx) = mpsc::unbounded_channel();
        let (internal, _news) = mpsc::unbounded_channel();
        let session = External::new("me".into(), false, true, None, 1, true, Vec::new());
        let pc = open(&factory, Vec::new(), false, tx).unwrap();
        let mut video = Videos::new(VideoOut { frames: None, fake: true, external: true }, internal);
        video.prepare(&pc, &|kind| session.video_stream(kind));
        video.want(Source::Screen, true, Some("screen:0".into()), None);
        video.news(Internal::ScreenReady);
        video.attach(&pc, &factory, &session);
        assert!(video.sending().screen);
        call.video = Some(video);
        let mut command = |cmd| local(Ok(cmd), &mut call, &microphone, &mut sound);
        let hear = async |frames: &mut mpsc::UnboundedReceiver<Vec<i16>>, program: bool| {
            while frames.try_recv().is_ok() {}
            tokio::time::timeout(Duration::from_secs(2), async {
                let mut observed = 0;
                while observed < 10 {
                    let frame = frames.recv().await.unwrap();
                    let mixed = frame.iter().any(|sample| sample.unsigned_abs() > 12_000);
                    if !program {
                        assert!(!mixed, "computer sound reached the microphone without consent");
                    }
                    if mixed == program {
                        observed += 1;
                    }
                }
            })
            .await
            .unwrap();
        };
        hear(&mut frames, false).await;
        command(Command::SetScreenSound { enabled: true });
        hear(&mut frames, true).await;
        command(Command::SetMicrophone { enabled: false });
        tokio::time::sleep(Duration::from_millis(50)).await;
        while frames.try_recv().is_ok() {}
        assert!(tokio::time::timeout(Duration::from_millis(80), frames.recv()).await.is_err());
        command(Command::SetMicrophone { enabled: true });
        hear(&mut frames, true).await;
        command(Command::SetDeafened { deafened: true });
        tokio::time::sleep(Duration::from_millis(50)).await;
        while frames.try_recv().is_ok() {}
        assert!(tokio::time::timeout(Duration::from_millis(80), frames.recv()).await.is_err());
        command(Command::SetDeafened { deafened: false });
        hear(&mut frames, true).await;
        command(Command::StopScreenShare);
        hear(&mut frames, false).await;

        let video = call.video.as_mut().unwrap();
        video.want(Source::Screen, true, Some("screen:0".into()), None);
        video.news(Internal::ScreenReady);
        video.attach(&pc, &factory, &session);
        local(Ok(Command::SetScreenSound { enabled: true }), &mut call, &microphone, &mut sound);
        hear(&mut frames, true).await;
        call.set_held(true, &microphone, &factory).unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        while frames.try_recv().is_ok() {}
        assert!(tokio::time::timeout(Duration::from_millis(200), frames.recv()).await.is_err());
        call.set_held(false, &microphone, &factory).unwrap();
        assert!(call.video.as_ref().unwrap().screen.is_none());
        hear(&mut frames, false).await;
    }

    #[tokio::test]
    async fn hold_keeps_the_stopped_camera_source_until_a_fresh_capture_is_ready() {
        let (internal, mut news) = mpsc::unbounded_channel();
        let mut videos = Videos::new(VideoOut { frames: None, fake: true, external: true }, internal);
        videos.want(Source::Camera, true, None, None);
        for _ in 0..2 {
            let ready = tokio::time::timeout(Duration::from_secs(2), news.recv()).await.unwrap().unwrap();
            assert!(matches!(ready, Internal::CameraReady));
            assert_eq!(videos.camera.as_ref().unwrap().capture.size(), (640, 480));
            videos.news(ready);
            videos.set_held(true);
            assert_eq!(videos.camera.as_ref().unwrap().capture.size(), (640, 480), "no idle replacement");
            videos.drop_media();
            videos.set_held(false);
            assert!(!videos.camera.as_ref().unwrap().ready, "resume waits for a new picture");
        }
    }

    #[tokio::test]
    async fn a_call_with_video_up_front_offers_its_sections_once_and_swaps_their_tracks() {
        let session = External::new("me".into(), false, true, None, 1, true, Vec::new());
        assert!(session.video_up_front());
        assert!(
            !External::new("me".into(), false, false, None, 0, true, Vec::new()).video_up_front(),
            "an audio call has none"
        );
        let factory = PeerConnectionFactory::default();
        let (tx, _rx) = mpsc::unbounded_channel();
        let (internal, mut news) = mpsc::unbounded_channel();
        let mut videos = Videos::new(VideoOut { frames: None, fake: true, external: true }, internal);
        let mut call = Call::new(audio::Mix::new());
        let pc = open(&factory, Vec::new(), false, tx).unwrap();
        videos.prepare(&pc, &|kind| session.video_stream(kind));
        videos.prepare(&pc, &|kind| session.video_stream(kind));
        call.pc = Some(pc);
        call.add_receivers(session.receive_videos());
        let first = offer(call.pc.as_ref().unwrap(), true).await.unwrap();
        assert_eq!(receiving(&first), ["a=sendrecv", "a=sendrecv", "a=recvonly"], "{first}");
        for stream in ["a=msid:me-camera ", "a=msid:me-screen "] {
            assert!(first.contains(stream), "{stream}: {first}");
        }
        assert_eq!(videos.sending(), LocalVideo::default());

        let pc = call.pc.as_ref().unwrap();
        videos.want(Source::Camera, true, None, None);
        videos.news(tokio::time::timeout(Duration::from_secs(2), news.recv()).await.unwrap().unwrap());
        videos.attach(pc, &factory, &session);
        assert_eq!(videos.sending(), LocalVideo { camera: true, screen: false });
        let on = offer(pc, true).await.unwrap();
        assert_eq!(receiving(&on), ["a=sendrecv", "a=sendrecv", "a=recvonly"], "no section added: {on}");
        videos.want(Source::Camera, false, None, None);
        videos.attach(pc, &factory, &session);
        assert_eq!(videos.sending(), LocalVideo::default());
    }

    #[tokio::test]
    async fn a_call_with_video_up_front_never_offers_again_for_its_video() {
        let mut session = External::new("me".into(), false, true, None, 0, true, Vec::new());
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::IceServers(_)))));
        assert!(matches!(next(&mut session).await, Some(Some(CallEvent::OfferWanted { .. }))));
        session.set_video(LocalVideo { camera: true, screen: true }).await.unwrap();
        assert!(next(&mut session).await.is_none());
    }
}

/// A call carried as raw PCM by another process (`Command::ConnectPcm`, a WhatsApp
/// call): 16 kHz mono in 60 ms frames over TCP, resampled from and to this side's
/// 48 kHz processing, so the echo canceller, the noise remover, the devices and who
/// speaks all work as in any call. Its video goes on a second connection
/// (pcm_video.rs). It ends when the app says so, or the socket closes.
pub async fn run_pcm(
    address: String,
    fake: bool,
    video_out: VideoOut,
    commands: &mut mpsc::UnboundedReceiver<Result<Command, ()>>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    emit(Event::State { state: State::Connecting });
    let Some((host, token)) = address.split_once('#') else {
        emit(Event::State { state: State::Disconnected });
        emit(Event::Disconnected { reason: "connect_failed".into() });
        return;
    };
    let socket = match tokio::net::TcpStream::connect(host).await {
        Ok(socket) => socket,
        Err(e) => {
            diagnose(&format!("call: audio socket: {e}"));
            emit(Event::State { state: State::Disconnected });
            emit(Event::Disconnected { reason: "connect_failed".into() });
            return;
        }
    };
    let _ = socket.set_nodelay(true);
    let (mut read, mut write) = socket.into_split();
    if write.write_all(format!("{token}\n").as_bytes()).await.is_err() {
        emit(Event::State { state: State::Disconnected });
        emit(Event::Disconnected { reason: "connect_failed".into() });
        return;
    }
    let mix = audio::Mix::new();
    let (mut sound, input, output) = audio::Audio::start(mix.clone(), fake, "", "");
    report((input, output));
    let (_factory, microphone) = media(&sound);
    let mut call = Call::new(mix.clone());
    call.apply(&microphone);
    let (internal, mut captures) = mpsc::unbounded_channel();
    let (news_tx, mut news) = mpsc::unbounded_channel();
    let flags = Arc::new(pcm_video::Flags::default());
    let mut video = PcmVideo::connect(host, token, video_out, internal, news_tx, flags.clone());
    if video.is_some() {
        call.pcm_video = Some(flags);
    }
    emit(Event::CallVideo { camera: video.is_some(), screen: video.is_some() });
    let (tap, mut tapped) = mpsc::unbounded_channel::<Vec<i16>>();
    mix.set_tap(Some(tap));
    // The far side's frames, played 10 ms at a time on this side's clock.
    let (heard_tx, mut heard) = mpsc::unbounded_channel::<Vec<i16>>();
    let reader = tokio::spawn(async move {
        let mut bytes = vec![0u8; PCM_FRAME * 2];
        while read.read_exact(&mut bytes).await.is_ok() {
            let frame: Vec<i16> = bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            if heard_tx.send(frame).is_err() {
                return;
            }
        }
    });
    call.connected = true;
    emit(Event::State { state: State::Connected });
    let mut queue: std::collections::VecDeque<Vec<i16>> = std::collections::VecDeque::new();
    let mut playing = false;
    let mut captured: Vec<i16> = Vec::with_capacity(PCM_FRAME);
    let mut decimator = Decimator::new();
    let mut send = tokio::time::interval(Duration::from_millis(60));
    let mut play = tokio::time::interval(Duration::from_millis(10));
    let mut activity = tokio::time::interval(Duration::from_millis(100));
    for tick in [&mut send, &mut play, &mut activity] {
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    }
    call.stream = Some("pcm-mix".to_owned());
    let debug = std::env::var("RV_VOICE_DEBUG").as_deref() == Ok("1");
    let mut recovered: Option<std::time::Instant> = None;
    let mut ticks: u64 = 0;
    let reason = loop {
        tokio::select! {
            command = commands.recv() => match command {
                None | Some(Ok(Command::Disconnect)) => break "client_initiated".to_owned(),
                Some(Ok(Command::RemoteEnded { reason })) => break reason,
                Some(Ok(Command::RemoteRoster { members })) => {
                    call.roster = members.into_iter().map(|m| CallMember { id: m.id, name: m.name, muted: m.muted }).collect();
                    if let (Some(video), Some(first)) = (&video, call.roster.first()) {
                        video.set_peer(&first.id);
                    }
                    call.publish("me");
                }
                Some(Ok(command @ (Command::SetCamera { .. } | Command::StartScreenShare { .. } | Command::StopScreenShare | Command::ListScreens))) if video.is_some() => {
                    if let Some(video) = &mut video {
                        video.command(command);
                    }
                }
                Some(command) => local(command, &mut call, &microphone, &mut sound),
            },
            Some(capture) = captures.recv() => {
                if let Some(video) = &mut video {
                    video.news(capture);
                }
            }
            Some(pcm_video::News::Refused) = news.recv() => {
                if let Some(video) = &mut video {
                    video.refused();
                }
            }
            frame = heard.recv() => {
                let Some(frame) = frame else { break "remote_ended".to_owned() };
                queue.extend(upsampled(&frame));
                if queue.len() > PCM_BACKLOG {
                    queue.drain(..queue.len() - PCM_PRIME);
                }
            }
            Some(frame) = tapped.recv() => captured.extend(decimator.push(&frame)),
            _ = send.tick() => {
                // Silence while muted: the library wants a frame every 60 ms.
                captured.resize(captured.len().max(PCM_FRAME), 0);
                let frame: Vec<i16> = captured.drain(..PCM_FRAME).collect();
                if captured.len() > PCM_FRAME * 2 {
                    captured.clear();
                }
                let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
                if write.write_all(&bytes).await.is_err() {
                    break "remote_ended".to_owned();
                }
            }
            _ = play.tick() => {
                if !playing && queue.len() >= PCM_PRIME {
                    playing = true;
                }
                if playing {
                    match queue.pop_front() {
                        Some(frame) => mix.play("pcm-mix", &frame),
                        None => playing = false,
                    }
                }
            }
            _ = activity.tick() => {
                call.tick("me");
                ticks += 1;
                if debug && ticks.is_multiple_of(50) {
                    diagnose(&format!("call 5 s: {} queue {}", mix.stats.report(), queue.len()));
                }
                // A sound stream that died (a device gone, the sound server
                // restarted) is reopened, at most every 2 s, as in a room.
                if recovered.is_none_or(|at| at.elapsed() >= RECOVERY)
                    && mix.broken.swap(false, std::sync::atomic::Ordering::Relaxed)
                {
                    recovered = Some(std::time::Instant::now());
                    error("device_lost");
                    report(sound.recover());
                }
                if ticks.is_multiple_of(30) {
                    report(sound.follow_defaults());
                }
            }
        }
    };
    reader.abort();
    drop(video);
    mix.set_tap(None);
    drop(sound);
    diagnose(&format!("call: ended ({reason})"));
    emit(Event::State { state: State::Disconnected });
    emit(Event::Disconnected { reason });
}

/// A frame of a call carried as raw PCM: 60 ms at 16 kHz.
const PCM_FRAME: usize = 960;
/// 10 ms frames of the far side to hold before playing, and at most.
const PCM_PRIME: usize = 8;
const PCM_BACKLOG: usize = 30;
