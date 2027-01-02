//! A Teams call against a fake calling service and a fake sidecar: what is posted
//! when it is picked up, merged into another, transferred or taken over elsewhere.
mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use common::{FakeHttp, Request, Response, respond};
use rv_core::call_record::{self, CallRecord, Direction};
use rv_core::store::Store;
use rv_core::teams::auth::{Endpoints, Routes, TeamsAccount, Tokens};
use rv_core::teams::sync::TeamsSync;
use rv_core::teams_call::{Joining, Line, Step, join, pick_up, ring};
use rv_core::voice::{
    ConnectionState, Ended, HoldAction, HoldPhase, Share, Snapshot, TransferAction, TransferPhase, VoiceController,
};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use zeroize::Zeroizing;

const ME: &str = "8:orgid:00000000-0000-4000-8000-0000000000aa";
const BOB: &str = "8:orgid:00000000-0000-4000-8000-0000000000bb";
const CARL: &str = "8:orgid:00000000-0000-4000-8000-0000000000cc";
const HOST: &str = "https://api.flightproxy.teams.microsoft.com";
const ANSWER: &str = "v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\n\
    m=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=sendrecv\r\n";

fn body(request: &Request) -> Value {
    serde_json::from_str(&request.body).unwrap_or(Value::Null)
}

fn conversation(name: &str) -> Value {
    let link = |leaf: &str| format!("{HOST}/{name}/{leaf}");
    json!({
        "conversationController": link("conv/1/"),
        "links": {"leave": link("leave"), "unmute": link("unmute"), "updateEndpointState": link("state"),
            "addParticipant": link("add"), "notificationLinks": link("notifications")},
    })
}

fn service(request: &Request) -> Response {
    let answer = match request.path() {
        "/trap/tokens" => return respond(404, ""),
        "/api/v2/epconv" if body(request)["callInvitation"]["transferor"].is_object() => conversation("transferred"),
        "/api/v2/epconv" => conversation("placed"),
        "/merged/attach" => json!({
            "callInvitation": {"links": {"acceptance": format!("{HOST}/merged/accept")}},
            "additionalActionResponses": [{"output": conversation("merged")}],
        }),
        "/merged/accept" => json!({"callAcceptanceAcknowledgement": {"links": {
            "callLeg": format!("{HOST}/merged/leg"), "mediaRenegotiation": format!("{HOST}/merged/renegotiate")}}}),
        "/merged/refused" => return respond(404, ""),
        _ if keeping_leg(request) => {
            return respond(404, "");
        }
        _ => json!({}),
    };
    respond(200, &answer.to_string())
}

struct Call {
    teams: Arc<TeamsSync>,
    server: FakeHttp,
    voice: VoiceController,
    pushes: broadcast::Sender<(tokio::time::Instant, Value)>,
    record: CallRecord,
}

impl Call {
    async fn placed() -> Self {
        Self::with_service(service).await
    }

