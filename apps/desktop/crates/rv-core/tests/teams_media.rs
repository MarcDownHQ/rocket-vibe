use aws_lc_rs::hmac;
use rv_core::call_record::{CallRecord, Direction};
use rv_core::voice::{LOCAL_PREVIEW, VideoFrame, VideoSource, VoiceController};
use rv_teams::sdp::{self, Layout, Sending};
use rv_voice_protocol::{IceServerSpec, RemoteMember, RemoteVideo, ScreenQuality};
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::{Instant, sleep, timeout};

fn teams_audio(sdp: &str) -> String {
    let (audio, video) = sdp.split_once("m=video ").expect("video negotiated alongside audio");
    assert!(audio.contains("a=x-ssrc-range:"));
    let audio: String = audio
        .split_inclusive("\r\n")
        .filter(|line| {
            !line.starts_with("a=ssrc:") && !line.starts_with("a=msid:") && !line.contains("rtp-hdrext:sdes:mid")
        })
        .collect();
    format!("{audio}m=video {video}")
}

fn teams_video(offer: &str) -> String {
    let mut sections = offer.split("\r\nm=");
    let mut out = sections.next().unwrap().to_owned();
    for section in sections {
        out.push_str("\r\nm=");
        if !section.starts_with("video ") || section.starts_with("video 0 ") {
            out.push_str(section);
            continue;
        }
        let codec = if section.contains("a=label:applicationsharing-video") { "AV1/90000" } else { "H264/90000" };
        let payloads: Vec<_> = section
            .lines()
            .filter_map(|line| {
                let (id, name) = line.strip_prefix("a=rtpmap:")?.split_once(' ')?;
                (name == codec).then_some(id)
            })
            .collect();
        assert!(!payloads.is_empty(), "missing {codec}");
        let (media, attrs) = section.split_once("\r\n").unwrap();
        out.push_str(&media.split_whitespace().take(3).collect::<Vec<_>>().join(" "));
        out.push(' ');
        out.push_str(&payloads.join(" "));
        for line in attrs.lines() {
            let id = ["a=rtpmap:", "a=fmtp:", "a=rtcp-fb:"]
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
                .and_then(|v| v.split_once(' '))
                .map(|(id, _)| id);
            if id.is_none_or(|id| id == "*" || payloads.contains(&id)) {
                out.push_str("\r\n");
                out.push_str(line);
            }
        }
    }
    out.trim_end().to_owned() + "\r\n"
}

/// The description with its first two sections under each other's mid, as
/// Teams' web client may number them anew from one offer to the next.
fn renumbered(sdp: &str) -> String {
    let swap = |mid: &str| match mid {
        "0" => "1".to_owned(),
        "1" => "0".to_owned(),
        other => other.to_owned(),
    };
    let lines: Vec<String> = sdp
        .lines()
        .map(|line| {
            if let Some(mid) = line.strip_prefix("a=mid:") {
                format!("a=mid:{}", swap(mid))
            } else if let Some(mids) = line.strip_prefix("a=group:BUNDLE ") {
                format!("a=group:BUNDLE {}", mids.split(' ').map(swap).collect::<Vec<_>>().join(" "))
            } else {
                line.to_owned()
            }
        })
        .collect();
    lines.join("\r\n") + "\r\n"
}

struct Peer {
    id: &'static str,
    voice: VoiceController,
    layout: Layout,
    expected: Sending,
    renumbers: bool,
}

impl Peer {
    fn new(id: &'static str) -> Self {
        Self {
            id,
            voice: VoiceController::new(),
            layout: Layout::default(),
            expected: Sending::default(),
            renumbers: false,
        }
    }

    fn sending(&self) -> Sending {
        let state = self.voice.snapshot();
        Sending { camera: state.camera, screen: state.sharing }
    }

    async fn receive(&self, other: &Self) {
        let member = other.id.to_owned();
        self.voice.remote_roster(vec![RemoteMember { id: member.clone(), name: member.clone(), muted: false }]).await;
        let videos = sdp::remote_videos(&self.layout)
            .into_iter()
            .map(|(stream, label)| RemoteVideo { stream, member: member.clone(), screen: label == sdp::Label::Screen })
            .collect();
        self.voice.remote_videos(videos).await;
    }

