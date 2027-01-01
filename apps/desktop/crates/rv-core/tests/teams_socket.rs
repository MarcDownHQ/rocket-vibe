//! A Teams account whose sockets Trouter closes or lets expire: how soon it is
//! reached again, and at which address.
mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{FakeHttp, Request, Response, respond};
use rv_core::session::{Connection, Session, SessionInfo};
use rv_core::teams::auth::{Endpoints, Routes, TeamsAccount, Tokens};
use rv_core::teams_call::Target;
use rv_core::voice::VoiceController;
use serde_json::json;
use tokio::sync::broadcast;
use zeroize::Zeroizing;

const ME: &str = "8:orgid:00000000-0000-4000-8000-0000000000aa";
const BOB: &str = "8:orgid:00000000-0000-4000-8000-0000000000bb";

/// Trouter and its registrar, naming each socket `chat1`, `calls1`, `calls2`...
struct Trouter {
    server: FakeHttp,
    lines: Lines,
    /// Whether new chat, then calls, sockets are refused.
    refused: Arc<[AtomicBool; 2]>,
    asked: Arc<Mutex<Vec<(&'static str, Instant)>>>,
}

type Lines = Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>;

impl Trouter {
    /// `ttl`: how long the first calls socket is said to live, in seconds.
    async fn start(ttl: Option<u64>) -> Self {
        let base = Arc::new(Mutex::new(String::new()));
        let (lines, own, at) = (Lines::default(), base.clone(), Arc::new(Mutex::new(Vec::new())));
        let refused = Arc::new([AtomicBool::new(false), AtomicBool::new(false)]);
        let (sockets, refuse, asked) = (lines.clone(), refused.clone(), at.clone());
        let server = FakeHttp::start(move |request| {
            let base = own.lock().unwrap().clone();
            let path = request.path();
            if path == "/v4/a" {
                let calls = request.target.contains("SkypeSpaces");
                let kind = if calls { "calls" } else { "chat" };
                asked.lock().unwrap().push((kind, Instant::now()));
                if refuse[usize::from(calls)].load(Ordering::SeqCst) {
                    return respond(503, "");
                }
                let mut sockets = sockets.lock().unwrap();
                let nth = sockets.keys().filter(|name| name.starts_with(kind)).count() + 1;
                sockets.insert(format!("{kind}{nth}"), broadcast::channel(8).0);
                let at = format!("{base}/{kind}{nth}/");
                let ttl = ttl.filter(|_| calls && nth == 1).unwrap_or(3600);
                let answer = json!({"socketio": at, "surl": format!("{at}surl/"), "ttl": ttl, "connectparams": {}});
                return respond(200, &answer.to_string());
            }
            if path.contains("/websocket/") {
                let line = sockets.lock().unwrap()[path.split('/').nth(1).unwrap()].clone();
                return Response { socketio: Some(line), ..Default::default() };
            }
            match path {
                path if path.ends_with("/socket.io/1/") => respond(200, "sid:40:40:websocket"),
                "/api/v2/epconv" => {
                    let links = json!({"notificationLinks": "https://api.flightproxy.teams.microsoft.com/placed/told"});
                    respond(200, &json!({"links": links}).to_string())
                }
                path if path.starts_with("/login/") => respond(200, r#"{"access_token":"renewed","expires_in":3600}"#),
                path if path.starts_with("/api/csa/") => respond(200, r#"{"chats":[],"teams":[]}"#),
                "/trap/tokens" => respond(404, ""),
                _ => respond(200, "{}"),
            }
        })
        .await;
        *base.lock().unwrap() = server.url.as_str().trim_end_matches('/').to_owned();
        Trouter { server, lines, refused, asked: at }
    }

    fn account(&self, database: &tempfile::TempDir) -> Arc<Session> {
        let info = SessionInfo {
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
        let base = self.server.url.as_str().trim_end_matches('/');
        let routes = Routes {
            chat: format!("{base}/api/chatsvc/fr"),
            aggregator: format!("{base}/api/csa/emea"),
            middle_tier: format!("{base}/api/mt/emea"),
            trouter: format!("{base}/trouter"),
            registrar: format!("{base}/registrar"),
            calling: base.to_owned(),
            ..Default::default()
        };
        let teams = rv_core::teams::session(&info).unwrap();
        let tokens = Tokens::preset_on(&teams, Endpoints::on(base), routes, "skype-1", "agg-1");
        Session::start_on(info, &database.path().join("a.db"), Some(tokens)).unwrap()
    }

    fn close(&self, socket: &str) {
        self.lines.lock().unwrap()[socket].send(String::new()).unwrap();
    }

    /// Where in the log the first request `wanted` is, once there.
    async fn when(&self, what: &str, wanted: impl Fn(&Request) -> bool) -> usize {
        for _ in 0..1000 {
            if let Some(at) = self.server.requests().iter().position(&wanted) {
                return at;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("never {what}")
    }

    async fn registered(&self, socket: &str) -> usize {
        let path = format!("/{socket}/surl/");
        self.when(socket, |r| r.path() == "/registrar" && r.body.contains(&path)).await
    }

    /// Heartbeats `socket` got.
    fn heartbeats(&self, socket: &str) -> usize {
        let path = format!("/{socket}/");
        let heard = |r: &Request| r.method == "HEARD" && r.path().starts_with(&path) && r.body == "2::";
        self.server.requests().iter().filter(|r| heard(r)).count()
    }

    fn asked(&self, kind: &str) -> Vec<Instant> {
        self.asked.lock().unwrap().iter().filter(|(asked, _)| *asked == kind).map(|(_, at)| *at).collect()
    }
}

#[tokio::test]
async fn a_lost_calls_socket_is_asked_for_again_at_once_and_ever_later() {
    let database = tempfile::tempdir().unwrap();
    let trouter = Trouter::start(None).await;
    let session = trouter.account(&database);
    trouter.registered("chat1").await;
    trouter.registered("calls1").await;
    trouter.refused[1].store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let lost = Instant::now();
    trouter.close("calls1");
    tokio::time::sleep(Duration::from_millis(8800)).await;
    let asked = trouter.asked("calls");
    let waits: Vec<f64> = std::iter::once(lost)
        .chain(asked[1..].iter().copied())
        .collect::<Vec<_>>()
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).as_secs_f64())
        .collect();
    assert_eq!(waits.len(), 3, "{waits:?}");
    for (wait, (least, most)) in waits.iter().zip([(0., 1.), (2., 2.4), (4., 4.8)]) {
        assert!(*wait >= least && *wait < most + 0.3, "{waits:?}");
    }
    assert_eq!(trouter.asked("chat").len(), 1, "the chat socket has nothing to do with it");
    session.shutdown();
}

#[tokio::test]
async fn an_expiring_calls_socket_closes_once_the_next_one_is_registered() {
    let database = tempfile::tempdir().unwrap();
    let trouter = Trouter::start(Some(4)).await;
    let session = trouter.account(&database);
    let next = trouter.registered("calls2").await;
    let closed = trouter.when("closed", |r| r.method == "CLOSED" && r.path().starts_with("/calls1/")).await;
    assert!(next < closed, "{next} {closed}");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(trouter.asked("calls").len(), 2);
    let last = trouter.server.requests().into_iter().rfind(|r| r.body.contains("SkypeSpacesWeb")).unwrap();
    assert!(last.body.contains("/calls2/"), "calls still ring at the old address");
    session.shutdown();
}

#[tokio::test]
async fn a_call_placed_while_the_socket_is_down_waits_for_its_new_address() {
    let database = tempfile::tempdir().unwrap();
    let trouter = Trouter::start(None).await;
    let session = trouter.account(&database);
    trouter.registered("chat1").await;
    trouter.refused[0].store(true, Ordering::SeqCst);
    let online = async |online: bool| {
        while (session.connection() == Connection::Online) != online {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    online(true).await;
    trouter.close("chat1");
    online(false).await;
    let voice =
        VoiceController::with_sidecar(PathBuf::from(env!("CARGO_BIN_EXE_fake-voice-sidecar")), vec!["sdp".into()]);
    let before = trouter.server.requests().len();
    let back = async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(trouter.server.requests().iter().all(|r| r.path() != "/api/v2/epconv"), "placed with no address");
        trouter.refused[0].store(false, Ordering::SeqCst);
    };
    let (placed, ()) = tokio::join!(session.place_teams_call(&voice, Target::People(vec![BOB.into()]), "Bob"), back);
    placed.unwrap();
    let sent = trouter.server.requests().split_off(before);
    let placing = sent.iter().find(|r| r.path() == "/api/v2/epconv").unwrap();
    assert!(placing.body.contains("/chat2/surl/"), "{}", placing.body);
    assert!(sent.iter().all(|r| !r.body.contains("/chat1/")), "a closed socket's address was given");
    session.shutdown();
}

/// A call placed once both sockets are registered, whose media is then cut.
async fn cut_call(trouter: &Trouter, session: &Arc<Session>) -> (VoiceController, Instant) {
    trouter.registered("chat1").await;
    trouter.registered("calls1").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let voice =
        VoiceController::with_sidecar(PathBuf::from(env!("CARGO_BIN_EXE_fake-voice-sidecar")), vec!["sdp".into()]);
    session.place_teams_call(&voice, Target::People(vec![BOB.into()]), "Bob").await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = [trouter.heartbeats("chat1"), trouter.heartbeats("calls1")];
    let cut = Instant::now();
    voice.select_input("cut").await;
    while trouter.heartbeats("chat1") == before[0] || trouter.heartbeats("calls1") == before[1] {
        assert!(cut.elapsed() < Duration::from_secs(1), "no heartbeat when the media was cut");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (voice, cut)
}

#[tokio::test]
async fn a_silent_socket_is_replaced_in_seconds_once_a_calls_media_is_cut() {
    let database = tempfile::tempdir().unwrap();
    let trouter = Trouter::start(None).await;
    let session = trouter.account(&database);
    let (voice, cut) = cut_call(&trouter, &session).await;
    trouter.registered("chat2").await;
    let replaced = cut.elapsed();
    assert!((4. ..5.).contains(&replaced.as_secs_f64()), "{replaced:?}");
    trouter.registered("calls2").await;
    assert!(cut.elapsed() < Duration::from_secs(6), "{:?}", cut.elapsed());
    trouter.when("told the new address", |r| r.path() == "/placed/told" && r.body.contains("/chat2/surl/")).await;
    assert!(cut.elapsed() < Duration::from_secs(7), "{:?}", cut.elapsed());
    assert_eq!(voice.snapshot().ended, None);
    session.shutdown();
}

#[tokio::test]
async fn a_socket_that_answers_when_a_calls_media_is_cut_is_kept() {
    let database = tempfile::tempdir().unwrap();
    let trouter = Trouter::start(None).await;
    let session = trouter.account(&database);
    let (_voice, _) = cut_call(&trouter, &session).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    for socket in ["chat1", "calls1"] {
        trouter.lines.lock().unwrap()[socket].send("8::".into()).unwrap();
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!((trouter.asked("chat").len(), trouter.asked("calls").len()), (1, 1));
    session.shutdown();
}

#[tokio::test]
async fn a_socket_down_during_a_call_is_asked_for_again_every_few_seconds() {
    let database = tempfile::tempdir().unwrap();
    let trouter = Trouter::start(None).await;
    let session = trouter.account(&database);
    let (_voice, cut) = cut_call(&trouter, &session).await;
    trouter.refused[0].store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_secs(30)).await;
    let asked = trouter.asked("chat");
    let waits = asked[1..].windows(2).map(|pair| pair[1] - pair[0]).max().unwrap();
    assert!(waits < Duration::from_secs(7), "{waits:?}");
    assert!(asked.len() < 20, "{} times in {:?}", asked.len(), cut.elapsed());
    session.shutdown();
}
