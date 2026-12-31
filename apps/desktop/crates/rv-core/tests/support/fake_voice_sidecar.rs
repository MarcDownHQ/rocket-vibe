//! Speaks the rv-voice sidecar protocol without any audio, for tests/voice.rs.
//! Argument `old`: announce another protocol version; `silent`: never say hello;
//! `sdp`: an external call's offers and answers are session descriptions.
//! Connect URLs: `fake://crash` exits without a word, `fake://refused` fails to
//! connect, `fake://moved` is taken over by another device right after joining.
//! `fake://no-screen` cancels every screen share as a closed picker would,
//! `fake://two-screens` captures only `screen:0` or `screen:1`, once named.
//! `fake://declined` has the other side refuse every switch to video.
//! Whatever the URL, `screen:closed` is a picker closed, and `screen:waiting`
//! gives its first picture only at the next `ListScreens`.
//! An external call offers once connected and again each time its camera or
//! screen changes, unless its video came up front; the videos named by `RemoteVideos`
//! show on `peer`.
//! The token is used as the local identity, followed by `#<key>` in an
//! encrypted session (the key `SetKey` replaces), so tests see what it got.
//! Video: once connected, a 4 by 2 frame of `peer`'s camera; the camera and the
//! screen send a 2 by 2 preview of this side, and an end marker when stopped.
//! A remote answer connects the media and gives one sample of it.
//! `ListScreens` names one screen and one window, with a 2 by 2 thumbnail of the
//! window; `SetInputVolume` answers an input level of half the volume.
use rv_voice_protocol::frames::{self, Header, Source};
use rv_voice_protocol::{
    Command, ConnectionState, Device, Event, MediaSample, MediaState, Participant, ScreenKind, ScreenSource, VERSION,
    thumbnail,
};
use std::io::{BufRead, Write};
use std::net::TcpStream;

fn frame(stream: &mut Option<TcpStream>, source: Source, identity: &str, width: u32, height: u32) {
    let pixels = vec![200u8; (width * height * 4) as usize];
    let header = Header { source, identity: identity.into(), width, height };
    if let Some(stream) = stream {
        let _ = stream.write_all(&frames::message(&header, &pixels));
    }
}

fn emit(event: Event) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", event.line());
    let _ = out.flush();
}

/// `name`, or with the `sdp` argument a description of one microphone by that name.
fn described(name: String) -> String {
    if std::env::args().nth(1).as_deref() != Some("sdp") {
        return name;
    }
    format!(
        "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns={name}\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
         m=audio 9 UDP/TLS/RTP/SAVPF 111\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\na=sendrecv\r\na=rtcp-mux\r\n\
         a=rtpmap:111 opus/48000/2\r\na=candidate:1 1 udp 21 203.0.113.9 50000 typ host\r\n"
    )
}