    async fn negotiate(&mut self, other: &mut Self, local: &str) {
        let offer = teams_audio(&sdp::teams_offer(local, self.sending(), &mut self.layout));
        let mut offer = teams_video(&offer);
        if self.renumbers {
            offer = renumbered(&offer);
        }
        let remote = sdp::plain_offer(&offer, &mut other.layout).unwrap();
        let local = other.voice.answer_remote_offer(&remote).await.expect("local answer");
        let mut answer = teams_audio(&sdp::teams_answer(&local, &offer, other.sending(), &other.layout));
        if self.renumbers {
            answer = renumbered(&answer);
        }
        for sdp in [&offer, &answer].into_iter().filter(|_| !self.renumbers) {
            assert!(sdp.split_once("m=video ").unwrap().1.contains("rtp-hdrext:sdes:mid"));
        }
        let remote = sdp::plain_answer(&answer, &mut self.layout).unwrap();
        self.voice.remote_answer(&remote).await;
        tokio::join!(self.receive(other), other.receive(self));
    }

    async fn sound(&self, other: &Self, audible: bool) {
        timeout(Duration::from_secs(10), async {
            loop {
                if self
                    .voice
                    .snapshot()
                    .participants
                    .iter()
                    .any(|p| p.identity == other.id && !p.local && p.speaking == audible && (!audible || p.level > 0.0))
                {
                    return;
                }
                sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{} did not hear {} audible={audible}", self.id, other.id));
    }

    async fn video(&self, other: &Self, source: VideoSource, enabled: bool) {
        let mut previous = None;
        timeout(Duration::from_secs(12), async {
            loop {
                match self.voice.frame(other.id, source) {
                    None if !enabled => return,
                    Some(frame) if enabled => {
                        let ratio = frame.width as f32 / frame.height as f32;
                        let expected = if source == VideoSource::Camera { 4.0 / 3.0 } else { 16.0 / 9.0 };
                        assert!((ratio - expected).abs() < 0.05, "{source:?} {frame:?}");
                        let pixels = frame.pixels.as_chunks::<4>().0.iter().step_by(1013);
                        let tint: i32 = pixels.clone().map(|p| i32::from(p[0]) - i32::from(p[2])).sum();
                        let sign = if source == VideoSource::Camera { 1 } else { -1 };
                        assert!(sign * tint > 40 * pixels.len() as i32, "wrong pattern for {source:?} {frame:?}");
                        let samples: Vec<_> = pixels.map(|p| p[1]).collect();
                        if let Some((serial, ref past)) = previous {
                            if frame.serial > serial && samples != *past {
                                return;
                            }
                        } else {
                            previous = Some((frame.serial, samples));
                        }
                    }
                    _ => {}
                }
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            let shown = [VideoSource::Camera, VideoSource::Screen].map(|source| self.voice.frame(other.id, source));
            panic!(
                "{} did not receive {} {source:?} enabled={enabled}: shown {shown:?}, first {:?}",
                self.id,
                other.id,
                previous.as_ref().map(|(serial, _)| serial)
            )
        });
    }

    async fn check_video(&self, other: &Self) {
        let sending = other.expected;
        tokio::join!(
            self.video(other, VideoSource::Camera, sending.camera),
            self.video(other, VideoSource::Screen, sending.screen)
        );
    }

    async fn toggle(&mut self, other: &mut Self, source: VideoSource, enabled: bool) {
        eprintln!("{} {source:?} enabled={enabled}", self.id);
        let mut offers = self.voice.local_offers();
        match source {
            VideoSource::Camera => self.voice.set_camera(enabled).await,
            VideoSource::Screen if enabled => self.voice.start_screen_share(Some("screen:0".into()), None).await,
            VideoSource::Screen => self.voice.stop_screen_share().await,
        }
        timeout(Duration::from_secs(15), offers.changed()).await.expect("new local offer").unwrap();
        let offer = offers.borrow().clone().unwrap();
        self.negotiate(other, &offer.sdp).await;
        match source {
            VideoSource::Camera => self.expected.camera = enabled,
            VideoSource::Screen => self.expected.screen = enabled,
        }
        assert_eq!(self.sending(), self.expected);
        assert_eq!(other.sending(), other.expected);
        for (sender, receiver) in [(&*self, &*other), (&*other, &*self)] {
            sender.voice.set_microphone(false).await;
            receiver.sound(sender, false).await;
            sender.sound(receiver, true).await;
            sender.voice.set_microphone(true).await;
            receiver.sound(sender, true).await;
        }
        tokio::join!(self.check_video(other), other.check_video(self));
    }
}

async fn measured(record: &CallRecord, share: &str) {
    let sampled = async {
        while !record.text().contains(share) {
            sleep(Duration::from_millis(200)).await;
        }
    };
    timeout(Duration::from_secs(12), sampled).await.unwrap_or_else(|_| panic!("no {share:?} in {}", record.text()));
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn teams_audio_camera_and_screen_in_both_directions() {
    assert_eq!(std::env::var("RV_VOICE_FAKE_AUDIO").as_deref(), Ok("sine"));
    assert_eq!(std::env::var("RV_VOICE_FAKE_VIDEO").as_deref(), Ok("pattern"));
    let mut caller = Peer::new("caller");
    let mut callee = Peer::new("callee");
    let records = tempfile::tempdir().unwrap();
    rv_core::voice::set_log(records.path().join("voice.log"));
    let record = CallRecord::begin(Direction::Outgoing);
    caller.voice.record_next(&record);
    caller.voice.connect_external("call", caller.id, None, 0, false, vec![]).await.unwrap();
    callee.voice.connect_external_answering("call", callee.id, vec![]).await.unwrap();
    let local = caller.voice.local_offer().await.expect("initial offer");
    caller.negotiate(&mut callee, &local).await;
    tokio::join!(caller.sound(&callee, true), callee.sound(&caller, true));
    caller.toggle(&mut callee, VideoSource::Camera, true).await;
    callee.toggle(&mut caller, VideoSource::Camera, true).await;
    caller.toggle(&mut callee, VideoSource::Screen, true).await;
    caller.toggle(&mut callee, VideoSource::Screen, false).await;
    caller.toggle(&mut callee, VideoSource::Camera, false).await;
    callee.toggle(&mut caller, VideoSource::Screen, true).await;
    callee.toggle(&mut caller, VideoSource::Camera, false).await;
    callee.toggle(&mut caller, VideoSource::Screen, false).await;
    caller.toggle(&mut callee, VideoSource::Screen, true).await;
    caller.toggle(&mut callee, VideoSource::Screen, false).await;
    caller.toggle(&mut callee, VideoSource::Screen, true).await;
    measured(&record, "own share sent: ").await;
    caller.toggle(&mut callee, VideoSource::Screen, false).await;
    callee.toggle(&mut caller, VideoSource::Screen, true).await;
    measured(&record, "their share received: ").await;
    let text = record.text();
    for step in [
        " media connection: connected\n",
        " media path, here to there: host, host, udp\n",
        " microphone heard, sound heard\n",
        " own share: asked\n",
        " own share: first picture, ",
        " own share: stopped here\n",
        " their share: first picture, ",
        " their share: no more pictures\n",
    ] {
        assert!(text.contains(step), "{step:?} in {text}");
    }
    tokio::join!(caller.voice.disconnect(), callee.voice.disconnect());
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn a_side_that_renumbers_its_sections_is_still_heard_and_seen() {
    let mut teams = Peer::new("teams");
    let mut here = Peer::new("here");
    teams.voice.connect_external("call", teams.id, None, 0, false, vec![]).await.unwrap();
    here.voice.connect_external_answering("call", here.id, vec![]).await.unwrap();
    let local = teams.voice.local_offer().await.expect("initial offer");
    teams.negotiate(&mut here, &local).await;
    tokio::join!(teams.sound(&here, true), here.sound(&teams, true));
    teams.renumbers = true;
    teams.toggle(&mut here, VideoSource::Camera, true).await;
    teams.toggle(&mut here, VideoSource::Screen, true).await;
    teams.toggle(&mut here, VideoSource::Screen, false).await;
    teams.toggle(&mut here, VideoSource::Camera, false).await;
    teams.toggle(&mut here, VideoSource::Screen, true).await;
    tokio::join!(teams.voice.disconnect(), here.voice.disconnect());
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn a_local_hold_keeps_a_new_connection_silent_and_resumes_with_a_fresh_camera() {
    local_hold(false).await;
    local_hold(true).await;
}

async fn local_hold(remote_offer: bool) {
    let mut here = Peer::new("here");
    let mut peer = Peer::new("peer");
    here.voice.connect_external("call", here.id, None, 0, false, vec![]).await.unwrap();
    peer.voice.connect_external_answering("call", peer.id, vec![]).await.unwrap();
    let local = here.voice.local_offer().await.unwrap();
    here.negotiate(&mut peer, &local).await;
    here.toggle(&mut peer, VideoSource::Camera, true).await;
    here.toggle(&mut peer, VideoSource::Screen, true).await;
    let mut offers = here.voice.local_offers();
    offers.mark_unchanged();
    let pressed = tokio::time::Instant::now();
    here.voice.set_call_held(true).await.unwrap();
    assert!(here.voice.snapshot().local_hold);
    assert!(!here.voice.snapshot().sharing);
    tokio::time::sleep_until(pressed + Duration::from_millis(200)).await;
    let frames =
        || [VideoSource::Camera, VideoSource::Screen].map(|source| peer.voice.frame("here", source).map(|f| f.serial));
    let before = frames();
    sleep(Duration::from_millis(500)).await;
    assert_eq!(frames(), before, "capture must stop even while the screen offer waits");
    timeout(Duration::from_secs(3), offers.changed()).await.unwrap().unwrap();
    let offer = offers.borrow_and_update().clone().unwrap();
    here.negotiate(&mut peer, &offer.sdp).await;
    tokio::join!(peer.sound(&here, false), here.sound(&peer, false));
    assert!(!offers.has_changed().unwrap());

    (here.layout, peer.layout) = (Layout::default(), Layout::default());
    let (caller, callee) = if remote_offer { (&mut peer, &mut here) } else { (&mut here, &mut peer) };
    let local = caller.voice.new_offer().await.unwrap();
    let offer = sdp::teams_offer(&local, caller.sending(), &mut caller.layout);
    let plain = sdp::plain_offer(&offer, &mut callee.layout).unwrap();
    let answer = callee.voice.answer_fresh_offer(&plain, None).await.unwrap();
    let answer = sdp::teams_answer(&answer, &offer, callee.sending(), &callee.layout);
    caller.voice.remote_answer(&sdp::plain_answer(&answer, &mut caller.layout).unwrap()).await;
    tokio::join!(here.receive(&peer), peer.receive(&here));
    sleep(Duration::from_secs(1)).await;
    let last = peer.voice.frame("here", VideoSource::Camera).map(|f| f.serial);
    sleep(Duration::from_secs(1)).await;
    assert_eq!(peer.voice.frame("here", VideoSource::Camera).map(|f| f.serial), last);
    for voice in [&here.voice, &peer.voice] {
        assert!(voice.snapshot().participants.iter().all(|p| p.local || !p.speaking));
    }
    here.voice.set_microphone(false).await;
    offers.mark_unchanged();
    here.voice.set_call_held(false).await.unwrap();
    tokio::join!(peer.video(&here, VideoSource::Camera, true), here.sound(&peer, true));
    assert!(!here.voice.snapshot().microphone);
    assert!(!here.voice.snapshot().sharing);
    assert!(!offers.has_changed().unwrap(), "resume uses the negotiated sections");
    here.voice.set_microphone(true).await;
    peer.sound(&here, true).await;
    here.voice.set_call_held(true).await.unwrap();
    tokio::join!(peer.sound(&here, false), here.sound(&peer, false));
    here.voice.set_call_held(false).await.unwrap();
    tokio::join!(peer.video(&here, VideoSource::Camera, true), peer.sound(&here, true));
    assert!(!offers.has_changed().unwrap());
    tokio::join!(here.voice.disconnect(), peer.voice.disconnect());
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn a_share_goes_on_across_a_new_connection() {
    let mut teams = Peer::new("teams");
    let mut here = Peer::new("here");
    teams.voice.connect_external("call", teams.id, None, 0, false, vec![]).await.unwrap();
    here.voice.connect_external_answering("call", here.id, vec![]).await.unwrap();
    let local = teams.voice.local_offer().await.expect("initial offer");
    teams.negotiate(&mut here, &local).await;
    here.toggle(&mut teams, VideoSource::Screen, true).await;
    for _ in 0..2 {
        (teams.layout, here.layout) = (Layout::default(), Layout::default());
        let offer = teams.voice.new_offer().await.expect("an offer on a new connection");
        let offer = sdp::teams_offer(&offer, teams.sending(), &mut teams.layout);
        let plain = sdp::plain_offer(&offer, &mut here.layout).unwrap();
        let mut offers = here.voice.local_offers();
        offers.mark_unchanged();
        let answer = here.voice.answer_fresh_offer(&plain, None).await.expect("an answer");
        assert!(!offers.has_changed().unwrap(), "no offer before the answer");
        let answer = sdp::teams_answer(&answer, &offer, here.sending(), &here.layout);
        teams.voice.remote_answer(&sdp::plain_answer(&answer, &mut teams.layout).unwrap()).await;
        let moved = Instant::now();
        timeout(Duration::from_secs(2), offers.changed()).await.expect("the share offered again").unwrap();
        let offer = offers.borrow_and_update().clone().unwrap();
        let told = sdp::teams_offer(&offer.sdp, here.sending(), &mut here.layout.clone());
        assert!(told.contains("a=candidate:"), "{told}");
        assert!(told.split("\r\nm=").skip(1).all(|section| section.split(' ').nth(1) != Some("9")), "{told}");
        here.negotiate(&mut teams, &offer.sdp).await;
        teams.video(&here, VideoSource::Screen, true).await;
        eprintln!("the share was back after {:?}", moved.elapsed());
        assert!(moved.elapsed() < Duration::from_secs(3), "{:?}", moved.elapsed());
        tokio::join!(teams.sound(&here, true), here.sound(&teams, true));
    }
    tokio::join!(teams.voice.disconnect(), here.voice.disconnect());
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn a_shared_screen_keeps_to_what_is_asked_of_it() {
    let mut here = Peer::new("here");
    let mut server = Peer::new("server");
    here.voice.connect_external("call", here.id, None, 0, false, vec![]).await.unwrap();
    server.voice.connect_external_answering("call", server.id, vec![]).await.unwrap();
    let local = here.voice.local_offer().await.expect("initial offer");
    here.negotiate(&mut server, &local).await;
    here.toggle(&mut server, VideoSource::Screen, true).await;
    let shown = || server.voice.frame("here", VideoSource::Screen).expect("the screen");
    let until = async |what: &str, done: &dyn Fn(u32) -> bool| {
        let start = Instant::now();
        let reached = async {
            while !done(shown().width) {
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(5), reached).await.unwrap_or_else(|_| panic!("{what}: {:?}", shown()));
        eprintln!("{what} after {:?}", start.elapsed());
    };
    let full = shown().width;
    here.voice.screen_wanted(Some(920), Some(15), None, true).await;
    until("smaller", &|width| width <= 640).await;
    here.voice.screen_wanted(Some(0), None, None, false).await;
    sleep(Duration::from_secs(1)).await;
    let paused = shown().serial;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(shown().serial, paused, "nothing goes out while paused");
    assert!(here.voice.snapshot().sharing);
    here.voice.screen_wanted(None, None, None, true).await;
    until("whole again", &|width| width == full).await;
    tokio::join!(here.voice.disconnect(), server.voice.disconnect());
}

async fn share_pattern(source: &str, quality: Option<ScreenQuality>) -> (Peer, Peer) {
    let mut here = Peer::new("here");
    let mut receiver = Peer::new("receiver");
    here.voice.connect_external("call", here.id, None, 0, false, vec![]).await.unwrap();
    receiver.voice.connect_external_answering("call", receiver.id, vec![]).await.unwrap();
    let local = here.voice.local_offer().await.expect("initial offer");
    here.negotiate(&mut receiver, &local).await;
    let mut offers = here.voice.local_offers();
    offers.mark_unchanged();
    here.voice.start_screen_share(Some(source.into()), quality).await;
    timeout(Duration::from_secs(10), offers.changed()).await.unwrap().unwrap();
    let offer = offers.borrow().clone().unwrap();
    here.negotiate(&mut receiver, &offer.sdp).await;
    (here, receiver)
}

fn page_error(original: &VideoFrame, shown: &VideoFrame) -> f64 {
    if (original.width, original.height) != (shown.width, shown.height) {
        return f64::INFINITY;
    }
    let mut count = [0; 2];
    let mut error = [0; 2];
    for (&a, &b) in original.pixels.iter().zip(shown.pixels.iter()).step_by(4 * 101) {
        let ink = usize::from(a.abs_diff(original.pixels[0]) > 128);
        count[ink] += 1;
        error[ink] += u32::from(a.abs_diff(b));
    }
    assert!(count[0] > 1000 && count[1] > 1000, "missing text or background");
    let mean = |i: usize| f64::from(error[i]) / f64::from(count[i]);
    mean(0).max(mean(1))
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn shared_text_survives_page_changes_and_a_window_resize() {
    let (here, receiver) = share_pattern("window:3", None).await;
    for (height, dark) in [(1080, false), (1080, true), (800, false)] {
        let original = timeout(Duration::from_secs(7), async {
            loop {
                if let Some(frame) = here.voice.frame(LOCAL_PREVIEW, VideoSource::Screen)
                    && (frame.width, frame.height) == (1920, height)
                    && (frame.pixels[0] < 128) == dark
                {
                    return frame;
                }
                sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .expect("the page changed at the source");
        let start = Instant::now();
        let mut last = None;
        timeout(Duration::from_secs(2), async {
            loop {
                if let Some(frame) = receiver.voice.frame(here.id, VideoSource::Screen) {
                    let error = page_error(&original, &frame);
                    if error < 24.0 {
                        eprintln!("1920x{height}, pixel error {error:.1} after {:?}", start.elapsed());
                        break;
                    }
                    last = Some((frame, error));
                }
                sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("text not sharp: {last:?}"));
    }
    tokio::join!(here.voice.disconnect(), receiver.voice.disconnect());
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn a_moving_screen_reaches_the_viewer_at_full_size_and_rate() {
    let (here, receiver) = share_pattern("screen:2", None).await;
    let shown = || receiver.voice.frame(here.id, VideoSource::Screen).expect("motion");
    sleep(Duration::from_secs(3)).await;
    let first = shown();
    assert_eq!((first.width, first.height), (1920, 1080));
    sleep(Duration::from_secs(3)).await;
    let last = shown();
    assert_eq!((last.width, last.height), (1920, 1080));
    assert_ne!(first.pixels[0..1024], last.pixels[0..1024]);
    eprintln!("received {} pictures in three seconds", last.serial - first.serial);
    assert!(last.serial - first.serial >= 42, "{first:?} to {last:?}");
    tokio::join!(here.voice.disconnect(), receiver.voice.disconnect());
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn motion_at_thirty_fps_reaches_the_viewer_and_obeys_a_lower_limit() {
    let (here, receiver) = share_pattern("screen:2", Some(ScreenQuality { height: 720, fps: 30 })).await;
    let count = async || {
        sleep(Duration::from_secs(3)).await;
        let shown = || receiver.voice.frame(here.id, VideoSource::Screen).expect("motion");
        let first = shown();
        sleep(Duration::from_secs(3)).await;
        let last = shown();
        assert_eq!((last.width, last.height), (1280, 720));
        assert_ne!(first.pixels[0..1024], last.pixels[0..1024]);
        last.serial - first.serial
    };
    let motion = count().await;
    eprintln!("received {motion} pictures in three seconds at 30 fps");
    assert!(motion >= 78, "{motion} pictures in three seconds");
    here.voice.screen_wanted(None, Some(15), None, false).await;
    let limited = count().await;
    eprintln!("received {limited} pictures in three seconds with a 15 fps limit");
    assert!((36..=48).contains(&limited), "{limited} pictures in three seconds");
    tokio::join!(here.voice.disconnect(), receiver.voice.disconnect());
}

/// A TURN server that gives every allocation the relayed address 198.51.100.7,
/// after `delay`; with none it never answers.
async fn relay(delay: Option<Duration>) -> IceServerSpec {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let port = socket.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut packet = [0u8; 1500];
        while let Ok((length, from)) = socket.recv_from(&mut packet).await {
            let (Some(delay), SocketAddr::V4(from)) = (delay, from) else { continue };
            let Some(answer) = allocation(&packet[..length], from) else { continue };
            let granted = answer[1] == 0x03;
            let socket = socket.clone();
            tokio::spawn(async move {
                if granted {
                    sleep(delay).await;
                }
                let _ = socket.send_to(&answer, from).await;
            });
        }
    });
    IceServerSpec {
        urls: vec![format!("turn:127.0.0.1:{port}?transport=udp")],
        username: "user".into(),
        credential: "words".into(),
    }
}

/// The answer to a TURN Allocate request (RFC 8656): who are you first, then the
/// relayed address, signed.
fn allocation(request: &[u8], from: SocketAddrV4) -> Option<Vec<u8>> {
    /// MD5 of `user:realm:words`.
    const KEY: [u8; 16] = [228, 234, 235, 204, 104, 87, 93, 166, 147, 63, 72, 11, 211, 48, 121, 143];
    if request.len() < 20 || request[..2] != [0x00, 0x03] {
        return None;
    }
    let attribute = |kind: u8, value: &[u8]| {
        let mut out = vec![0x00, kind, 0x00, value.len() as u8];
        out.extend(value);
        out.resize(out.len().next_multiple_of(4), 0);
        out
    };
    let message = |kind: u8, attributes: &[u8], length: usize| {
        let mut out = vec![0x01, kind];
        out.extend((length as u16).to_be_bytes());
        out.extend(&request[4..20]);
        out.extend(attributes);
        out
    };
    if !request.windows(4).any(|w| w == b"user") {
        let asked =
            [attribute(0x09, b"\0\0\x04\x01Unauthorized"), attribute(0x14, b"realm"), attribute(0x15, b"nonce")]
                .concat();
        return Some(message(0x13, &asked, asked.len()));
    }
    let xored = |address: [u8; 4], port: u16| {
        let mut out = vec![0x00, 0x01];
        out.extend((port ^ 0x2112).to_be_bytes());
        out.extend(address.iter().zip([0x21, 0x12, 0xa4, 0x42]).map(|(a, cookie)| a ^ cookie));
        out
    };
    let given = [
        attribute(0x16, &xored([198, 51, 100, 7], from.port())),
        attribute(0x20, &xored(from.ip().octets(), from.port())),
        attribute(0x0d, &600u32.to_be_bytes()),
    ]
    .concat();
    let mut answer = message(0x03, &given, given.len() + 24);
    let signed = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &KEY), &answer);
    answer.extend(attribute(0x08, signed.as_ref()));
    Some(answer)
}

/// Until the engine has started and is about to offer or answer.
async fn ready(voice: &VoiceController) {
    let started = async {
        while voice.snapshot().call_video.is_none() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(20), started).await.expect("a started engine");
}

#[tokio::test]
#[ignore = "requires rv-voice with synthetic audio and video"]
async fn the_first_offer_and_answer_leave_at_once() {
    let silent = relay(None).await;
    let late = relay(Some(Duration::from_millis(500))).await;
    // Less than the five seconds gathering was given, with room for a busy machine.
    let at_most = Duration::from_millis(2500);
    for (name, servers, relayed) in
        [("no relay", vec![], false), ("a silent relay", vec![silent], false), ("a late relay", vec![late], true)]
    {
        let (caller, callee) = (VoiceController::new(), VoiceController::new());
        let check = |what: &str, sdp: &str, took: Duration| {
            eprintln!("{name}: the {what} took {took:?}");
            assert!(took <= at_most, "{name}: the {what} took {took:?}");
            assert!(sdp.contains("a=candidate:"), "{name}: {sdp}");
            assert_eq!(sdp.contains(" 198.51.100.7 "), relayed, "{name}: {sdp}");
        };
        callee.connect_external_answering("call", "callee", servers.clone()).await.unwrap();
        ready(&callee).await;
        caller.connect_external("call", "caller", None, 0, false, servers).await.unwrap();
        ready(&caller).await;
        let start = Instant::now();
        let offer = caller.local_offer().await.expect("an offer");
        check("offer", &offer, start.elapsed());
        let teams = sdp::teams_offer(&offer, Sending::default(), &mut Layout::default());
        // With a direct path to the caller, libwebrtc never asks a relay.
        let plain = sdp::plain_offer(&teams, &mut Layout::default()).unwrap();
        let plain: String = plain.split_inclusive('\n').filter(|line| !line.starts_with("a=candidate:")).collect();
        let start = Instant::now();
        let answer = callee.answer_remote_offer(&plain).await.expect("an answer");
        check("answer", &answer, start.elapsed());
        tokio::join!(caller.disconnect(), callee.disconnect());
    }
}