    async fn with_service(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Self {
        let (call, teams, line) = Self::idle(handler).await;
        ring(&teams, &call.voice, "Bob", &[BOB.into()], None, false, line).await.unwrap();
        call.asked("/api/v2/epconv", 1).await;
        call
    }

    async fn idle(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> (Self, Arc<TeamsSync>, Line) {
        let server = FakeHttp::start(handler).await;
        let account = rv_core::session::SessionInfo {
            base_url: rv_core::teams::auth::ORIGIN.into(),
            user_id: ME.into(),
            username: "Me".into(),
            auth_token: String::new(),
            native: None,
            mattermost: None,
            slack: None,
            teams: Some(TeamsAccount {
                tenant_id: "00000000-0000-4000-8000-000000000001".into(),
                refresh: Zeroizing::new("synthetic-refresh".into()),
            }),
        };
        let routes = Routes { calling: server.url.as_str().trim_end_matches('/').to_owned(), ..Routes::default() };
        let tokens = Tokens::preset_on(
            &rv_core::teams::session(&account).unwrap(),
            Endpoints::on(&routes.calling),
            routes,
            "skype-x",
            "agg-y",
        );
        let teams = Arc::new(TeamsSync::new(Arc::new(Store::in_memory().unwrap()), tokens, ME, "Me"));
        let voice =
            VoiceController::with_sidecar(PathBuf::from(env!("CARGO_BIN_EXE_fake-voice-sidecar")), vec!["sdp".into()]);
        let (pushes, line) = broadcast::channel(64);
        static RECORDS: std::sync::LazyLock<tempfile::TempDir> = std::sync::LazyLock::new(|| {
            let dir = tempfile::tempdir().unwrap();
            rv_core::voice::set_log(dir.path().join("voice.log"));
            dir
        });
        std::sync::LazyLock::force(&RECORDS);
        let record = CallRecord::begin(Direction::Outgoing);
        let line = Line {
            mri: ME.into(),
            name: "Me".into(),
            route: "https://trouter/me/".into(),
            pushes: line,
            record: record.clone(),
            attempt: voice.attempt(),
        };
        (Call { teams: teams.clone(), server, voice, pushes, record }, teams, line)
    }

    /// The socket registers anew, at `address`.
    fn moves(&self, address: &str) {
        let route = json!({"trouterUri": format!("{address}unifiedPresenceService"), "registration": "r"});
        self.teams.set_presence_route(&route);
    }

    /// How often `path` was told an address starting with `address`.
    fn told(&self, path: &str, address: &str) -> usize {
        self.server.requests().iter().filter(|r| r.path() == path && r.body.contains(address)).count()
    }

    /// The `count`th request to `path`, once there.
    async fn asked(&self, path: &str, count: usize) -> Value {
        for _ in 0..500 {
            if let Some(found) = self.server.requests().iter().filter(|r| r.path() == path).nth(count - 1) {
                return body(found);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let seen: Vec<String> = self.server.requests().iter().map(|r| r.target.clone()).collect();
        panic!("{path} never asked {count} times: {seen:?}")
    }

    fn never_asked(&self, path: &str) -> bool {
        self.server.requests().iter().all(|r| r.path() != path)
    }

    /// Pushes `body` to `callback` of the last call placed or taken.
    fn push(&self, from: &Value, callback: &str, body: Value) {
        let link = from.as_str().expect("a callback");
        let agent = link.split("/callAgent/").nth(1).expect("a call's callback");
        let mut parts = agent.splitn(3, '/');
        let (endpoint, random) = (parts.next().unwrap(), parts.next().unwrap());
        let url = format!("https://trouter/me/callAgent/{endpoint}/{random}/{callback}/");
        self.pushes.send((tokio::time::Instant::now(), json!({"url": url, "body": body}))).unwrap();
    }

    async fn pick_up(&self, from: &Value, name: &str) {
        let link = |leaf: &str| format!("{HOST}/{name}/{leaf}");
        self.push(
            from,
            "call/acceptance",
            json!({"callAcceptance": {
                "callKeepAliveInterval": 2700,
                "mediaContent": {"blob": ANSWER, "contentType": "application/sdp-ngc-0.5"},
                "links": {"acknowledgement": link("ack"), "callLeg": link("leg"), "mediaRenegotiation": link("offer")},
            }}),
        );
        self.asked(&format!("/{name}/state"), 1).await;
    }

    async fn until(&self, done: impl Fn(&Snapshot) -> bool) -> Snapshot {
        for _ in 0..500 {
            let snapshot = self.voice.snapshot();
            if done(&snapshot) {
                return snapshot;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("never so: {:?}", self.voice.snapshot())
    }
}

const HELD: &str = "v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\n\
    m=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=inactive\r\n";
const SHARING: &str = "v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\n\
    m=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=sendrecv\r\n\
    m=video 3480 UDP/TLS/RTP/SAVPF 102\r\na=label:applicationsharing-video\r\na=mid:4\r\n\
    a=rtpmap:102 H264/90000\r\na=sendonly\r\n";

/// A media server's offer: a screen's section and the data channel its requests go on.
const SERVER: &str = "v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\n\
    m=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=sendrecv\r\n\
    m=video 3480 UDP/TLS/RTP/SAVPF 102\r\na=label:applicationsharing-video\r\na=mid:4\r\n\
    a=rtpmap:102 H264/90000\r\na=sendrecv\r\na=x-source-streamid:212\r\n\
    m=x-data 3480 RTP/SAVP 127\r\na=mid:5\r\na=sendrecv\r\na=label:data\r\na=x-source-streamid:213\r\n";

impl Call {
    /// A call Bob picked up, his name known, and its pushes' callback.
    async fn with_bob() -> (Self, Value) {
        let (call, placed) = Self::unlisted(service).await;
        call.roster(&placed, json!({BOB: member("Bob", false)}));
        (call, placed)
    }

    /// A call Bob picked up, which Teams listed nobody of yet.
    async fn unlisted(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> (Self, Value) {
        let call = Self::with_service(handler).await;
        let placed = callback(&call.asked("/api/v2/epconv", 1).await);
        call.pick_up(&placed, "placed").await;
        (call, placed)
    }

    fn asks_for(&self, path: &str) -> usize {
        self.server.requests().iter().filter(|r| r.path() == path).count()
    }

    /// A hosted call joined, and its pushes' callback; `described` tells its share's address.
    async fn hosted(described: bool) -> (Self, Value) {
        let (call, teams, line) = Self::idle(service).await;
        join(&teams, &call.voice, "Team", "19:x", Joining::Channel, line).await.unwrap();
        let joined = callback(&call.asked("/api/v2/epconv", 1).await);
        call.pick_up(&joined, "placed").await;
        if described {
            call.describe(&joined);
        }
        (call, joined)
    }

    fn describe(&self, from: &Value) {
        let links = json!({"updateMediaDescriptions": format!("{HOST}/placed/describe")});
        self.push(from, "call/mediaAcknowledgement", json!({"mediaAcknowledgement": {"links": links}}));
    }

    fn roster(&self, from: &Value, participants: Value) {
        self.push(from, "conversation/rosterUpdate", json!({"participants": participants}));
    }

    fn offered(&self, from: &Value, sdp: &str, answer: &str) {
        self.push(
            from,
            "call/mediaRenegotiation",
            json!({"mediaNegotiation": {
                "mediaContent": {"blob": sdp}, "links": {"mediaAnswer": format!("{HOST}/placed/{answer}")}}}),
        );
    }

    /// This side's `count`th offer, and Bob's answer to it.
    async fn takes_offer(&self, from: &Value, count: usize) -> Value {
        self.answers_offer(from, count, ANSWER).await
    }

    async fn answers_offer(&self, from: &Value, count: usize, sdp: &str) -> Value {
        let offer = self.asked("/placed/offer", count).await;
        let content = json!({"mediaContent": {"blob": sdp}});
        self.push(from, "call/mediaAnswer", json!({"mediaAnswer": content}));
        offer
    }

    async fn shares(&self, source: &str) {
        self.voice.screens().await.unwrap();
        self.voice.start_screen_share(Some(source.into()), None).await;
    }

    async fn shared(&self, from: &Value, count: usize) {
        self.shares("window:7").await;
        self.takes_offer(from, count).await;
        self.until(|s| s.share() == Share::On).await;
    }

    async fn stays_off(&self) {
        let watched = tokio::time::Instant::now();
        while watched.elapsed() < Duration::from_secs(3) {
            assert_eq!(self.voice.snapshot().share(), Share::Off, "it started again");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

fn member(name: &str, sharing: bool) -> Value {
    let direction = if sharing { "sendonly" } else { "inactive" };
    json!({"details": {"displayName": name}, "endpoints": {name: {"call": {"mediaStreams": [
        {"type": "audio"},
        {"type": "video", "label": "applicationsharing-video", "sourceId": 9, "direction": direction}]}}}})
}

/// Whether an offer or an answer of this side's says it shares its screen.
fn says_sharing(body: &Value) -> bool {
    let modalities = body.pointer("/mediaNegotiation/callModalities");
    let modalities = modalities.or_else(|| body.pointer("/mediaAnswer/callModalities")).expect("modalities");
    modalities.as_array().unwrap().iter().any(|m| m == "ScreenSharer")
}

fn callback(placed: &Value) -> Value {
    placed["callInvitation"]["links"]["acceptance"].clone()
}

fn replacement(attach: &str) -> Value {
    json!({
        "callNotification": {"to": {"id": ME, "participantId": "kept"}, "links": {"attach": format!("{HOST}/merged/{attach}")},
            "mediaContent": {"blob": ANSWER, "mediaLegId": "LEG"}},
        "conversationInvitation": {"conversationController": format!("{HOST}/merged/conv/1/")},
    })
}

#[tokio::test]
async fn a_call_leaves_a_record_of_its_steps_that_names_nobody() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.push(&placed, "call/progress", json!({"callProgress": {"status": "ringing"}}));
    call.until(|s| s.ringing()).await;
    call.pick_up(&placed, "placed").await;
    call.voice.start_screen_share(None, None).await;
    call.push(
        &placed,
        "call/end",
        json!({"callEnd": {"code": 0, "subCode": 5001, "phrase": "Zed Quill hung up https://x.example"}}),
    );
    call.until(|s| s.ended.is_some()).await;
    let text = call.record.text();
    let mut rest = text.as_str();
    for step in [
        " relays: status=404\n",
        " candidates gathered: host/udp=1\n",
        " candidates sent: host/udp=1\n",
        " call request: ok\n",
        " progress: ringing\n",
        " picked up\n",
        " acknowledgement: ok\n",
        " call leg: ok\n",
        " own share: asked\n",
        " end: by Teams, remote_ended, code=0, sub_code=5001\n",
    ] {
        let at = rest.find(step).unwrap_or_else(|| panic!("{step:?} in its place in {text}"));
        rest = &rest[at + step.len()..];
    }
    assert_eq!(rest, "", "nothing after the end");
    assert!(text.contains(" media connection: connected\n"), "{text}");
    assert!(text.contains(" media: sent=500, received=499, lost=0, microphone heard, sound heard\n"), "{text}");
    for private in [ME, BOB, "orgid", "Bob", "Zed", "trouter", "skype-x", "203.0.113.9", "https://", HOST] {
        assert!(!text.contains(private), "{private} in {text}");
    }
    assert!(call_record::report().unwrap().contains(&text));
}

#[tokio::test]
async fn a_call_refused_or_given_up_says_so_in_its_record() {
    let (call, teams, line) = Call::idle(service).await;
    pick_up(&teams, &call.voice, "Bob", &ringing("refused"), line).await.unwrap();
    assert!(call.record.text().contains(" attach: status=404\n"));
    assert!(call.record.text().ends_with(" end: by Teams, cancelled\n"));

    let call = Call::placed().await;
    call.voice.disconnect().await;
    call.asked("/placed/leave", 1).await;
    assert!(call.record.text().contains(" end: by the user, left\n"), "{}", call.record.text());
}

/// The usual service, its answer to `path` held back.
fn slow(path: &'static str, delay: Duration) -> impl Fn(&Request) -> Response + Send + Sync + 'static {
    move |request| {
        let mut response = service(request);
        if request.path() == path {
            response.delay = delay;
        }
        response
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "requires a live logind and systemd-inhibit with JSON output"]
async fn teams_inhibits_idle_sleep_only_until_local_or_remote_hangup() {
    async fn expect_idle_lock(expected: bool) {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let output = tokio::process::Command::new("systemd-inhibit")
                    .args(["--list", "--json=short"])
                    .output()
                    .await
                    .unwrap();
                assert!(output.status.success());
                let locks: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
                let held = locks.iter().any(|lock| {
                    lock["pid"] == std::process::id() && lock["what"] == "idle" && lock["who"] == "RocketVibe"
                });
                if held == expected {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }

    expect_idle_lock(false).await;
    for local in [true, false] {
        let call = Call::with_service(slow("/placed/leave", Duration::from_secs(5))).await;
        let placed = callback(&call.asked("/api/v2/epconv", 1).await);
        call.pick_up(&placed, "placed").await;
        expect_idle_lock(true).await;
        if local {
            call.voice.disconnect().await;
            call.asked("/placed/leave", 1).await;
        } else {
            call.push(&placed, "call/end", json!({"callEnd": {"code": 0}}));
            call.until(|s| s.ended.is_some()).await;
        }
        expect_idle_lock(false).await;
    }
}

#[tokio::test]
async fn hang_up_interrupts_a_stalled_offer_and_address_change() {
    for local in [false, true] {
        let (call, placed) = Call::unlisted(|request| {
            let mut response = service(request);
            if request.path() == "/placed/offer"
                || (request.path() == "/placed/leg" && request.body.contains("trouter/moved"))
            {
                response.delay = Duration::from_secs(5);
            }
            response
        })
        .await;
        call.teams.set_socket(false);
        call.moves("https://trouter/moved/");
        call.teams.set_socket(true);
        call.asked("/placed/leg", 2).await;
        assert_eq!(call.told("/placed/leg", "trouter/moved"), 1);
        call.voice.start_screen_share(None, None).await;
        call.asked("/placed/offer", 1).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        tokio::time::timeout(Duration::from_secs(1), async {
            if local {
                call.voice.disconnect().await;
                call.asked("/placed/leave", 1).await;
            } else {
                call.push(&placed, "call/end", json!({"callEnd": {"code": 0}}));
                assert_eq!(call.until(|s| s.ended.is_some()).await.ended, Some(Ended::from_reason("remote_ended")));
            }
        })
        .await
        .expect("hang-up must not wait for signalling");
        assert_eq!(call.asks_for("/placed/leave"), usize::from(local));
    }
}

#[tokio::test]
async fn calling_requests_have_fifteen_seconds_and_lease_polls_have_forty_five() {
    for limit in [15, 45] {
        let (call, teams, _) = Call::idle(slow("/slow", Duration::from_secs(90))).await;
        let request = tokio::spawn(async move {
            let url = format!("{HOST}/slow");
            if limit == 45 {
                teams.service.calling_poll(&url, "chain").await
            } else {
                teams.service.calling_post(&url, "chain", &json!({})).await
            }
        });
        call.asked("/slow", 1).await;
        tokio::time::pause();
        let start = tokio::time::Instant::now();
        request.await.unwrap().unwrap_err();
        assert!((start.elapsed().as_secs_f64() - f64::from(limit)).abs() < 1.0);
        tokio::time::resume();
    }
}

fn renew(request: &Request) -> Response {
    match request.path() {
        "/authz" => respond(200, &json!({
            "tokens": {"skypeToken":"new","expiresIn":3600},
            "regionGtms":{"chatServiceAfd":"https://a.teams.microsoft.com","chatSvcAggAfd":"https://a.teams.microsoft.com"}
        }).to_string()),
        path if path.starts_with("/login/") => respond(200, r#"{"access_token":"renewed","expires_in":3600}"#),
        _ => service(request),
    }
}

#[tokio::test]
async fn declining_renews_skype_once_and_accepts_a_call_already_gone() {
    for status in [200, 401, 404, 410, 500] {
        let (call, teams, _) = Call::idle(move |request| match request.path() {
            "/reject" if request.headers["x-skypetoken"] == "skype-x" => respond(401, ""),
            "/reject" if request.headers["x-skypetoken"] == "new" => respond(status, "{}"),
            _ => renew(request),
        })
        .await;
        let result = teams.service.decline_call(&format!("{HOST}/reject")).await;
        assert_eq!(result.err().map(|e| e.status), matches!(status, 401 | 500).then_some(status));
        assert_eq!(call.asks_for("/reject"), 2);
        assert_eq!(call.asks_for("/authz"), 1);
    }
}

#[tokio::test]
async fn relays_and_calling_links_renew_the_calling_bearer_only_once() {
    for path in ["/trap/tokens", "/post"] {
        let (call, teams, _) =
            Call::idle(move |request| if request.path() == path { respond(401, "") } else { renew(request) }).await;
        let result = if path == "/trap/tokens" {
            teams.service.relay_tokens().await
        } else {
            teams.service.calling_post(&format!("{HOST}{path}"), "chain", &json!({})).await
        };
        assert_eq!(result.unwrap_err().status, 401);
        let requests = call.server.requests();
        let sent: Vec<_> = requests.iter().filter(|r| r.path() == path).map(|r| &r.headers["authorization"]).collect();
        assert_eq!(sent, ["Bearer calling-fixture", "Bearer renewed"]);
    }
}

fn paths(call: &Call) -> Vec<String> {
    call.server.requests().iter().map(|r| r.path().to_owned()).collect()
}

#[tokio::test]
async fn refusing_a_call_before_media_connects_keeps_the_reason_after_cleanup() {
    for (status, reason) in [(403, "not_allowed"), (404, "not_found"), (504, "timed_out"), (500, "connect_failed")] {
        let (call, teams, line) = Call::idle(move |request| match request.path() {
            "/api/v2/epconv" => respond(status, "private response"),
            _ => service(request),
        })
        .await;
        let error = ring(&teams, &call.voice, "Bob", &[BOB.into()], None, false, line).await.unwrap_err();
        assert_eq!(error.status, status);
        let snapshot = call.voice.snapshot();
        assert_eq!(snapshot.room, None);
        assert_eq!(snapshot.ended, Some(Ended::from_reason(reason)));
        assert_eq!(call.asks_for("/api/v2/epconv"), 1);
    }
}

#[tokio::test]
async fn a_late_refusal_does_not_replace_a_local_cancellation() {
    let (call, teams, line) = Call::idle(|request| match request.path() {
        "/api/v2/epconv" => Response { delay: Duration::from_millis(500), ..respond(403, "") },
        _ => service(request),
    })
    .await;
    let voice = call.voice.clone();
    let placing = tokio::spawn(async move { ring(&teams, &voice, "Bob", &[BOB.into()], None, false, line).await });
    call.asked("/api/v2/epconv", 1).await;
    call.voice.disconnect().await;
    assert_eq!(placing.await.unwrap().unwrap_err().status, 403);
    assert_eq!(call.voice.snapshot().ended, Some(Ended::Left));
}

#[test]
fn teams_keeps_the_reason_in_the_window_even_if_audio_never_connected() {
    for (reason, key) in [
        ("connection_failed", "call.end.media_failed"),
        ("connect_failed", "call.end.join_failed"),
        ("no_answer", "call.end.no_answer"),
        ("not_allowed", "call.end.not_allowed"),
        ("voice_unavailable", "call.end.unavailable_engine"),
    ] {
        let ended = Ended::from_reason(reason);
        assert_eq!(ended.explained(), (key, None));
        assert_ne!(rv_core::i18n::t(key), key);
        for connected in [false, true] {
            assert!(!ended.use_meeting_page(true, connected));
        }
    }
    let failure = Ended::from_reason("connect_failed");
    assert!(failure.use_meeting_page(false, false));
    assert!(!failure.use_meeting_page(false, true));
}

#[test]
fn retry_keeps_the_room_or_meeting_and_never_reuses_an_invitation() {
    use rv_core::teams_call::Target;
    for target in [Target::Room("chat".into()), Target::Join("meeting".into()), Target::People(vec![BOB.into()])] {
        assert_eq!(target.retry().as_ref(), Some(&target));
    }
    assert_eq!(Target::Incoming("room".into()).retry(), Some(Target::Join("room".into())));
    assert_eq!(Target::Incoming("teams-ring:123".into()).retry(), None);
    assert_eq!(Target::Join("teams-ring:123".into()).retry(), None);
}

#[tokio::test]
async fn leaving_while_the_relays_are_fetched_places_nothing() {
    let (call, teams, line) = Call::idle(slow("/trap/tokens", Duration::from_millis(700))).await;
    let voice = call.voice.clone();
    let placing = tokio::spawn(async move { ring(&teams, &voice, "Bob", &[BOB.into()], None, false, line).await });
    call.asked("/trap/tokens", 1).await;
    call.voice.disconnect().await;
    let placed = tokio::time::timeout(Duration::from_millis(400), placing).await.expect("told at once").unwrap();
    assert!(placed.is_err());
    for wait in [0, 1000] {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let snapshot = call.voice.snapshot();
        assert_eq!((snapshot.ended, snapshot.room), (Some(Ended::Left), None));
        assert_eq!(paths(&call), ["/trap/tokens"]);
    }
}

#[tokio::test]
async fn hanging_up_while_teams_answers_the_request_stops_the_ringing() {
    let (call, teams, line) = Call::idle(slow("/api/v2/epconv", Duration::from_millis(500))).await;
    let voice = call.voice.clone();
    let placing = tokio::spawn(async move { ring(&teams, &voice, "Bob", &[BOB.into()], None, false, line).await });
    call.asked("/api/v2/epconv", 1).await;
    call.voice.disconnect().await;
    placing.await.unwrap().unwrap();
    call.asked("/placed/leave", 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(paths(&call), ["/trap/tokens", "/api/v2/epconv", "/placed/leave"]);
}

fn meeting() -> Joining {
    Joining::Meeting(rv_teams::calling::MeetingJoin {
        thread: "19:meeting_x@thread.v2".into(),
        message: "0".into(),
        organizer: BOB.into(),
        tenant: "00000000-0000-4000-8000-000000000001".into(),
    })
}

#[tokio::test]
async fn leaving_while_a_meeting_is_joined_leaves_the_meeting() {
    for (held, asked) in [
        ("/api/v2/epconv", vec!["/trap/tokens", "/api/v2/epconv", "/placed/leave"]),
        ("/placed/conv/1/", vec!["/trap/tokens", "/api/v2/epconv", "/placed/conv/1/", "/placed/leave"]),
    ] {
        let (call, teams, line) = Call::idle(move |request| {
            let mut response = match request.path() {
                "/placed/conv/1/" => respond(200, &conversation("placed").to_string()),
                _ => service(request),
            };
            if request.path() == held {
                response.delay = Duration::from_millis(500);
            }
            response
        })
        .await;
        let voice = call.voice.clone();
        let joining = tokio::spawn(async move { join(&teams, &voice, "Team", "19:x", meeting(), line).await });
        call.asked(held, 1).await;
        call.voice.disconnect().await;
        let _ = joining.await.unwrap();
        call.asked("/placed/leave", 1).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(paths(&call), asked);
        assert_eq!(call.voice.snapshot().ended, Some(Ended::Left));
    }
}

#[tokio::test]
async fn leaving_while_a_ring_is_answered_accepts_nothing() {
    for held in ["/merged/attach", "/trap/tokens"] {
        let (call, teams, line) = Call::idle(slow(held, Duration::from_millis(400))).await;
        let voice = call.voice.clone();
        let answering = tokio::spawn(async move { pick_up(&teams, &voice, "Bob", &ringing("attach"), line).await });
        call.asked(held, 1).await;
        call.voice.disconnect().await;
        assert_eq!(answering.await.unwrap().unwrap_err().step, Step::Offer);
        assert_eq!(paths(&call).last().unwrap(), "/merged/leave");
        assert!(call.never_asked("/merged/accept"));
        assert_eq!(call.voice.snapshot().ended, Some(Ended::Left));
    }
}

#[tokio::test]
async fn a_merged_call_goes_on_in_the_one_replacing_it() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.pick_up(&placed, "placed").await;
    call.push(&placed, "call/replacement", replacement("attach"));
    let attach = call.asked("/merged/attach", 1).await;
    let accepted = call.asked("/merged/accept", 1).await;
    assert_eq!(accepted["callAcceptance"]["acceptedBy"]["participantId"], "kept");
    call.asked("/placed/leave", 1).await;
    call.asked("/merged/leg", 1).await;
    call.push(&placed, "call/end", json!({"callEnd": {"code": 0}}));
    let state = call.asked("/merged/state", 1).await;
    assert_eq!(state["endpointState"]["state"]["isMuted"], false);
    assert_eq!(call.voice.snapshot().ended, None, "the old call's end is not the new one's");
    call.push(&attach["attach"]["links"]["end"], "call/end", json!({"callEnd": {"code": 0}}));
    let snapshot = call.until(|s| s.ended.is_some()).await;
    assert_eq!(snapshot.ended, Some(Ended::from_reason("remote_ended")));
}

#[tokio::test]
async fn an_end_notification_at_pickup_does_not_age_into_a_hangup_during_registration() {
    let call = Call::with_service(|request| {
        let mut response = service(request);
        if request.path() == "/merged/leg" {
            response.delay = Duration::from_millis(5200);
        }
        response
    })
    .await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.pick_up(&placed, "placed").await;
    call.push(&placed, "call/replacement", replacement("attach"));
    let attach = call.asked("/merged/attach", 1).await;
    call.asked("/merged/leg", 1).await;
    let notification = json!({"body": {"evt": 116, "cp": "H4sIAAAAAAAC/6tWSs7PK0stKk4syczPc87PKynKz8lJLVKyUsooKSkottLXr9AHKdE3VKoFAPT4mPwtAAAA" }});
    assert_eq!(rv_teams::frames::conversation_over(&notification).unwrap(), "https://x/conv/1");
    call.pushes.send((tokio::time::Instant::now(), notification.clone())).unwrap();
    let incoming = &attach["attach"]["links"]["end"];
    call.push(
        incoming,
        "call/acceptance",
        json!({"callAcceptance": {"links": {
        "acknowledgement": format!("{HOST}/merged/ack")}}}),
    );
    call.asked("/merged/state", 1).await;
    call.until(|s| s.ended.is_some() || !call.never_asked("/merged/ack")).await;
    assert_eq!(call.voice.snapshot().ended, None, "a queued push arrived at pickup");
    call.pushes.send((tokio::time::Instant::now(), notification)).unwrap();
    assert_eq!(call.until(|s| s.ended.is_some()).await.ended, Some(Ended::from_reason("remote_ended")));
}

#[tokio::test]
async fn a_merge_teams_refuses_leaves_the_running_call() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.pick_up(&placed, "placed").await;
    call.push(&placed, "call/replacement", replacement("refused"));
    call.asked("/merged/refused", 1).await;
    call.voice.set_microphone(false).await;
    call.asked("/placed/state", 2).await;
    assert_eq!(call.voice.snapshot().ended, None);
    assert!(call.never_asked("/placed/leave"));
}

#[tokio::test]
async fn a_call_taken_over_on_another_device_closes_here_and_goes_on_there() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.pick_up(&placed, "placed").await;
    call.push(&placed, "call/end", json!({"code": 0, "subCode": 5027}));
    let snapshot = call.until(|s| s.ended.is_some()).await;
    assert_eq!(snapshot.ended, Some(Ended::MovedElsewhere));
    assert!(call.never_asked("/placed/leave"), "leaving would end it on the other device");
}

#[tokio::test]
async fn a_transferred_call_is_left_once_the_new_one_is_taken() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.pick_up(&placed, "placed").await;
    call.push(
        &placed,
        "call/transfer",
        json!({"callTransfer": {
        "target": {"id": CARL}, "transferor": {"authorization": "granted"},
        "links": {"transferAcceptance": format!("{HOST}/placed/transfer"),
            "transferCompletion": format!("{HOST}/placed/transferred")}}}),
    );
    call.asked("/placed/transfer", 1).await;
    let again = call.asked("/api/v2/epconv", 2).await;
    assert_eq!(again["participants"]["to"][0]["id"], CARL);
    assert!(call.never_asked("/placed/leave"), "the old call carries on while the new one rings");
    call.pick_up(&callback(&again), "transferred").await;
    let outcome = call.asked("/placed/transferred", 1).await;
    assert_eq!(outcome["transferCompletion"]["code"], 0);
    call.asked("/placed/leave", 1).await;
    assert_eq!(call.voice.snapshot().ended, None);
}

#[tokio::test]
async fn a_direct_dial_tracks_ringing_and_voicemail_and_reports_a_signalling_timeout() {
    use rv_teams::calling::Progress;
    let call = Call::placed().await;
    let request = call.asked("/api/v2/epconv", 1).await;
    let placed = callback(&request);
    assert!(request["groupChat"].is_null());
    assert_eq!(request["conversationRequest"]["suppressDialout"], false);
    let recipients = request["participants"]["to"].as_array().unwrap();
    assert_eq!(recipients.len(), 1);
    assert_eq!(recipients[0]["id"], BOB);
    assert_eq!(call.voice.snapshot().call_progress, None);
    call.push(&placed, "call/progress", json!({"callProgress": {"status": "ringing"}}));
    call.until(|s| s.call_progress == Some(Progress::Ringing)).await;
    call.push(
        &placed,
        "call/progress",
        json!({"callProgress": {"status": "forwarded",
        "forwardingDestinationType": "voicemail"}}),
    );
    call.until(|s| s.call_progress == Some(Progress::Voicemail)).await;
    call.pick_up(&placed, "placed").await;
    assert_eq!(call.voice.snapshot().call_progress, Some(Progress::Voicemail));
    call.push(&placed, "call/end", json!({"callEnd": {"code": 408, "subCode": 10056}}));
    let end = call.until(|s| s.ended.is_some()).await.ended.unwrap();
    assert_eq!(end.explained().0, "call.end.server");
    assert!(!end.is_join_failure());
}

#[tokio::test]
async fn a_call_nobody_took_says_why_and_never_opens_teams() {
    let mut keys = Vec::new();
    for (code, sub_code) in [(603, 0), (486, 0), (408, 0), (480, 0), (403, 0), (404, 0), (450, 0), (799, 12)] {
        let call = Call::placed().await;
        let placed = callback(&call.asked("/api/v2/epconv", 1).await);
        call.push(&placed, "call/progress", json!({"callProgress": {"status": "ringing"}}));
        call.push(&placed, "call/end", json!({"callEnd": {"code": code, "subCode": sub_code}}));
        let end = call.until(|s| s.ended.is_some()).await.ended.unwrap();
        assert!(!end.is_join_failure(), "{code}");
        let (key, codes) = end.explained();
        assert_eq!(codes, (code == 799).then_some("799/12"));
        assert_ne!(rv_core::i18n::t(key), key, "{key} has words");
        keys.push(key);
    }
    assert_eq!(keys[..3], ["call.end.declined", "call.end.busy", "call.end.no_answer"]);
    let told: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!(told.len(), keys.len(), "each its own words: {keys:?}");
}

fn ringing(attach: &str) -> rv_teams::frames::Answering {
    rv_teams::frames::answering(&replacement(attach)).expect("a ring to answer")
}

#[tokio::test]
async fn a_second_call_yields_the_microphone_only_after_attach_and_cannot_replace_a_newer_call() {
    let calls = Arc::new(rv_core::voice::TeamsCalls::default());
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("microphone");
    std::fs::File::create(&mic).unwrap();
    let new_voice = || {
        VoiceController::with_sidecar(
            PathBuf::from(env!("CARGO_BIN_EXE_fake-voice-sidecar")),
            vec!["sdp".into(), mic.to_string_lossy().into_owned()],
        )
    };
    let (mut first, teams, line) = Call::idle(service).await;
    first.voice = calls.prepare(&new_voice(), None);
    ring(&teams, &first.voice, "Bob", &[BOB.into()], None, false, line).await.unwrap();
    let placed = callback(&first.asked("/api/v2/epconv", 1).await);
    first.pick_up(&placed, "placed").await;
    first.until(|s| s.state == ConnectionState::Connected).await;
    let replace = calls.active().unwrap();
    for enabled in [false, true] {
        first.voice.set_microphone(enabled).await;
        let (_refused, teams, line) = Call::idle(service).await;
        let voice = calls.prepare(&new_voice(), Some(replace.clone()));
        pick_up(&teams, &voice, "Ada", &ringing("refused"), line).await.unwrap();
        assert_eq!(first.voice.snapshot().microphone, enabled);
        assert_eq!(first.voice.snapshot().state, ConnectionState::Connected);
        assert!(first.never_asked("/placed/leave"));
    }
    let (mut second, teams, line) = Call::idle(slow("/merged/attach", Duration::from_millis(400))).await;
    second.voice = calls.prepare(&new_voice(), Some(replace.clone()));
    let voice = second.voice.clone();
    let answering = tokio::spawn(async move { pick_up(&teams, &voice, "Ada", &ringing("attach"), line).await });
    second.asked("/merged/attach", 1).await;
    assert_eq!(first.voice.snapshot().state, ConnectionState::Connected);
    assert!(first.never_asked("/placed/leave"));
    answering.await.unwrap().unwrap();
    second.asked("/merged/accept", 1).await;
    first.asked("/placed/leave", 1).await;
    assert_eq!(first.voice.snapshot().ended, Some(Ended::Left));
    second.until(|s| s.state == ConnectionState::Connected).await;
    let (stale, teams, line) = Call::idle(service).await;
    let voice = calls.prepare(&new_voice(), Some(replace));
    assert!(pick_up(&teams, &voice, "Eve", &ringing("attach"), line).await.is_err());
    assert!(stale.never_asked("/merged/accept"));
    assert_eq!(second.voice.snapshot().state, ConnectionState::Connected);
    assert_eq!(first.asks_for("/placed/leave"), 1);
    second.voice.disconnect().await;
    second.asked("/merged/leave", 1).await;
    assert!(calls.active().is_none());
}

#[tokio::test]
async fn answering_a_caller_who_just_gave_up_says_so_and_rings_nobody() {
    let (call, teams, line) = Call::idle(service).await;
    pick_up(&teams, &call.voice, "Bob", &ringing("refused"), line).await.unwrap();
    let snapshot = call.voice.snapshot();
    let end = snapshot.ended.unwrap();
    assert_eq!((end.explained().0, end.is_join_failure()), ("call.end.cancelled", false));
    assert_eq!(snapshot.room, None);
    let asked: Vec<String> = call.server.requests().iter().map(|r| r.path().to_owned()).collect();
    assert_eq!(asked, ["/merged/refused"]);
}

#[tokio::test]
async fn a_ring_teams_fails_to_attach_can_be_answered_again() {
    let (call, teams, line) = Call::idle(|_| respond(500, "")).await;
    let refused = pick_up(&teams, &call.voice, "Bob", &ringing("attach"), line).await.unwrap_err();
    assert_eq!((refused.step, refused.error.status), (Step::Attach, 500));
    assert_eq!(call.voice.snapshot().ended, None);
}

#[tokio::test]
async fn a_client_ready_before_its_person_picks_up_leaves_the_call_ringing() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.push(&placed, "call/progress", json!({"callProgress": {"status": "ringing"}}));
    call.push(
        &placed,
        "call/mediaAnswer",
        json!({"mediaAnswer": {"mediaContent": {"blob": ANSWER},
        "links": {"mediaAcknowledgement": format!("{HOST}/placed/early")}}}),
    );
    call.asked("/placed/early", 1).await;
    assert!(call.voice.snapshot().ringing());
    assert!(call.never_asked("/placed/state"));
    call.push(
        &placed,
        "call/acceptance",
        json!({"callAcceptance": {"links": {
        "acknowledgement": format!("{HOST}/placed/ack"), "callLeg": format!("{HOST}/placed/leg")}}}),
    );
    call.asked("/placed/ack", 1).await;
    call.asked("/placed/state", 1).await;
    assert_eq!(call.voice.snapshot().call_progress, None);
    assert_eq!(call.voice.snapshot().ended, None);
}

#[tokio::test]
async fn an_organizer_muting_this_side_shows_and_unmuting_asks() {
    let call = Call::placed().await;
    let first = call.asked("/api/v2/epconv", 1).await;
    let placed = callback(&first);
    let endpoint = first["participants"]["from"]["endpointId"].as_str().unwrap().to_owned();
    call.pick_up(&placed, "placed").await;
    let entry = json!({"call": {"mediaStreams": [{"type": "audio", "serverMuted": true}]}});
    call.push(&placed, "conversation/rosterUpdate", json!({"participants": {
        ME: {"endpoints": {endpoint: entry}},
        BOB: {"details": {"displayName": "Bob"}, "endpoints": {"b": {"call": {}, "endpointState": {"state": {"isMuted": true}}}}}}}));
    call.until(|s| !s.microphone).await;
    let mut told = 1;
    while call.asked("/placed/state", told).await["endpointState"]["state"]["isMuted"] != true {
        told += 1;
    }
    call.voice.set_microphone(true).await;
    assert_eq!(call.asked("/placed/unmute", 1).await["mediaTypes"], json!(["audio"]));
}

fn keeping_leg(request: &Request) -> bool {
    request.path() == "/placed/leg" && body(request)["callParticipantUpdate"] == json!({})
}

#[tokio::test]
async fn the_lease_outlasts_an_outage_and_falls_back_when_the_next_address_expires() {
    for failures in [2, 10] {
        let polls = AtomicUsize::new(0);
        let (call, _) = Call::unlisted(move |request| match request.path() {
            "/api/v2/epconv" => {
                let mut created = conversation("placed");
                created["links"]["subscribe"] = json!(format!("{HOST}/first"));
                respond(200, &created.to_string())
            }
            "/first" => match polls.fetch_add(1, Ordering::SeqCst) {
                n if n < failures => respond(503, ""),
                n if n == failures => respond(200, &json!({"nextSubscribeUrl": format!("{HOST}/next")}).to_string()),
                _ => respond(503, ""),
            },
            "/next" => respond(404, ""),
            _ => service(request),
        })
        .await;
        call.asked("/first", 1).await;
        tokio::time::pause();
        let start = tokio::time::Instant::now();
        for n in 1..=failures {
            let since = tokio::time::Instant::now();
            call.asked("/first", n + 1).await;
            let gap = since.elapsed().as_secs_f32();
            let expected = [1., 2., 4., 5.][(n - 1).min(3)];
            assert!((gap - expected).abs() < 0.5, "attempt {n} after {gap}s");
        }
        call.asked("/next", 1).await;
        let since = tokio::time::Instant::now();
        call.asked("/first", failures + 2).await;
        assert!(since.elapsed() < Duration::from_secs(2));
        assert!(start.elapsed() < Duration::from_secs(60));
        assert_eq!(call.voice.snapshot().ended, None);
        tokio::time::resume();
        call.voice.disconnect().await;
    }
}

#[tokio::test]
async fn a_missing_leg_ends_the_call_without_a_push_and_stops_its_lease() {
    for status in [404, 410] {
        let (call, _) = Call::unlisted(move |request| match request.path() {
            "/api/v2/epconv" => {
                let mut created = conversation("placed");
                created["links"]["subscribe"] = json!(format!("{HOST}/poll"));
                respond(200, &created.to_string())
            }
            "/poll" => respond(503, ""),
            _ if keeping_leg(request) => respond(status, ""),
            _ => service(request),
        })
        .await;
        tokio::time::pause();
        tokio::time::sleep(Duration::from_secs(60)).await;
        call.asked("/placed/leg", 2).await;
        let since = tokio::time::Instant::now();
        assert_eq!(call.until(|s| s.ended.is_some()).await.ended, Some(Ended::from_reason("remote_ended")));
        assert!(since.elapsed() < Duration::from_secs(5));
        let stopped = call.asks_for("/poll");
        assert!(stopped > 6);
        tokio::time::sleep(Duration::from_secs(70)).await;
        assert_eq!(call.asks_for("/poll"), stopped);
        assert_eq!(call.asks_for("/placed/leg"), 2);
        assert!(call.never_asked("/placed/leave"));
        tokio::time::resume();
    }
}

#[tokio::test]
async fn reconnecting_checks_the_leg_immediately_even_if_notification_links_stall() {
    for address in ["https://trouter/me/", "https://trouter/moved/"] {
        let (call, _) = Call::unlisted(|request| match request.path() {
            "/placed/notifications" => Response { delay: Duration::from_secs(15), ..respond(200, "{}") },
            "/placed/leg" if request.body.contains("https://trouter/moved/") => respond(410, ""),
            _ => service(request),
        })
        .await;
        call.teams.set_socket(false);
        call.moves(address);
        let since = tokio::time::Instant::now();
        call.teams.set_socket(true);
        assert_eq!(call.until(|s| s.ended.is_some()).await.ended, Some(Ended::from_reason("remote_ended")));
        assert!(since.elapsed() < Duration::from_secs(5));
    }
}

#[tokio::test]
async fn a_late_refusal_cannot_end_a_replacement_leg() {
    for address in [Some("https://trouter/me/"), Some("https://trouter/moved/"), None] {
        let (call, placed) = Call::unlisted(|request| {
            if keeping_leg(request)
                || request.path() == "/intermediate/leg"
                || (request.path() == "/placed/leg" && request.body.contains("https://trouter/moved/"))
            {
                return Response { delay: Duration::from_secs(1), ..respond(410, "") };
            }
            service(request)
        })
        .await;
        let replace = |name| {
            call.push(
                &placed,
                "call/mediaAcknowledgement",
                json!({"mediaAcknowledgement": {}, "links": {"callLeg": format!("{HOST}/{name}/leg")}}),
            )
        };
        if let Some(address) = address {
            call.teams.set_socket(false);
            call.moves(address);
            call.teams.set_socket(true);
            call.asked("/placed/leg", 2).await;
        } else {
            replace("intermediate");
            call.asked("/intermediate/leg", 1).await;
        }
        replace("next");
        call.asked("/next/leg", 1).await;
        tokio::time::pause();
        tokio::time::sleep(Duration::from_secs(61)).await;
        call.asked("/next/leg", 2).await;
        assert_eq!(call.voice.snapshot().ended, None);
        tokio::time::resume();
        call.voice.disconnect().await;
    }
}

#[tokio::test]
async fn keep_alive_retries_transient_failures_then_resumes_its_normal_period() {
    let count = AtomicUsize::new(0);
    let (call, _) = Call::unlisted(move |request| {
        if !keeping_leg(request) {
            return service(request);
        }
        match count.fetch_add(1, Ordering::SeqCst) {
            0 => respond(503, ""),
            1 => Response { drop: true, ..Response::default() },
            _ => respond(200, "{}"),
        }
    })
    .await;
    tokio::time::pause();
    for (index, gap) in [60, 2, 5, 60].into_iter().enumerate() {
        tokio::time::sleep(Duration::from_secs(gap - 1)).await;
        assert_eq!(call.asks_for("/placed/leg"), index + 1);
        let since = tokio::time::Instant::now();
        call.asked("/placed/leg", index + 2).await;
        assert!(since.elapsed() < Duration::from_secs(2));
    }
    assert_eq!(call.voice.snapshot().ended, None);
}

#[tokio::test]
async fn an_endpoint_the_roster_drops_ends_only_when_its_leg_is_gone() {
    let call = Call::placed().await;
    let first = call.asked("/api/v2/epconv", 1).await;
    let placed = callback(&first);
    let endpoint = first["participants"]["from"]["endpointId"].as_str().unwrap().to_owned();
    call.pick_up(&placed, "placed").await;
    let roster = |id: &str| json!({"participants": {ME: {"endpoints": {id: {"call": {}}}}}});
    call.push(&placed, "conversation/rosterUpdate", roster(&endpoint));
    call.push(&placed, "conversation/rosterUpdate", roster("another-device"));
    let snapshot = call.until(|s| s.ended.is_some()).await;
    assert_eq!(snapshot.ended, Some(Ended::MovedElsewhere));
}

#[tokio::test]
async fn sharing_is_said_once_a_picture_was_captured_and_teams_took_it() {
    let (call, placed) = Call::with_bob().await;
    call.shares("screen:closed").await;
    let snapshot = call.until(|s| s.error.is_some()).await;
    assert_eq!((snapshot.share(), snapshot.share_notice()), (Share::Off, None), "a picker closed says nothing");

    call.shares("screen:waiting").await;
    let starting = call.voice.snapshot();
    assert_eq!(starting.share(), Share::Starting);
    assert!(starting.share_label().is_some() && starting.share_notice().is_none());
    call.offered(&placed, ANSWER, "answer");
    assert!(!says_sharing(&call.asked("/placed/answer", 1).await), "nothing is captured yet");
    assert!(call.never_asked("/placed/offer"));
    // The picture.
    call.voice.screens().await.unwrap();
    assert!(says_sharing(&call.asked("/placed/offer", 1).await));
    assert_eq!(call.voice.snapshot().share(), Share::Starting, "Teams has not answered");
    call.takes_offer(&placed, 1).await;
    call.until(|s| s.share() == Share::On).await;
    assert!(call.record.text().contains(" own share: accepted by Teams\n"));
    call.voice.stop_screen_share().await;
    assert_eq!(call.voice.snapshot().share_label(), None);
    call.takes_offer(&placed, 2).await;

    call.shares("window:7").await;
    call.takes_offer(&placed, 3).await;
    let snapshot = call.until(|s| s.share() == Share::On).await;
    assert!(snapshot.share_label().unwrap().contains("Editor"), "the window is named");
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn computer_sound_needs_consent_on_each_accepted_share() {
    let (call, placed) = Call::with_bob().await;
    let mut heard = call.voice.data();
    call.shares("screen:0").await;
    call.voice.toggle_screen_sound();
    assert!(!call.voice.snapshot().screen_sound);
    call.takes_offer(&placed, 1).await;
    call.until(|s| s.share() == Share::On).await;
    assert!(!call.voice.snapshot().screen_sound);
    assert!(heard.try_recv().is_err());
    call.voice.toggle_screen_sound();
    let next = async |heard: &mut broadcast::Receiver<Vec<u8>>| {
        tokio::time::timeout(Duration::from_secs(3), heard.recv()).await.unwrap().unwrap()
    };
    assert_eq!(next(&mut heard).await, b"sound true");
    let sharing = call.voice.snapshot().screen_sound_action().unwrap();
    call.voice.set_microphone(false).await;
    assert_ne!(call.voice.snapshot().screen_sound_action(), Some(sharing));
    call.voice.set_microphone(true).await;
    assert_eq!(call.voice.snapshot().screen_sound_action(), Some(sharing));
    call.voice.stop_screen_share().await;
    assert_eq!(next(&mut heard).await, b"sound false");
    assert_eq!(call.voice.snapshot().screen_sound_action(), None);
    call.takes_offer(&placed, 2).await;
    call.shared(&placed, 3).await;
    assert!(!call.voice.snapshot().screen_sound);
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn a_hold_ends_the_share_which_only_a_second_press_starts_again() {
    let (call, placed) = Call::with_bob().await;
    call.shared(&placed, 1).await;
    call.offered(&placed, HELD, "held");
    assert!(!says_sharing(&call.asked("/placed/held", 1).await));
    let snapshot = call.voice.snapshot();
    assert_eq!((snapshot.share(), snapshot.share_refusal()), (Share::Off, Some("voice_share.held")));
    assert!(snapshot.progress_label().unwrap().contains("Bob"));
    call.takes_offer(&placed, 2).await;
    call.offered(&placed, ANSWER, "resumed");
    assert!(!says_sharing(&call.asked("/placed/resumed", 1).await));
    assert!(call.voice.snapshot().remote_hold.is_none());
    call.stays_off().await;
    assert!(!call.voice.snapshot().local().unwrap().screen, "nothing is captured");
    call.shared(&placed, 3).await;
    assert_eq!(call.voice.snapshot().share_notice(), None);
}

fn hold_service(request: &Request) -> Response {
    match request.path() {
        "/placed/hold" | "/moved/hold" => {
            let accepted = json!({"holdResponse": {"links": {"resume": format!("{HOST}/placed/resume")}}});
            respond(200, &accepted.to_string())
        }
        _ => service(request),
    }
}

impl Call {
    fn hold_link(&self, from: &Value, leg: &str) {
        let links = json!({"hold": format!("{HOST}/{leg}/hold")});
        self.push(from, "call/mediaAcknowledgement", json!({"mediaAcknowledgement": {"links": links}}));
    }

    async fn phase(&self, phase: HoldPhase) -> Snapshot {
        self.until(|s| s.call_hold.is_some_and(|hold| hold.phase == phase)).await
    }

    async fn hold(&self, placed: &Value) {
        self.hold_link(placed, "placed");
        assert!(self.phase(HoldPhase::Live).await.call_hold.unwrap().can_hold);
        self.voice.hold_action(HoldAction::Hold);
    }
}

impl Call {
    async fn transfer_phase(&self, phase: TransferPhase) -> Snapshot {
        self.until(|s| s.call_transfer.as_ref().is_some_and(|t| t.phase == phase)).await
    }

    async fn offer_transfer(&self, from: &Value) {
        self.hold_link(from, "placed");
        self.phase(HoldPhase::Live).await;
        assert!(self.voice.snapshot().call_transfer.is_none());
        let links = json!({"transfer": format!("{HOST}/placed/transfer")});
        self.push(from, "call/mediaAcknowledgement", json!({"mediaAcknowledgement": {"links": links}}));
        let live = self.transfer_phase(TransferPhase::Available).await;
        assert!(live.transfer_button().is_some());
        assert_eq!(live.transfer_peer(), None);
        assert_eq!(live.call_transfer.unwrap().peer, BOB);
        self.voice.transfer_action(TransferAction::Choose);
    }

    fn send_to(&self, target: &str) {
        self.voice.transfer_action(TransferAction::Send { target: target.to_owned(), name: "Carl".to_owned() });
    }

    async fn transfer(&self, from: &Value) -> Value {
        self.offer_transfer(from).await;
        let picker = self.transfer_phase(TransferPhase::Choosing).await;
        assert!(picker.local_hold && picker.can_cancel_transfer());
        assert_eq!(picker.transfer_peer(), Some(BOB));
        self.voice.confirm_transfer(BOB, CARL.into(), "Carl".into());
        self.voice.confirm_transfer(BOB, CARL.into(), "Carl".into());
        let post = self.asked("/placed/transfer", 1).await;
        assert_eq!(post["callTransfer"]["target"]["id"], CARL);
        let waiting = self.transfer_phase(TransferPhase::Waiting).await;
        assert!(waiting.hold_button(HoldAction::Resume).is_none());
        assert_eq!(waiting.transfer_peer(), None);
        assert!(!waiting.can_cancel_transfer());
        assert!(waiting.transfer_label().unwrap().contains("Carl"));
        post["callTransfer"]["links"]["transferAcceptance"].clone()
    }

    fn accept_transfer(&self, callback: &Value) {
        self.push(callback, "call/transferAcceptance", json!({"transferAcceptance": {}}));
    }

    fn complete_transfer(&self, callback: &Value, code: Value) {
        self.push(callback, "call/transferCompletion", json!({"transferCompletion": {"code": code}}));
    }
}

#[tokio::test]
async fn blind_transfer_needs_a_successful_hold_and_cancelling_stays_silent() {
    let (call, placed) = Call::unlisted(service).await;
    call.offer_transfer(&placed).await;
    assert!(call.phase(HoldPhase::HoldFailed).await.local_hold);
    call.send_to(CARL);
    assert!(call.never_asked("/placed/transfer"));
    call.voice.disconnect().await;

    let (call, placed) = Call::unlisted(hold_service).await;
    call.offer_transfer(&placed).await;
    call.transfer_phase(TransferPhase::Choosing).await;
    call.voice.transfer_action(TransferAction::Cancel);
    assert!(call.transfer_phase(TransferPhase::Available).await.local_hold);
    call.send_to(CARL);
    call.voice.transfer_action(TransferAction::Choose);
    call.transfer_phase(TransferPhase::Choosing).await;
    call.voice.confirm_transfer("8:orgid:stale", CARL.into(), "Carl".into());
    for target in [ME, BOB, "4:+15550111", "28:bot", ""] {
        call.send_to(target);
    }
    call.voice.transfer_action(TransferAction::Cancel);
    call.transfer_phase(TransferPhase::Available).await;
    assert_eq!(call.asks_for("/placed/hold"), 1);
    assert!(call.never_asked("/placed/transfer"));
    assert!(call.never_asked("/placed/resume"));
    call.voice.disconnect().await;
}

#[tokio::test]
async fn blind_transfer_leaves_once_on_completion_and_keeps_the_outcome() {
    let (call, placed) = Call::unlisted(hold_service).await;
    let callback = call.transfer(&placed).await;
    call.accept_transfer(&callback);
    let status = call.transfer_phase(TransferPhase::Calling).await;
    assert!(status.local_hold);
    call.voice.hold_action(HoldAction::Resume);
    assert!(call.never_asked("/placed/leave"));
    call.complete_transfer(&callback, json!(0));
    let done = call.until(|s| s.ended.is_some()).await;
    assert_eq!(done.ended, Some(Ended::from_reason("transferred")));
    assert!(done.transfer_label().unwrap().contains("Carl"));
    assert_ne!(done.transfer_label(), status.transfer_label());
    assert!(done.transfer_button().is_none());
    let transfer = done.call_transfer.unwrap();
    assert_eq!(transfer.phase, TransferPhase::Transferred);
    assert_eq!(transfer.target_name.as_deref(), Some("Carl"));
    call.asked("/placed/leave", 1).await;
    assert_eq!(call.asks_for("/placed/transfer"), 1);
    assert_eq!(call.asks_for("/placed/leave"), 1);
    assert!(call.never_asked("/placed/resume"));
}

#[tokio::test]
async fn blind_transfer_refusal_allows_retry_and_old_callbacks_cannot_complete_it() {
    let tries = AtomicUsize::new(0);
    let (call, placed) = Call::unlisted(move |request| match request.path() {
        "/placed/transfer" if tries.fetch_add(1, Ordering::SeqCst) == 0 => respond(403, ""),
        _ => hold_service(request),
    })
    .await;
    call.offer_transfer(&placed).await;
    call.transfer_phase(TransferPhase::Choosing).await;
    call.send_to(CARL);
    let failed = call.transfer_phase(TransferPhase::Failed).await;
    assert!(failed.local_hold && failed.transfer_button().is_some());
    assert!(failed.hold_button(HoldAction::Resume).is_some());
    assert!(failed.transfer_label().unwrap().contains("Carl"));
    let first = call.asked("/placed/transfer", 1).await;
    call.send_to(CARL);
    let second = call.asked("/placed/transfer", 2).await;
    call.complete_transfer(&first["callTransfer"]["links"]["transferCompletion"], json!(0));
    let second = &second["callTransfer"]["links"]["transferCompletion"];
    call.accept_transfer(second);
    call.transfer_phase(TransferPhase::Calling).await;
    call.complete_transfer(second, json!("0"));
    assert!(call.transfer_phase(TransferPhase::Failed).await.local_hold);
    assert!(call.never_asked("/placed/leave"));
    call.voice.hold_action(HoldAction::Resume);
    assert!(!call.phase(HoldPhase::Live).await.local_hold);
    call.voice.disconnect().await;
}

#[tokio::test]
async fn blind_transfer_treats_peer_departure_as_success_only_after_acceptance() {
    for accepted in [false, true] {
        let (call, placed) = Call::unlisted(hold_service).await;
        let callback = call.transfer(&placed).await;
        if accepted {
            call.accept_transfer(&callback);
        }
        call.push(&placed, "call/end", json!({"callEnd": {"code": 0}}));
        if !accepted {
            call.accept_transfer(&callback);
        }
        let done = call.until(|s| s.ended.is_some()).await;
        if accepted {
            assert_eq!(done.call_transfer.unwrap().phase, TransferPhase::Transferred);
            call.asked("/placed/leave", 1).await;
        } else {
            assert!(done.call_transfer.is_none());
            assert_eq!(done.ended, Some(Ended::from_reason("remote_ended")));
        }
    }
}

#[tokio::test]
async fn blind_transfer_times_out_held_before_acceptance_and_unknown_after() {
    let (call, placed) = Call::unlisted(hold_service).await;
    call.transfer(&placed).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    assert!(call.transfer_phase(TransferPhase::Failed).await.local_hold);
    assert!(call.never_asked("/placed/leave"));
    call.send_to(CARL);
    let post = call.asked("/placed/transfer", 2).await;
    call.accept_transfer(&post["callTransfer"]["links"]["transferAcceptance"]);
    call.transfer_phase(TransferPhase::Calling).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    let done = call.until(|s| s.ended.is_some()).await;
    assert!(done.transfer_label().unwrap().contains("Carl"));
    assert!(done.transfer_button().is_none());
    assert_eq!(done.call_transfer.unwrap().phase, TransferPhase::Unknown);
    assert_eq!(done.ended, Some(Ended::from_reason("transfer_unknown")));
    call.asked("/placed/leave", 1).await;
}

#[tokio::test]
async fn blind_transfer_allows_leave_while_the_request_is_in_flight() {
    let (call, placed) = Call::unlisted(|request| {
        let mut response = hold_service(request);
        if request.path() == "/placed/transfer" {
            response.delay = Duration::from_secs(5);
        }
        response
    })
    .await;
    call.transfer(&placed).await;
    call.voice.disconnect().await;
    tokio::time::timeout(Duration::from_secs(1), call.asked("/placed/leave", 1)).await.unwrap();
    assert!(call.voice.snapshot().call_transfer.is_none());
}

#[tokio::test]
async fn local_hold_needs_a_connected_pair_with_a_hold_link() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.hold_link(&placed, "placed");
    call.roster(&placed, json!({BOB: member("Bob", false)}));
    let ringing = call.until(|s| s.participants.iter().any(|p| p.identity == BOB)).await;
    assert!(ringing.call_hold.is_none());
    call.pick_up(&placed, "placed").await;
    call.phase(HoldPhase::Live).await;
    call.roster(&placed, json!({BOB: member("Bob", false), CARL: member("Carl", false)}));
    call.until(|s| s.call_hold.is_none()).await;
    call.voice.disconnect().await;

    let (call, joined) = Call::hosted(false).await;
    call.hold_link(&joined, "placed");
    call.roster(&joined, json!({BOB: member("Bob", false)}));
    let meeting = call.until(|s| s.participants.iter().any(|p| p.identity == BOB)).await;
    assert!(meeting.call_hold.is_none());
    call.voice.disconnect().await;
}

#[tokio::test]
async fn local_hold_stops_sharing_before_using_the_latest_leg_and_only_resumes_once() {
    let (call, placed) = Call::unlisted(|request| {
        let mut response = hold_service(request);
        if request.path() == "/moved/hold" {
            response.delay = Duration::from_secs(1);
        }
        response
    })
    .await;
    call.shared(&placed, 1).await;
    assert!(call.voice.snapshot().call_hold.is_none());
    call.hold(&placed).await;
    let stop = call.asked("/placed/offer", 2).await;
    assert!(!says_sharing(&stop));
    assert!(call.never_asked("/placed/hold"));
    let quiet = call.phase(HoldPhase::Holding).await;
    assert!(quiet.local_hold && quiet.call_hold.unwrap().share_ended);
    assert_eq!(quiet.share(), Share::Off);
    call.hold_link(&placed, "moved");
    call.takes_offer(&placed, 2).await;
    let hold = call.asked("/moved/hold", 1).await;
    assert_eq!(hold["hold"]["holdType"], "musicOnHold");
    call.voice.hold_action(HoldAction::Hold);
    call.voice.hold_action(HoldAction::Resume);
    call.voice.hold_action(HoldAction::Resume);
    call.offered(&placed, ANSWER, "during-hold");
    assert!(!says_sharing(&call.asked("/placed/during-hold", 1).await));
    assert!(call.never_asked("/placed/resume"));
    call.voice.set_microphone(false).await;
    call.asked("/placed/resume", 1).await;
    let live = call.phase(HoldPhase::Live).await;
    assert!(!live.local_hold && !live.microphone && !live.sharing);
    assert_eq!(live.share_refusal(), Some("call.hold_share_stopped"));
    assert!(live.hold_button(HoldAction::Hold).is_some());
    assert!(live.hold_button(HoldAction::Resume).is_none());
    assert!(call.never_asked("/placed/hold"));
    assert_eq!(call.asks_for("/moved/hold"), 1);
    assert_eq!(call.asks_for("/placed/resume"), 1);
    call.voice.disconnect().await;
}

#[tokio::test]
async fn local_hold_silences_during_a_stalled_offer_and_does_not_hold_up_hangup() {
    let (call, placed) = Call::unlisted(|request| {
        let mut response = hold_service(request);
        if matches!(request.path(), "/placed/offer" | "/placed/hold") {
            response.delay = Duration::from_secs(8);
        }
        response
    })
    .await;
    call.hold_link(&placed, "placed");
    call.phase(HoldPhase::Live).await;
    call.shares("window:7").await;
    call.asked("/placed/offer", 1).await;
    call.voice.hold_action(HoldAction::Hold);
    tokio::time::timeout(Duration::from_secs(1), call.until(|s| s.local_hold && !s.sharing)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), call.asked("/placed/hold", 1)).await.unwrap();
    call.push(&placed, "call/end", json!({"callEnd": {"code": 0}}));
    let over = tokio::time::timeout(Duration::from_secs(1), call.until(|s| s.ended.is_some())).await.unwrap();
    assert_eq!(over.ended, Some(Ended::from_reason("remote_ended")));
    assert!(over.call_hold.is_none());
}

#[tokio::test]
async fn local_hold_refusals_keep_media_closed_until_back_or_a_successful_resume() {
    let holds = AtomicUsize::new(0);
    let resumes = AtomicUsize::new(0);
    let (call, placed) = Call::unlisted(move |request| match request.path() {
        "/placed/hold" if holds.fetch_add(1, Ordering::SeqCst) < 2 => respond(400, ""),
        "/placed/resume" if resumes.fetch_add(1, Ordering::SeqCst) == 0 => respond(400, ""),
        _ => hold_service(request),
    })
    .await;
    call.shares("screen:waiting").await;
    call.hold(&placed).await;
    let refused = call.phase(HoldPhase::HoldFailed).await;
    assert!(refused.local_hold);
    assert_eq!(refused.share_notice().as_deref(), Some(rv_core::i18n::t("call.hold_share_stopped")));
    call.voice.hold_action(HoldAction::Back);
    let live = call.phase(HoldPhase::Live).await;
    assert!(!live.local_hold);
    assert_eq!(live.share_notice(), refused.share_notice());
    call.voice.dismiss_share_notice();
    assert!(call.voice.snapshot().share_notice().is_none());
    call.voice.screens().await.unwrap();
    call.voice.hold_action(HoldAction::Hold);
    assert!(call.phase(HoldPhase::HoldFailed).await.local_hold);
    call.voice.hold_action(HoldAction::Hold);
    let held = call.phase(HoldPhase::Held).await;
    assert_eq!(held.call_controls(), (false, false));
    assert!(held.local_hold && held.call_hold.unwrap().since.is_some());
    call.voice.hold_action(HoldAction::Resume);
    let failed = call.phase(HoldPhase::ResumeFailed).await;
    assert!(failed.local_hold);
    assert_eq!(failed.call_hold.unwrap().since, held.call_hold.unwrap().since);
    call.voice.hold_action(HoldAction::Resume);
    assert!(!call.phase(HoldPhase::Live).await.local_hold);
    assert_eq!(call.asks_for("/placed/resume"), 2);
    assert!(call.never_asked("/placed/offer"));
    call.voice.disconnect().await;
}

#[tokio::test]
async fn local_hold_hides_mirrored_evidence_and_new_bots_but_keeps_an_existing_recorder() {
    let (call, placed) = Call::unlisted(hold_service).await;
    call.roster(&placed, json!({"28:recorder": member("Recorder", false)}));
    call.until(|s| s.participants.iter().any(|p| p.identity == "28:recorder")).await;
    call.hold(&placed).await;
    call.phase(HoldPhase::Held).await;
    call.roster(
        &placed,
        json!({BOB: {"endpoints": {"a": device_audio("inactive")}},
        "28:music": member("Music", false), "28:recorder": member("Recorder", false)}),
    );
    let quiet = call.until(|s| s.participants.iter().any(|p| p.identity == BOB)).await;
    assert!(quiet.remote_hold.is_none());
    assert!(quiet.participants.iter().all(|p| p.identity != "28:music"));
    assert!(quiet.participants.iter().any(|p| p.identity == "28:recorder"));
    call.voice.hold_action(HoldAction::Resume);
    assert!(call.phase(HoldPhase::Live).await.remote_hold.is_none());
    call.until(|s| s.remote_hold.is_some()).await;
    call.roster(&placed, json!({BOB: {"endpoints": {"a": device_audio("sendrecv")}}}));
    call.until(|s| s.remote_hold.is_none()).await;
    call.voice.disconnect().await;
}

#[tokio::test]
async fn local_hold_does_not_reuse_the_resume_address_of_a_replaced_call() {
    let (call, placed) = Call::unlisted(hold_service).await;
    call.hold(&placed).await;
    call.phase(HoldPhase::Held).await;
    call.push(&placed, "call/replacement", replacement("attach"));
    call.asked("/merged/state", 1).await;
    assert!(call.phase(HoldPhase::Replaced).await.local_hold);
    call.voice.hold_action(HoldAction::Resume);
    call.voice.hold_action(HoldAction::Back);
    call.until(|s| !s.local_hold).await;
    assert!(call.never_asked("/placed/resume"));
    call.voice.disconnect().await;
}

#[tokio::test]
async fn a_gone_resume_address_ends_the_call() {
    let (call, placed) = Call::unlisted(|request| match request.path() {
        "/placed/resume" => respond(410, ""),
        _ => hold_service(request),
    })
    .await;
    call.hold(&placed).await;
    call.phase(HoldPhase::Held).await;
    call.voice.hold_action(HoldAction::Resume);
    let over = call.until(|s| s.ended.is_some()).await;
    assert_eq!(over.ended, Some(Ended::from_reason("remote_ended")));
    assert!(over.call_hold.is_none());
}

fn device_audio(direction: &str) -> Value {
    json!({"call": {"mediaStreams": [{"type": "audio", "direction": direction, "serverMuted": true}]}})
}

#[tokio::test]
async fn a_hosted_one_to_one_stops_sharing_only_when_all_their_devices_are_on_hold() {
    let (call, placed) = Call::with_bob().await;
    call.push(
        &placed,
        "call/mediaRenegotiation",
        json!({"mediaNegotiation": {"mediaContent": {"blob": SERVER, "newOffer": true},
            "links": {"mediaAnswer": format!("{HOST}/placed/server")}}}),
    );
    call.asked("/placed/server", 1).await;
    call.describe(&placed);
    call.shares("window:7").await;
    call.until(|s| s.share() == Share::On).await;
    let devices = |second: Value| json!({"endpoints": {"a": device_audio("inactive"), "b": second}});
    call.roster(&placed, json!({BOB: devices(json!({"call": {}}))}));
    call.roster(&placed, json!({BOB: devices(device_audio("sendrecv")), "28:recorder": member("Recorder", false)}));
    let active = call.until(|s| s.participants.iter().any(|p| p.identity == "28:recorder")).await;
    assert!(active.remote_hold.is_none());
    assert_eq!(active.share(), Share::On);
    call.roster(
        &placed,
        json!({BOB: devices(device_audio("inactive")), "28:recorder": devices(device_audio("sendrecv"))}),
    );
    let held = call.until(|s| s.share_refusal() == Some("voice_share.held")).await;
    assert!(held.progress_label().unwrap().contains("Bob"));
    assert!(!held.call_controls().1);
    call.shares("window:7").await;
    assert_eq!(call.voice.snapshot().share(), Share::Off);
    call.roster(&placed, json!({BOB: devices(device_audio("recvonly"))}));
    let resumed = call.until(|s| s.remote_hold.is_none()).await;
    assert_eq!(resumed.share(), Share::Off);
    call.voice.disconnect().await;
}

#[tokio::test]
async fn only_a_successful_audio_playback_retarget_signals_a_hold() {
    let (call, placed) = Call::with_bob().await;
    call.shared(&placed, 1).await;
    let retarget = |result: Value| call.push(&placed, "call/retargetCompletion", json!({"retargetCompleted": result}));
    retarget(json!({"audioBotType": "audioPlayback"}));
    retarget(json!({"code": 500, "audioBotType": "audioPlayback"}));
    retarget(json!({"code": 0}));
    call.roster(&placed, json!({"28:recorder": member("Recorder", false)}));
    let before = call.until(|s| s.participants.iter().any(|p| p.identity == "28:recorder")).await;
    assert_eq!(before.share(), Share::On);
    retarget(json!({"code": 0, "audioBotType": "audioPlayback"}));
    call.until(|s| s.remote_hold.is_some() && s.share() == Share::Off).await;
    call.voice.disconnect().await;
}

#[tokio::test]
async fn one_meeting_member_on_hold_does_not_interrupt_a_share() {
    let (call, joined) = Call::hosted(true).await;
    call.shares("window:7").await;
    call.until(|s| s.share() == Share::On).await;
    let bob = |direction: &str| json!({BOB: {"details": {"displayName": "Bob"}, "endpoints": {"a": device_audio(direction)}}});
    call.roster(&joined, bob("inactive"));
    let held = call
        .until(|s| {
            s.participants
                .iter()
                .any(|p| p.identity == BOB && p.name.as_deref().is_some_and(|name| name.contains("Bob (")))
        })
        .await;
    assert!(held.remote_hold.is_none());
    assert_eq!(held.share(), Share::On);
    call.roster(&joined, bob("sendrecv"));
    call.until(|s| s.participants.iter().any(|p| p.identity == BOB && p.name.as_deref() == Some("Bob"))).await;
    call.voice.disconnect().await;
}

#[tokio::test]
async fn the_other_sides_share_ends_this_sides() {
    let (call, placed) = Call::with_bob().await;
    call.shared(&placed, 1).await;
    call.offered(&placed, SHARING, "taken");
    assert!(!says_sharing(&call.asked("/placed/taken", 1).await));
    let snapshot = call.voice.snapshot();
    assert_eq!(snapshot.share(), Share::Off);
    assert!(snapshot.share_notice().unwrap().starts_with("Bob "), "{:?}", snapshot.share_notice());
    call.answers_offer(&placed, 2, SHARING).await;
    call.stays_off().await;
    // Taken over in turn: Bob's screen, still there for now, does not end this side's.
    call.voice.screens().await.unwrap();
    let presenter = call.voice.screen_presenter();
    assert_eq!(presenter.as_deref(), Some(BOB));
    call.voice.start_screen_share_replacing(Some("window:7".into()), None, presenter).await;
    call.asked("/placed/offer", 3).await;
    call.offered(&placed, SHARING, "again");
    assert!(says_sharing(&call.asked("/placed/again", 1).await));
    assert_eq!(call.voice.snapshot().share(), Share::Starting);
}

/// Teams answering that another negotiation runs for as long as `busy`.
fn while_busy(busy: Arc<AtomicBool>) -> impl Fn(&Request) -> Response + Send + Sync + 'static {
    move |request| match request.path() {
        "/placed/offer" if busy.load(Ordering::SeqCst) => respond(491, r#"{"subCode": 3118}"#),
        _ => service(request),
    }
}

#[tokio::test]
async fn a_share_pressed_while_teams_is_busy_goes_out_once_the_other_side_offered() {
    let busy = Arc::new(AtomicBool::new(true));
    let (call, placed) = Call::unlisted(while_busy(busy.clone())).await;
    call.shares("window:7").await;
    call.asked("/placed/offer", 3).await;
    let waiting = call.voice.snapshot();
    assert_eq!((waiting.share(), waiting.share_notice()), (Share::Starting, None));
    busy.store(false, Ordering::SeqCst);
    let offers = call.asks_for("/placed/offer");
    call.offered(&placed, ANSWER, "answer");
    call.asked("/placed/answer", 1).await;
    let answered = tokio::time::Instant::now();
    assert!(says_sharing(&call.takes_offer(&placed, offers + 1).await));
    assert!(answered.elapsed() < Duration::from_secs(1), "{:?}", answered.elapsed());
    call.until(|s| s.share() == Share::On).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(call.asks_for("/placed/offer"), offers + 1, "it goes out once");
}

#[tokio::test]
async fn a_share_taken_back_while_teams_is_busy_sends_nothing_more() {
    let busy = Arc::new(AtomicBool::new(true));
    let (call, _) = Call::unlisted(while_busy(busy.clone())).await;
    call.shares("window:7").await;
    call.asked("/placed/offer", 2).await;
    call.voice.stop_screen_share().await;
    busy.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(call.asks_for("/placed/offer"), 2);
    assert_eq!(call.voice.snapshot().share_notice(), None);
}

#[tokio::test]
async fn a_share_teams_refuses_for_good_says_so_at_once() {
    let refusing = |request: &Request| match request.path() {
        "/placed/offer" => respond(488, "{}"),
        _ => service(request),
    };
    let (call, _) = Call::unlisted(refusing).await;
    call.shares("window:7").await;
    call.asked("/placed/offer", 1).await;
    let snapshot = call.until(|s| !s.sharing).await;
    assert_eq!(snapshot.share_refusal(), Some("voice_session.screen_unavailable"));
}

fn screens(snapshot: &Snapshot) -> Vec<&str> {
    let shown = snapshot.participants.iter().filter(|p| !p.local && p.screen);
    shown.map(|p| p.name.as_deref().unwrap_or(&p.identity)).collect()
}

#[tokio::test]
async fn replacing_a_presenter_requires_consent_for_that_person() {
    let (call, placed) = Call::unlisted(service).await;
    assert_eq!(call.voice.screen_presenter(), None);
    call.offered(&placed, SHARING, "theirs");
    call.until(|s| screens(s) == ["Bob"]).await;
    assert_eq!(call.voice.screen_presenter().as_deref(), Some(BOB));

    call.shares("window:7").await;
    assert!(!call.voice.snapshot().sharing);
    call.voice.start_screen_share_replacing(Some("window:7".into()), None, Some(CARL.into())).await;
    assert!(!call.voice.snapshot().sharing);
    assert_eq!(screens(&call.voice.snapshot()), ["Bob"]);
    assert!(!call.voice.snapshot().local().unwrap().screen);
}

#[tokio::test]
async fn the_other_sides_screen_shows_whatever_the_list_of_people_says() {
    let (call, placed) = Call::unlisted(service).await;
    call.offered(&placed, SHARING, "theirs");
    call.until(|s| screens(s) == ["Bob"]).await;
    let recorder = json!({"28:recorder": member("Recorder", false), BOB: member("Bob", false)});
    call.roster(&placed, recorder.clone());
    call.until(|s| s.participants.iter().any(|p| p.identity == "28:recorder")).await;
    assert_eq!(screens(&call.voice.snapshot()), ["Bob"], "a recorder takes nothing away");

    let (call, placed) = Call::unlisted(service).await;
    call.roster(&placed, recorder);
    call.offered(&placed, SHARING, "theirs");
    call.until(|s| screens(s) == ["Bob"]).await;
}

#[tokio::test]
async fn a_hosted_one_to_one_says_when_the_last_person_leaves_until_someone_returns() {
    let (call, placed) = Call::unlisted(service).await;
    call.push(
        &placed,
        "call/mediaRenegotiation",
        json!({"mediaNegotiation": {"mediaContent": {"blob": SERVER, "newOffer": true},
            "links": {"mediaAnswer": format!("{HOST}/placed/server")}}}),
    );
    call.asked("/placed/server", 1).await;
    let roster = |sequence: u32, participants: Value| {
        call.push(
            &placed,
            "conversation/rosterUpdate",
            json!({"sequenceNumber": sequence, "participants": participants}),
        );
    };
    let here = json!({BOB: member("Bob", false)});
    let gone = json!({BOB: {"state": "inactive"}});
    roster(1, json!({"28:recorder": member("Recorder", false)}));
    let recorder = call.until(|s| s.participants.iter().any(|p| p.identity == "28:recorder")).await;
    assert!(!recorder.last_participant);
    roster(2, here.clone());
    roster(1, gone.clone());
    roster(3, json!({BOB: {"details": {"displayName": "Robert"}}, CARL: member("Carl", false)}));
    let both = call.until(|s| s.participants.iter().any(|p| p.identity == CARL)).await;
    assert!(both.participants.iter().any(|p| p.identity == BOB));
    roster(4, gone);
    let one = call.until(|s| !s.participants.iter().any(|p| p.identity == BOB)).await;
    assert!(!one.last_participant);
    roster(5, json!({CARL: {"endpoints": {}}}));
    let mut alone = call.until(|s| s.last_participant && s.state == ConnectionState::Connected).await;
    assert!(alone.progress_label().is_some());
    alone.state = ConnectionState::Reconnecting;
    assert_eq!(alone.progress_label(), None);
    roster(6, here);
    let back = call.until(|s| s.participants.iter().any(|p| p.identity == BOB)).await;
    assert_eq!(back.progress_label(), None);
    call.push(&placed, "conversation/rosterUpdate", json!({"type": "MultiPartyEndpoint", "participants": {}}));
    call.until(|s| s.last_participant).await;
    call.voice.disconnect().await;
}

#[tokio::test]
async fn a_share_a_hosted_call_cannot_announce_ends_and_says_so() {
    let (call, _) = Call::hosted(false).await;
    let pressed = tokio::time::Instant::now();
    call.shares("window:7").await;
    call.until(|s| s.local().is_some_and(|p| p.screen)).await;
    assert_eq!(call.voice.snapshot().share(), Share::Starting);
    let snapshot = call.until(|s| !s.sharing).await;
    assert!((4500..6500).contains(&pressed.elapsed().as_millis()), "{:?}", pressed.elapsed());
    assert_eq!(snapshot.share_refusal(), Some("voice_session.screen_unavailable"));
    call.until(|s| !s.local().unwrap().screen).await;

    let (call, joined) = Call::hosted(false).await;
    call.shares("window:7").await;
    call.until(|s| s.local().is_some_and(|p| p.screen)).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    call.describe(&joined);
    call.until(|s| s.share() == Share::On).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(call.voice.snapshot().share(), Share::On, "announced in time, it stays");
}

#[tokio::test]
async fn in_a_hosted_call_a_share_is_asked_for_until_it_plays() {
    let (call, teams, line) = Call::idle(|request| match request.path() {
        "/placed/video" => respond(500, ""),
        _ => service(request),
    })
    .await;
    join(&teams, &call.voice, "Team", "19:x", Joining::Channel, line).await.unwrap();
    let joined = callback(&call.asked("/api/v2/epconv", 1).await);
    call.pick_up(&joined, "placed").await;
    let links = json!({"controlVideoStreaming": format!("{HOST}/placed/video")});
    call.push(&joined, "call/mediaAcknowledgement", json!({"mediaAcknowledgement": {"links": links}}));
    call.offered(&joined, SERVER, "server");
    call.asked("/placed/server", 1).await;
    let sharing = |source: u32, on: bool| {
        let direction = if on { "sendonly" } else { "inactive" };
        json!({"details": {"displayName": "x"}, "endpoints": {"x": {"call": {"mediaStreams": [
            {"type": "video", "label": "applicationsharing-video", "sourceId": source, "direction": direction}]}}}})
    };
    let asked = || -> Vec<i64> {
        let requests = call.server.requests();
        let video = requests.iter().filter(|r| r.path() == "/placed/video").map(body);
        video.map(|b| b["controlVideoStreaming"]["controlInfo"]["sourceId"].as_i64().unwrap()).collect()
    };
    let came = async |pictures: u32, packets: u32| {
        call.voice.select_input(&format!("screen:{pictures}:{packets}")).await;
    };

    call.roster(&joined, json!({BOB: sharing(9, true)}));
    call.asked("/placed/video", 1).await;
    came(0, 0).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(asked(), [9, 9], "the link's refusal stops nothing");

    call.roster(&joined, json!({CARL: sharing(12, true)}));
    call.until(|s| screens(s).len() == 1 && s.participants.iter().any(|p| p.screen && p.identity == CARL)).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(asked(), [9, 9, -1, 12, 12], "only the newest is asked for");

    came(1, 30).await;
    tokio::time::sleep(Duration::from_millis(5000)).await;
    assert_eq!(asked().len(), 5, "a picture came");
}

#[tokio::test]
async fn in_a_hosted_call_the_servers_wish_for_a_fresh_picture_is_obeyed() {
    let (call, joined) = Call::hosted(true).await;
    let first = call.asked("/api/v2/epconv", 1).await;
    let endpoint = first["participants"]["from"]["endpointId"].as_str().unwrap().to_owned();
    call.offered(&joined, SERVER, "server");
    call.asked("/placed/server", 1).await;
    call.shares("window:7").await;
    call.until(|s| s.share() == Share::On).await;
    call.roster(
        &joined,
        json!({ME: {"endpoints": {&endpoint: {"call": {"mediaStreams": [
            {"type": "video", "label": "applicationsharing-video", "sourceId": 612, "direction": "sendonly"}]}}}},
            BOB: member("Bob", false)}),
    );
    call.until(|s| s.participants.len() > 1).await;
    let mut data = call.voice.data();
    let mut told = async || {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let heard = std::iter::from_fn(|| data.try_recv().ok());
        heard.map(|data| String::from_utf8(data).unwrap()).collect::<Vec<_>>()
    };
    let wish = |sequence: u32, stream: u32, format: &str| {
        let info = json!([{"control": 0, "sourceId": stream, "fmtParams": format}]);
        let control = json!({"sequenceNumber": sequence, "controlInfo": info});
        call.push(&joined, "call/controlVideoStreaming", json!({"controlVideoStreaming": control}));
    };
    let format = "KeyFrame=1;max-fs=3600;max-fps=1500;max-br=900";
    wish(6, 600, format);
    for _ in 0..3 {
        wish(7, 612, format);
    }
    wish(8, 612, format);
    assert_eq!(told().await, ["wanted Some(3600) Some(15) Some(900) true"], "complete pictures are kept apart");
    assert_eq!(told().await, ["wanted Some(3600) Some(15) Some(900) true"]);
    wish(9, 612, "max-fs=0");
    assert_eq!(told().await, ["wanted Some(0) None None false"]);
    assert_eq!(call.voice.snapshot().share(), Share::On);
}

#[tokio::test]
async fn in_a_hosted_call_the_later_share_stays() {
    let (call, joined) = Call::hosted(true).await;
    let first = call.asked("/api/v2/epconv", 1).await;
    let endpoint = first["participants"]["from"]["endpointId"].as_str().unwrap().to_owned();
    let me = |sharing: bool| {
        let direction = if sharing { "sendonly" } else { "inactive" };
        json!({"endpoints": {&endpoint: {"call": {"mediaStreams": [
            {"type": "video", "label": "applicationsharing-video", "sourceId": 3, "direction": direction}]}}}})
    };
    call.roster(&joined, json!({ME: me(false), CARL: member("Carl", false)}));
    call.shares("window:7").await;
    call.until(|s| s.share() == Share::On).await;
    // Carl shared a moment before: his client gives way once told of this one.
    call.roster(&joined, json!({CARL: member("Carl", true)}));
    call.roster(&joined, json!({CARL: member("Carl", false), ME: me(true)}));
    call.roster(&joined, json!({BOB: member("Bob", false)}));
    call.until(|s| s.participants.len() > 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(call.voice.snapshot().share(), Share::On);
    call.roster(&joined, json!({CARL: member("Carl", true)}));
    let snapshot = call.until(|s| !s.sharing).await;
    assert!(snapshot.share_notice().unwrap().starts_with("Carl "), "{:?}", snapshot.share_notice());
    call.stays_off().await;
}

#[tokio::test]
async fn a_moved_address_is_told_until_it_is_taken() {
    let refused = AtomicBool::new(false);
    let (call, _) = Call::unlisted(move |request| {
        let moved = request.path() == "/placed/leg" && request.body.contains("https://trouter/moved/");
        if moved && !refused.swap(true, Ordering::SeqCst) { respond(503, "") } else { service(request) }
    })
    .await;
    call.moves("https://trouter/moved/");
    let moved = tokio::time::Instant::now();
    while call.told("/placed/leg", "https://trouter/moved/") < 2 {
        assert!(moved.elapsed() < Duration::from_secs(5), "told once, refused, and left there");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(call.told("/placed/notifications", "https://trouter/moved/"), 1);
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(call.told("/placed/leg", "https://trouter/moved/"), 2, "told again once taken");
}

#[tokio::test]
async fn an_address_lost_before_it_was_told_is_told_no_more() {
    let (call, _) = Call::unlisted(|request| match request.path() {
        "/placed/leg" if request.body.contains("https://trouter/second/") => respond(503, ""),
        _ => service(request),
    })
    .await;
    call.moves("https://trouter/second/");
    while call.told("/placed/leg", "https://trouter/second/") == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    call.teams.set_socket(false);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(call.told("/placed/leg", "https://trouter/second/"), 1, "told an address that reaches nobody");
    call.moves("https://trouter/third/");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(call.told("/placed/leg", "https://trouter/third/"), 1);
}

#[tokio::test]
async fn an_address_that_moves_while_it_rings_still_connects_the_call() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.moves("https://trouter/moved/");
    tokio::time::timeout(Duration::from_secs(3), async {
        while call.told("/placed/notifications", "https://trouter/moved/") == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the conversation was never told");
    call.pick_up(&placed, "placed").await;
    call.asked("/placed/leg", 1).await;
    assert_eq!(call.told("/placed/leg", "https://trouter/moved/"), 1);
    assert_eq!(call.voice.snapshot().ended, None);
}

#[tokio::test]
async fn a_move_retires_both_callbacks_even_after_this_side_offers_again() {
    let (call, placed) = Call::with_bob().await;
    call.shares("window:7").await;
    let first = call.asked("/placed/offer", 1).await;
    let old = &first["mediaNegotiation"]["links"];
    call.offered(&placed, ANSWER, "moved");
    call.asked("/placed/moved", 1).await;
    let next = call.asked("/placed/offer", 2).await;
    let current = &next["mediaNegotiation"]["links"]["mediaAnswer"];
    assert_ne!(&old["mediaAnswer"], current);
    call.push(&old["rejection"], "call/rejection", json!({"mediaNegotiationFailure": {"code": 488}}));
    call.push(
        &old["mediaAnswer"],
        "call/mediaAnswer",
        json!({"mediaAnswer": {"mediaContent": {"blob": ANSWER, "contentType": "application/sdp-ngc-1.0"},
            "links": {"mediaAcknowledgement": format!("{HOST}/placed/stale"),
                "mediaRenegotiation": format!("{HOST}/placed/wrong")}}}),
    );
    call.push(
        current,
        "call/mediaAnswer",
        json!({"mediaAnswer": {"mediaContent": {"blob": ANSWER},
        "links": {"mediaAcknowledgement": format!("{HOST}/placed/current")}}}),
    );
    call.asked("/placed/current", 1).await;
    call.until(|s| s.share() == Share::On).await;
    assert!(call.never_asked("/placed/stale"));
    call.voice.stop_screen_share().await;
    let stop = call.takes_offer(&placed, 3).await;
    assert_eq!(stop["mediaNegotiation"]["mediaContent"]["contentType"], "application/sdp-ngc-0.5");
}

#[tokio::test]
async fn a_description_refused_during_a_move_retries_on_the_new_leg() {
    let (call, placed) = Call::unlisted(|request| match request.path() {
        "/placed/describe" => respond(406, "{}"),
        _ => service(request),
    })
    .await;
    call.push(
        &placed,
        "call/mediaRenegotiation",
        json!({"mediaNegotiation": {
        "mediaContent": {"blob": SERVER, "newOffer": true},
        "links": {"mediaAnswer": format!("{HOST}/placed/server")}}}),
    );
    call.asked("/placed/server", 1).await;
    call.describe(&placed);
    call.shares("window:7").await;
    call.asked("/placed/describe", 1).await;
    tokio::time::pause();
    for count in 2..=6 {
        call.asked("/placed/describe", count).await;
    }
    call.push(
        &placed,
        "call/mediaAcknowledgement",
        json!({"mediaAcknowledgement": {
        "links": {"updateMediaDescriptions": format!("{HOST}/moved/describe")}}}),
    );
    call.asked("/moved/describe", 1).await;
    call.until(|s| s.share() == Share::On).await;
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(call.asks_for("/moved/describe"), 1);
}

#[tokio::test]
async fn an_answer_at_the_new_address_is_taken() {
    let (call, placed) = Call::with_bob().await;
    call.shares("window:7").await;
    call.asked("/placed/offer", 1).await;
    call.moves("https://trouter/moved/");
    call.asked("/placed/notifications", 1).await;
    call.takes_offer(&placed, 1).await;
    call.until(|s| s.share() == Share::On).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(call.asks_for("/placed/offer"), 1, "offered again");
}

#[tokio::test]
async fn a_restart_teams_refuses_over_another_negotiation_goes_out_again() {
    for (input, fresh) in [("cut", false), ("cut:server", true)] {
        let busy = Arc::new(AtomicBool::new(true));
        let (call, placed) = Call::unlisted(while_busy(busy.clone())).await;
        call.voice.select_input(input).await;
        let refused = call.asked("/placed/offer", 1).await;
        busy.store(false, Ordering::SeqCst);
        let since = tokio::time::Instant::now();
        let again = call.takes_offer(&placed, 2).await;
        assert!(since.elapsed() < Duration::from_secs(2), "{:?}", since.elapsed());
        for offer in [refused, again] {
            assert_eq!(offer["mediaNegotiation"]["mediaContent"]["newOffer"], fresh, "not a restart");
        }
        call.until(|s| s.state == ConnectionState::Connected).await;
        assert_eq!(call.asks_for("/placed/offer"), 2);
    }
}

#[tokio::test]
async fn a_restart_waits_for_the_socket_and_goes_out_at_its_new_address() {
    let (call, placed) = Call::with_bob().await;
    call.teams.set_socket(false);
    tokio::time::sleep(Duration::from_millis(200)).await;
    call.voice.select_input("cut").await;
    call.until(|s| s.state == ConnectionState::Reconnecting).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(call.never_asked("/placed/offer"), "offered while no answer could come");
    call.moves("https://trouter/moved/");
    call.teams.set_socket(true);
    let back = tokio::time::Instant::now();
    call.takes_offer(&placed, 1).await;
    assert!(back.elapsed() < Duration::from_secs(1), "{:?}", back.elapsed());
    assert_eq!(call.told("/placed/offer", "https://trouter/moved/"), 1, "answered at the old address");
    call.until(|s| s.state == ConnectionState::Connected).await;
}

#[tokio::test]
async fn a_restart_is_answered_at_an_address_that_moved_meanwhile() {
    let (call, placed) = Call::with_bob().await;
    call.voice.select_input("cut").await;
    call.asked("/placed/offer", 1).await;
    call.moves("https://trouter/moved/");
    call.asked("/placed/notifications", 1).await;
    call.takes_offer(&placed, 1).await;
    call.until(|s| s.state == ConnectionState::Connected).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(call.asks_for("/placed/offer"), 1, "offered again");
}
