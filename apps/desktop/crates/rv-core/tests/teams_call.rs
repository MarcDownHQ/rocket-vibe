//! A Teams call against a fake calling service and a fake sidecar: what is posted
//! when it is picked up, merged into another, transferred or taken over elsewhere.
mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::{FakeHttp, Request, Response, respond};
use rv_core::store::Store;
use rv_core::teams::auth::{Routes, TeamsAccount, Tokens};
use rv_core::teams::sync::TeamsSync;
use rv_core::teams_call::{Line, ring};
use rv_core::voice::{Ended, Snapshot, VoiceController};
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
            "addParticipant": link("add")},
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
        "/placed/leg" if body(request).get("callParticipantUpdate").is_some_and(|update| update == &json!({})) => {
            return respond(404, "");
        }
        _ => json!({}),
    };
    respond(200, &answer.to_string())
}

struct Call {
    server: FakeHttp,
    voice: VoiceController,
    pushes: broadcast::Sender<(tokio::time::Instant, Value)>,
}

impl Call {
    async fn placed() -> Self {
        let server = FakeHttp::start(service).await;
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
        let tokens = Tokens::preset(&rv_core::teams::session(&account).unwrap(), routes, "skype-x", "agg-y");
        let teams = Arc::new(TeamsSync::new(Arc::new(Store::in_memory().unwrap()), tokens, ME, "Me"));
        let voice =
            VoiceController::with_sidecar(PathBuf::from(env!("CARGO_BIN_EXE_fake-voice-sidecar")), vec!["sdp".into()]);
        let (pushes, line) = broadcast::channel(64);
        let line = Line { mri: ME.into(), name: "Me".into(), route: "https://trouter/me/".into(), pushes: line };
        ring(&teams, &voice, "Bob", &[BOB.into()], None, false, line).await.unwrap();
        let call = Call { server, voice, pushes };
        call.asked("/api/v2/epconv", 1).await;
        call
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
async fn a_client_ready_before_its_person_picks_up_leaves_the_call_ringing() {
    let call = Call::placed().await;
    let placed = callback(&call.asked("/api/v2/epconv", 1).await);
    call.push(
        &placed,
        "call/mediaAnswer",
        json!({"mediaAnswer": {"mediaContent": {"blob": ANSWER},
        "links": {"mediaAcknowledgement": format!("{HOST}/placed/early")}}}),
    );
    call.asked("/placed/early", 1).await;
    assert!(call.never_asked("/placed/state"));
    call.push(
        &placed,
        "call/acceptance",
        json!({"callAcceptance": {"links": {
        "acknowledgement": format!("{HOST}/placed/ack"), "callLeg": format!("{HOST}/placed/leg")}}}),
    );
    call.asked("/placed/ack", 1).await;
    call.asked("/placed/state", 1).await;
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