fn ended(reason: &str) {
    emit(Event::State { state: ConnectionState::Disconnected });
    emit(Event::Disconnected { reason: reason.into() });
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("silent") => return std::thread::sleep(std::time::Duration::from_secs(30)),
        Some("old") => emit(Event::Hello { version: VERSION + 1, sidecar: "old".into() }),
        _ => emit(Event::Hello { version: VERSION, sidecar: "fake".into() }),
    }
    let mut me = Participant {
        identity: String::new(),
        local: true,
        muted: false,
        deafened: false,
        speaking: false,
        level: 0.0,
        camera: false,
        screen: false,
        name: None,
    };
    let mut peer = Participant {
        identity: "peer".into(),
        local: false,
        muted: false,
        deafened: false,
        speaking: true,
        level: 0.4,
        camera: false,
        screen: false,
        name: None,
    };
    let mut connected = false;
    let mut url = String::new();
    let mut video: Option<TcpStream> = None;
    let mut offers = 0;
    let mut up_front = false;
    let mut waiting = false;
    let publish = |me: &Participant, peer: &Participant| {
        emit(Event::Participants { participants: vec![me.clone(), peer.clone()] })
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(command) = serde_json::from_str::<Command>(&line) else {
            emit(Event::Error { code: "invalid_command".into() });
            continue;
        };
        match command {
            Command::Connect { url: joined, token, e2ee_key } => {
                url = joined;
                match url.as_str() {
                    "fake://crash" => std::process::exit(3),
                    "fake://refused" => return ended("connect_failed"),
                    _ => {}
                }
                me.identity = match e2ee_key {
                    Some(key) => format!("{token}#{key}"),
                    None => token,
                };
                emit(Event::State { state: ConnectionState::Connecting });
                emit(Event::State { state: ConnectionState::Connected });
                connected = true;
                publish(&me, &peer);
                frame(&mut video, Source::Camera, "peer", 4, 2);
                if url == "fake://moved" {
                    return ended("duplicate_identity");
                }
            }
            Command::ConnectJitsi { room, display_name, .. } => {
                url = format!("jitsi://{room}");
                me.identity = display_name;
                emit(Event::State { state: ConnectionState::Connecting });
                emit(Event::State { state: ConnectionState::Connected });
                connected = true;
                publish(&me, &peer);
            }
            Command::ConnectExternal { identity, video, video_up_front, .. } => {
                url = "external".to_owned();
                up_front = video_up_front;
                me.identity = identity;
                emit(Event::State { state: ConnectionState::Connecting });
                emit(Event::State { state: ConnectionState::Connected });
                emit(Event::CallVideo { camera: video, screen: video });
                connected = true;
                publish(&me, &peer);
                offers += 1;
                emit(Event::LocalOffer { sdp: described(format!("offer {offers}")), restart: false, fresh: false });
            }
            Command::RemoteVideos { videos } => {
                let of = |screen: bool| videos.iter().any(|v| v.member == peer.identity && v.screen == screen);
                (peer.camera, peer.screen) = (of(false), of(true));
                publish(&me, &peer);
            }
            Command::OfferRejected { again: false } => {}
            Command::OfferRejected { again: true } => {
                offers += 1;
                emit(Event::LocalOffer { sdp: described(format!("offer {offers}")), restart: false, fresh: false });
            }
            Command::NewOffer => {
                offers += 1;
                emit(Event::LocalOffer { sdp: described(format!("offer {offers}")), restart: false, fresh: true });
            }
            Command::RemoteOffer { sdp, fresh, data_channel } => {
                let sdp = described(format!("{sdp}:{fresh}:{}", data_channel.unwrap_or_default()));
                emit(Event::LocalAnswer { sdp });
            }
            Command::RemoteAnswer { .. } => {
                emit(Event::MediaState { state: MediaState::Connected });
                emit(Event::Media { sample: MediaSample { sent: 500, received: 499, ..MediaSample::default() } });
            }
            Command::ConnectPcm { .. } | Command::SendData { .. } | Command::RemoteRoster { .. } => {}
            Command::RemoteEnded { reason } => return ended(&reason),
            Command::ConnectMattermost { server, channel_id, .. } => {
                url = format!("{server}#{channel_id}");
                me.identity = "mattermost".to_owned();
                emit(Event::State { state: ConnectionState::Connecting });
                emit(Event::State { state: ConnectionState::Connected });
                connected = true;
                publish(&me, &peer);
            }
            Command::ConnectChime { signaling_url, attendee_id, .. } => {
                url = signaling_url;
                me.identity = attendee_id;
                emit(Event::State { state: ConnectionState::Connecting });
                emit(Event::State { state: ConnectionState::Connected });
                connected = true;
                publish(&me, &peer);
            }
            Command::SetMicrophone { enabled } => {
                me.muted = !enabled;
                if connected {
                    publish(&me, &peer);
                }
            }
            Command::SetDeafened { deafened } => {
                me.deafened = deafened;
                if connected {
                    publish(&me, &peer);
                }
            }
            Command::ListDevices => emit(Event::Devices {
                inputs: vec![Device { id: "mic-1".into(), name: "Fake microphone".into(), default: true }],
                outputs: vec![Device { id: "spk-1".into(), name: "Fake speakers".into(), default: true }],
            }),
            Command::SetInput { device } | Command::SetOutput { device } => {
                if !["", "mic-1", "spk-1"].contains(&device.as_str()) {
                    emit(Event::Error { code: "device_not_found".into() });
                }
            }
            Command::SetKey { key } => {
                let Some((token, _)) = me.identity.split_once('#') else {
                    emit(Event::Error { code: "not_encrypted".into() });
                    continue;
                };
                me.identity = format!("{token}#{key}");
                publish(&me, &peer);
            }
            Command::Video { address, token } => {
                video = TcpStream::connect(address).ok();
                if let Some(stream) = &mut video {
                    let _ = stream.write_all(&frames::handshake(&token));
                }
            }
            Command::SetCamera { enabled: true } if url == "fake://declined" => {
                emit(Event::Error { code: "video_declined".into() });
            }
            Command::SetCamera { enabled } => {
                me.camera = enabled;
                let identity = me.identity.clone();
                if enabled {
                    frame(&mut video, Source::Camera, &identity, 2, 2)
                } else {
                    frame(&mut video, Source::Camera, &identity, 0, 0)
                }
                publish(&me, &peer);
                if url == "external" && !up_front {
                    offers += 1;
                    emit(Event::LocalOffer { sdp: described(format!("offer {offers}")), restart: false, fresh: false });
                }
            }
            // The preview's width tells the test whether the call's voices were
            // asked for, its height the chosen quality's lines by 360.
            Command::StartScreenShare { with_call, source, quality } => {
                if url == "fake://two-screens" && !matches!(source.as_deref(), Some("screen:0" | "screen:1")) {
                    emit(Event::Error { code: "screen_unchosen".into() });
                    continue;
                }
                if source.as_deref() == Some("screen:waiting") {
                    waiting = true;
                    continue;
                }
                if url == "fake://no-screen" || source.as_deref() == Some("screen:closed") {
                    emit(Event::Error { code: "screen_cancelled".into() });
                    continue;
                }
                me.screen = true;
                let identity = me.identity.clone();
                let height = quality.map_or(2, |q| q.height / 360);
                frame(&mut video, Source::Screen, &identity, if with_call { 4 } else { 2 }, height);
                publish(&me, &peer);
                if url == "external" && !up_front {
                    offers += 1;
                    emit(Event::LocalOffer { sdp: described(format!("offer {offers}")), restart: false, fresh: false });
                }
            }
            Command::ListScreens => {
                emit(Event::Screens {
                    screens: vec![
                        ScreenSource { id: "screen:0".into(), kind: ScreenKind::Screen, title: String::new() },
                        ScreenSource { id: "window:7".into(), kind: ScreenKind::Window, title: "Editor".into() },
                    ],
                });
                frame(&mut video, Source::Screen, &thumbnail("window:7"), 2, 2);
                if std::mem::take(&mut waiting) {
                    me.screen = true;
                    publish(&me, &peer);
                    if url == "external" && !up_front {
                        offers += 1;
                        let sdp = described(format!("offer {offers}"));
                        emit(Event::LocalOffer { sdp, restart: false, fresh: false });
                    }
                }
            }
            Command::SetInputVolume { volume } => emit(Event::InputLevel { level: volume / 2.0 }),
            Command::SetParticipantVolume { .. }
            | Command::SetOutputVolume { .. }
            | Command::SetNoiseSuppression { .. } => {}
            Command::StopScreenShare => {
                waiting = false;
                me.screen = false;
                let identity = me.identity.clone();
                frame(&mut video, Source::Screen, &identity, 0, 0);
                publish(&me, &peer);
                if url == "external" && !up_front {
                    offers += 1;
                    emit(Event::LocalOffer { sdp: described(format!("offer {offers}")), restart: false, fresh: false });
                }
            }
            Command::Disconnect => return ended("client_initiated"),
        }
    }
}
