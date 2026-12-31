use rv_core::call_record::{CallRecord, Direction};
use rv_core::voice::{VideoSource, VoiceController};
use rv_teams::sdp::{self, Layout, Sending};
use rv_voice_protocol::{RemoteMember, RemoteVideo};
use std::time::Duration;
use tokio::time::{sleep, timeout};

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
        out.push_str("\r\n");
        for line in attrs.split_inclusive("\r\n") {
            let id = ["a=rtpmap:", "a=fmtp:", "a=rtcp-fb:"]
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
                .and_then(|v| v.split_once(' '))
                .map(|(id, _)| id);
            if id.is_none_or(|id| id == "*" || payloads.contains(&id)) {
                out.push_str(line);
            }
        }
    }
    out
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
        .unwrap_or_else(|_| panic!("{} did not receive {} {source:?} enabled={enabled}", self.id, other.id));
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
            VideoSource::Screen if enabled => self.voice.start_screen_share(None, None).await,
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
