//! An account read beside the app that holds it, one kind of server at a time:
//! date bounds, pages split between equal instants, what cannot be read said
//! as a gap, and neither the app's files nor the server ever written to.
mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{FakeHttp, Request, Response, dropped, respond};
use rv_core::native::Identity;
use rv_core::reader::{Answer, Budget, Fault, Gap, Query, ReadError, Reader};
use rv_core::session::SessionInfo;
use rv_core::store::Store;
use rv_core::whatsapp_session::KeySource;
use serde_json::{Value, json};
use zeroize::Zeroizing;

const BUDGET: Budget = Budget { soft: Duration::from_secs(20), hard: Duration::from_secs(25) };
/// 2026-12-01T00:00:00Z.
const DAY: i64 = 1_796_083_200_000;

fn no_key() -> KeySource {
    Arc::new(|_, _| Box::pin(async { Err("no key".to_owned()) }))
}

fn account(base: &str) -> SessionInfo {
    SessionInfo {
        base_url: base.trim_end_matches('/').to_owned(),
        user_id: "me-id".into(),
        username: "me".into(),
        auth_token: "synthetic-token".into(),
        native: None,
        mattermost: None,
        slack: None,
        teams: None,
    }
}

fn params(request: &Request) -> HashMap<String, String> {
    let query = request.target.split_once('?').map_or("", |(_, query)| query);
    url::form_urlencoded::parse(query.as_bytes()).into_owned().collect()
}

fn iso(ts: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ts).unwrap().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn epoch(iso: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(iso).unwrap().timestamp_millis()
}

fn texts(answer: &Answer) -> Vec<&str> {
    answer.messages.iter().map(|m| m.row.text.as_deref().unwrap_or("")).collect()
}

fn reasons(gaps: &[Gap]) -> String {
    gaps.iter().map(|gap| gap.reason.as_str()).collect::<Vec<_>>().join(" / ")
}

/// Every page of a walk: the texts, the gaps, and what the last page says.
async fn walk(reader: &mut Reader, mut query: Query) -> (Vec<String>, Vec<Gap>, Answer) {
    let (mut said, mut gaps) = (Vec::new(), Vec::new());
    for _ in 0..200 {
        let answer = reader.read(&query, BUDGET).await.unwrap();
        assert!(answer.messages.len() <= query.limit);
        said.extend(texts(&answer).into_iter().map(str::to_owned));
        gaps.extend(answer.gaps.clone());
        assert!(!answer.complete || answer.next.is_none());
        let Some(next) = answer.next.clone() else { return (said, gaps, answer) };
        query.cursor = Some(next);
    }
    panic!("the walk never ends");
}

fn sorted(mut said: Vec<String>) -> Vec<String> {
    said.sort();
    said
}

fn since(since: i64, limit: usize) -> Query {
    Query { since: Some(since), limit, ..Default::default() }
}

fn said(rid: &str, id: &str, ts: i64, author: &str) -> Value {
    json!({"_id": id, "rid": rid, "msg": id, "ts": iso(ts), "_updatedAt": iso(ts),
        "u": {"_id": format!("{author}-id"), "username": author}})
}

/// A Rocket.Chat that caps a page at `cap` messages without a word about it.
struct Chat {
    rooms: Vec<Value>,
    subscriptions: Vec<Value>,
    messages: Vec<Value>,
    cap: usize,
}

impl Chat {
    fn new(cap: usize) -> Self {
        Self { rooms: Vec::new(), subscriptions: Vec::new(), messages: Vec::new(), cap }
    }

    fn room(mut self, rid: &str, kind: &str, last: i64, more: Value) -> Self {
        let mut room =
            json!({"_id": rid, "t": kind, "name": format!("{rid} name"), "lm": iso(last), "_updatedAt": iso(last)});
        let mut subscription = json!({"_id": format!("s-{rid}"), "rid": rid, "t": kind, "name": format!("{rid} name"),
            "open": true, "unread": 2, "_updatedAt": iso(last), "ls": iso(DAY)});
        for (key, value) in more.as_object().into_iter().flatten() {
            let target = if key == "open" { &mut subscription } else { &mut room };
            target[key] = value.clone();
        }
        self.rooms.push(room);
        self.subscriptions.push(subscription);
        self
    }

    fn with(mut self, messages: impl IntoIterator<Item = Value>) -> Self {
        self.messages.extend(messages);
        self
    }

    fn answer(&self, request: &Request) -> Response {
        let params = params(request);
        let body = match request.path() {
            "/api/v1/rooms.get" => json!({"update": self.rooms, "remove": []}),
            "/api/v1/subscriptions.get" => json!({"update": self.subscriptions, "remove": []}),
            "/api/v1/channels.history" | "/api/v1/groups.history" | "/api/v1/im.history" => {
                assert_eq!((params["inclusive"].as_str(), params["showThreadMessages"].as_str()), ("true", "true"));
                let at = |m: &Value| epoch(m["ts"].as_str().unwrap());
                let (latest, oldest) = (epoch(&params["latest"]), params.get("oldest").map_or(0, |at| epoch(at)));
                let mut held: Vec<Value> = self.messages.clone();
                held.retain(|m| m["rid"] == params["roomId"].as_str() && (oldest..=latest).contains(&at(m)));
                held.sort_by_key(|m| std::cmp::Reverse(at(m)));
                let offset = params.get("offset").map_or(0, |n| n.parse().unwrap());
                let count = self.cap.min(params["count"].parse().unwrap());
                json!({"messages": held.into_iter().skip(offset).take(count).collect::<Vec<_>>()})
            }
            "/api/v1/chat.search" => json!({"messages": [said(&params["roomId"], "found", DAY, "bob")]}),
            other => panic!("unexpected request {other}"),
        };
        let mut body = body;
        body["success"] = json!(true);
        respond(200, &body.to_string())
    }

    async fn start(self) -> FakeHttp {
        FakeHttp::start(move |request| self.answer(request)).await
    }
}

fn open(server: &FakeHttp, path: &Path) -> Reader {
    Reader::open(account(server.url.as_str()), path, no_key()).unwrap()
}

fn only_read(server: &FakeHttp) {
    let requests = server.requests();
    assert!(requests.iter().all(|r| r.method == "GET"), "{:?}", requests.iter().map(|r| &r.target).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_range_is_read_whole_across_rooms_and_equal_instants() {
    let twins = (0..7).map(|n| said("b-room", &format!("twin{n}"), DAY + 500, "bob"));
    let mut reply = said("b-room", "reply", DAY + 700, "me");
    reply["tmid"] = json!("old-root");
    let server = Chat::new(3)
        .room("a-room", "c", DAY + 900, json!({}))
        .room("b-room", "p", DAY + 700, json!({}))
        .room("closed", "d", DAY + 50, json!({"open": false}))
        .room("quiet", "c", DAY - 1, json!({}))
        .with(twins)
        .with([
            reply,
            said("a-room", "before", DAY - 1, "bob"),
            said("a-room", "first", DAY, "me"),
            said("a-room", "last", DAY + 900, "bob"),
            said("a-room", "after", DAY + 901, "bob"),
            said("b-room", "older", DAY + 400, "bob"),
            said("closed", "hidden", DAY + 50, "bob"),
            said("quiet", "ignored", DAY - 1, "bob"),
        ])
        .start()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let mut expected: Vec<String> = (0..7).map(|n| format!("twin{n}")).collect();
    expected.extend(["reply", "first", "last", "older", "hidden"].map(str::to_owned));
    for limit in [1, 2, 3, 5, 100] {
        let mut reader = open(&server, &dir.path().join("none.sqlite"));
        let query = Query { until: Some(DAY + 900), ..since(DAY, limit) };
        let (said, gaps, last) = walk(&mut reader, query).await;
        assert_eq!(sorted(said), sorted(expected.clone()), "pages of {limit}");
        assert!(last.complete && gaps.is_empty());
        assert_eq!(last.until, DAY + 900);
    }
    assert!(!dir.path().join("none.sqlite").exists());
    assert!(server.requests().iter().all(|r| !r.target.contains("quiet")), "a room quiet since then is not asked for");

    let mut reader = open(&server, &dir.path().join("none.sqlite"));
    let answer = reader.read(&since(DAY, 100), BUDGET).await.unwrap();
    let rooms: Vec<&str> = answer.messages.iter().map(|m| m.room.as_str()).collect();
    assert_eq!((rooms[0], rooms.last()), ("a-room name", Some(&"closed name")));
    let replied = answer.messages.iter().find(|m| m.row.id == "reply").unwrap();
    assert_eq!((replied.row.thread_id.as_deref(), replied.row.rid.as_str()), (Some("old-root"), "b-room"));
    let of_b: Vec<i64> = answer.messages.iter().filter(|m| m.row.rid == "b-room").map(|m| m.row.ts).collect();
    assert!(of_b.is_sorted());

    let mine = Query { mine: true, ..since(DAY, 1) };
    let (said, _, last) = walk(&mut reader, mine).await;
    assert_eq!((sorted(said), last.complete), (vec!["first".to_owned(), "reply".to_owned()], true));
    let one = Query { room: Some("a-room".into()), ..since(DAY, 100) };
    assert_eq!(texts(&reader.read(&one, BUDGET).await.unwrap()), ["first", "last", "after"]);
    let hits = reader.search("a-room", "found").await.unwrap();
    assert_eq!(hits[0].text.as_deref(), Some("found"));
    let (rooms, stale) = reader.rooms().await.unwrap();
    assert_eq!(rooms.iter().map(|r| r.rid.as_str()).collect::<Vec<_>>(), ["a-room", "b-room", "quiet"]);
    assert_eq!((rooms[0].last_ts, rooms[0].unread, stale), (DAY + 900, 2, None));
    only_read(&server);
}

#[tokio::test]
async fn the_app_keeps_its_store_while_it_is_read() {
    let server = Chat::new(100)
        .room("room", "c", DAY + 10, json!({}))
        .with([said("room", "on the server", DAY + 10, "bob"), said("room", "queued-2", DAY + 20, "me")])
        .start()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sqlite");
    let app = Arc::new(Store::open(&path).unwrap());
    let rest = rv_core::rest::RestClient::new("http://127.0.0.1:9".parse().unwrap());
    let sync = Arc::new(rv_core::sync::SyncEngine::new(app.clone(), rest.clone(), "me", "me-id"));
    let outbox = rv_core::outbox::Outbox::new(app.clone(), rest, sync, "me-id", "me");
    outbox.enqueue("room", "waiting", None);
    let unsent = app.unsent("room");
    assert_eq!(unsent.len(), 1);
    let files = || {
        let mut held: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path()).collect();
        held.sort();
        let read = |p: std::path::PathBuf| (p.clone(), std::fs::read(p).unwrap());
        held.into_iter().map(read).filter(|(p, _)| !p.to_string_lossy().ends_with("-shm")).collect::<Vec<_>>()
    };
    let before = files();

    let mut reader = open(&server, &path);
    let query = Query { room: Some("room".into()), unsent: true, limit: 10, ..Default::default() };
    let answer = reader.read(&query, BUDGET).await.unwrap();
    assert_eq!(texts(&answer), ["on the server", "queued-2", "waiting"]);
    assert!(answer.messages[2].row.outbox_status.is_some() && answer.complete);
    let listed = reader.read(&since(DAY, 10), BUDGET).await.unwrap();
    assert_eq!(texts(&listed), ["on the server", "queued-2"], "nothing unsent among what was written");
    assert_eq!(files(), before, "the app's database is left as it was");
    assert_eq!(app.unsent("room"), unsent);
    only_read(&server);
}

#[tokio::test]
async fn what_cannot_be_read_is_a_gap_and_never_an_absence() {
    let status = Arc::new(AtomicU16::new(200));
    let failing = status.clone();
    let mut secret = said("a-secret", "cipher", DAY + 1, "bob");
    secret["t"] = json!("e2e");
    let chat = Chat::new(100)
        .room("a-secret", "p", DAY + 1, json!({"encrypted": true}))
        .room("b-gone", "c", DAY + 2, json!({}))
        .room("c-open", "c", DAY + 3, json!({}))
        .with([secret, said("b-gone", "gone", DAY + 2, "bob"), said("c-open", "open", DAY + 3, "bob")]);
    let server = FakeHttp::start(move |request| match failing.load(Ordering::SeqCst) {
        0 => dropped(),
        403 if request.target.contains("b-gone") => respond(403, r#"{"success":false,"error":"private detail"}"#),
        500 if request.target.contains("c-open") => respond(500, "<html>private detail</html>"),
        401 if request.path().ends_with("history") => respond(401, r#"{"status":"error","message":"log in"}"#),
        _ => chat.answer(request),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sqlite");
    let app = Store::open(&path).unwrap();
    for rid in ["b-gone", "c-open"] {
        let stored = rv_core::normalize::to_message(&said(rid, &format!("{rid} stored"), DAY + 1, "bob")).unwrap();
        app.write(|w| w.upsert_message(&stored));
    }

    let mut reader = open(&server, &path);
    let (said, gaps, last) = walk(&mut reader, since(DAY, 1)).await;
    assert_eq!(said, ["gone", "open"]);
    assert!(!last.complete, "the encrypted room of an earlier page still counts");
    assert_eq!(gaps[0].room, Some(("a-secret".into(), "a-secret name".into())));
    assert!(reasons(&gaps).contains("encrypted") && gaps.len() == 1);
    let secret = Query { room: Some("a-secret".into()), ..since(DAY, 5) };
    assert_eq!(reader.read(&secret, BUDGET).await.unwrap_err(), ReadError::Encrypted);
    assert_eq!(reader.search("a-secret", "x").await.unwrap_err(), ReadError::Encrypted);
    assert_eq!(reader.search("elsewhere", "x").await.unwrap_err(), ReadError::UnknownRoom);

    status.store(403, Ordering::SeqCst);
    let answer = open(&server, &path).read(&since(DAY, 10), BUDGET).await.unwrap();
    assert_eq!((texts(&answer), answer.complete), (vec!["open"], false), "a refused room shows no old copy either");
    assert_eq!(answer.gaps[1].room.as_ref().unwrap().0, "b-gone");
    assert_eq!((answer.gaps[1].since, answer.gaps[1].until), (Some(DAY), answer.until));

    status.store(500, Ordering::SeqCst);
    let answer = open(&server, &path).read(&since(DAY, 10), BUDGET).await.unwrap();
    assert_eq!(texts(&answer), ["gone", "c-open stored"]);
    assert!(reasons(&answer.gaps).contains("HTTP 500") && !answer.complete);

    status.store(401, Ordering::SeqCst);
    let mut reader = open(&server, &path);
    let answer = reader.read(&since(DAY, 10), BUDGET).await.unwrap();
    assert_eq!(texts(&answer), ["b-gone stored", "c-open stored"]);
    assert!(reasons(&answer.gaps).contains("open RocketVibe") && reader.signed_out());
    assert!(!reasons(&answer.gaps).contains("private"));

    status.store(0, Ordering::SeqCst);
    let nothing = open(&server, &dir.path().join("none.sqlite")).read(&since(DAY, 10), BUDGET).await;
    assert_eq!(nothing.unwrap_err(), ReadError::Fault(Fault::Offline));
}

#[tokio::test]
async fn a_lost_connection_leaves_this_computers_copy_and_says_so() {
    let server = FakeHttp::start(|_| dropped()).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.sqlite");
    let app = Store::open(&path).unwrap();
    app.write(|w| {
        let room = json!({"_id": "room", "t": "c", "name": "room", "lm": iso(DAY), "_updatedAt": iso(DAY)});
        let subscription =
            json!({"_id": "s", "rid": "room", "t": "c", "name": "room", "open": true, "_updatedAt": iso(DAY)});
        w.upsert_room(&rv_core::normalize::to_room(&room, "me", "me-id").unwrap());
        w.upsert_subscription(&rv_core::normalize::to_subscription(&subscription).unwrap());
        w.upsert_message(&rv_core::normalize::to_message(&said("room", "kept", DAY, "bob")).unwrap());
    });
    let mut reader = open(&server, &path);
    let answer = reader.read(&since(DAY - 1, 10), BUDGET).await.unwrap();
    assert_eq!((texts(&answer), answer.complete), (vec!["kept"], false));
    assert_eq!((answer.gaps.len(), &answer.gaps[0].room), (1, &None));
    assert!(answer.gaps[0].reason.contains("could not be reached"));
    let empty = reader.read(&since(DAY + 1, 10), BUDGET).await.unwrap();
    assert!(empty.messages.is_empty() && !empty.complete && empty.gaps.len() == 1);
    let (rooms, stale) = reader.rooms().await.unwrap();
    assert_eq!((rooms.len(), stale), (1, Some(Fault::Offline)));
}

#[tokio::test]
async fn a_slow_server_pauses_the_walk_which_resumes_then_gives_the_place_up() {
    let slow = Arc::new(AtomicUsize::new(1));
    let delayed = slow.clone();
    let chat = Chat::new(100).room("room", "c", DAY + 1, json!({})).with([said("room", "late", DAY + 1, "bob")]);
    let server = FakeHttp::start(move |request| {
        let mut answer = chat.answer(request);
        if request.path().ends_with("history") && delayed.load(Ordering::SeqCst) == 1 {
            answer.delay = Duration::from_secs(5);
        }
        answer
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let mut reader = open(&server, &dir.path().join("none.sqlite"));
    let hurried = Budget { soft: Duration::from_millis(200), hard: Duration::from_millis(400) };
    let mut query = since(DAY, 10);
    let paused = reader.read(&query, hurried).await.unwrap();
    assert!(paused.messages.is_empty() && paused.paused == Some(None) && !paused.complete);
    query.cursor = paused.next.clone();
    slow.store(0, Ordering::SeqCst);
    let resumed = reader.read(&query, BUDGET).await.unwrap();
    assert_eq!((texts(&resumed), resumed.complete), (vec!["late"], true));

    slow.store(1, Ordering::SeqCst);
    let mut reader = open(&server, &dir.path().join("none.sqlite"));
    let mut query = since(DAY, 10);
    let mut calls = 0;
    let last = loop {
        let answer = reader.read(&query, hurried).await.unwrap();
        calls += 1;
        match &answer.next {
            Some(next) => query.cursor = Some(next.clone()),
            None => break answer,
        }
    };
    assert!((2..=5).contains(&calls), "{calls}");
    assert!(!last.complete && reasons(&last.gaps).contains("answering slowly"));
}

#[tokio::test]
async fn a_cursor_serves_its_own_query_only() {
    let messages = (0..3).map(|n| said("room", &format!("m{n}"), DAY + n, "bob"));
    let server = Chat::new(100).room("room", "c", DAY + 2, json!({})).with(messages).start().await;
    let dir = tempfile::tempdir().unwrap();
    let mut reader = open(&server, &dir.path().join("none.sqlite"));
    let next = reader.read(&since(DAY, 1), BUDGET).await.unwrap().next;
    for query in [
        Query { cursor: next.clone(), ..since(DAY + 1, 1) },
        Query { cursor: next.clone(), mine: true, ..since(DAY, 1) },
        Query { cursor: next.clone(), room: Some("room".into()), ..since(DAY, 1) },
        Query { cursor: Some("bm90IG9uZQ".into()), ..since(DAY, 1) },
    ] {
        assert_eq!(reader.read(&query, BUDGET).await.unwrap_err(), ReadError::Cursor);
    }
    let rest = Query { cursor: next, ..since(DAY, 50) };
    assert_eq!(texts(&reader.read(&rest, BUDGET).await.unwrap()), ["m0", "m1"]);
}

#[tokio::test]
async fn mattermost_posts_sharing_the_boundary_instant_are_all_read() {
    // Newest first: 199 posts, then six sharing one instant, then the rest.
    let ts = |n: usize| {
        DAY + if n < 199 {
            10_000 - n as i64
        } else if n < 205 {
            5_000
        } else {
            4_000 - n as i64
        }
    };
    let posts: Vec<Value> = (0..450)
        .map(|n| {
            json!({"id": format!("p{n:03}"), "channel_id": "town", "user_id": if n % 2 == 0 { "me-id" } else { "bob-id" },
                "message": format!("p{n:03}"), "create_at": ts(n), "update_at": ts(n), "delete_at": 0,
                "root_id": if n == 300 { "p400" } else { "" }, "props": {}, "metadata": {}})
        })
        .collect();
    let withheld = Arc::new(AtomicUsize::new(0));
    let limited = withheld.clone();
    let server = FakeHttp::start(move |request| {
        let params = params(request);
        let body = match request.path() {
            "/api/v4/users/me/channels" => json!([
                {"id": "town", "type": "O", "name": "town", "display_name": "Town", "team_id": "t", "delete_at": 0,
                    "last_post_at": DAY + 10_000, "last_root_post_at": DAY + 10_000, "update_at": DAY},
                {"id": "quiet", "type": "O", "name": "quiet", "display_name": "Quiet", "team_id": "t", "delete_at": 0,
                    "last_post_at": DAY - 10_000, "update_at": DAY}]),
            "/api/v4/users/me/channel_members" => json!(["town", "quiet"].map(|id| {
                json!({"channel_id": id, "user_id": "me-id", "msg_count": 0, "mention_count": 0, "last_viewed_at": 0,
                    "last_update_at": 1, "notify_props": {}})
            })),
            "/api/v4/channels/town/posts" => {
                let start = params.get("before").map_or(0, |before| {
                    let at = posts.iter().find(|p| p["id"] == before.as_str()).unwrap()["create_at"].as_i64();
                    posts.iter().position(|p| p["create_at"].as_i64() < at).unwrap_or(posts.len())
                });
                let size: usize = params["per_page"].parse().unwrap();
                let page: usize = params.get("page").map_or(0, |page| page.parse().unwrap());
                let listed: Vec<&Value> = posts.iter().skip(start + page * size).take(size).collect();
                let held: serde_json::Map<String, Value> =
                    listed.iter().map(|p| (p["id"].as_str().unwrap().to_owned(), (*p).clone())).collect();
                let order: Vec<&Value> = listed.iter().map(|p| &p["id"]).collect();
                json!({"order": order, "posts": held, "prev_post_id": "",
                    "first_inaccessible_post_time": limited.load(Ordering::SeqCst)})
            }
            path if path.starts_with("/api/v4/channels/quiet/") => json!({"order": [], "posts": {}}),
            "/api/v4/users/me/teams/unread" | "/api/v4/users/me/preferences" => json!([]),
            _ => json!([]),
        };
        respond(200, &body.to_string())
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let mut info = account(server.url.as_str());
    info.mattermost = Some(rv_core::mattermost::Flavor::Mattermost);
    for kchat in [false, true] {
        if kchat {
            info.mattermost = Some(rv_core::mattermost::Flavor::Kchat);
        }
        let mut reader = Reader::open(info.clone(), &dir.path().join("none.sqlite"), no_key()).unwrap();
        let from = ts(420);
        let (said, gaps, last) = walk(&mut reader, Query { until: Some(ts(3)), ..since(from, 100) }).await;
        assert_eq!(sorted(said), (3..=420).map(|n| format!("p{n:03}")).collect::<Vec<_>>());
        assert!(last.complete && gaps.is_empty(), "{gaps:?}");
        withheld.store((from + 5) as usize, Ordering::SeqCst);
        let mine = Query { mine: true, ..since(from, 100) };
        let (said, gaps, last) = walk(&mut reader, mine).await;
        assert!(said.contains(&"p300".to_owned()) && !said.contains(&"p301".to_owned()));
        assert!(!last.complete && reasons(&gaps).contains("holds back"));
        withheld.store(0, Ordering::SeqCst);
    }
    let requests = server.requests();
    assert!(requests.iter().all(|r| !r.path().contains("quiet/posts") || params(r)["per_page"] == "1"));
    assert!(
        requests.iter().all(|r| r.method == "GET" || r.path().starts_with("/api/v4/users/")),
        "only people are looked up"
    );
}

fn slack_info(server: &FakeHttp) -> SessionInfo {
    let mut info = account(server.url.as_str());
    info.user_id = "U000".into();
    info.auth_token = "xoxc-000-synthetic".into();
    let cookie = Zeroizing::new("xoxd-synthetic%3D".into());
    info.slack = Some(rv_core::slack::SlackAccount { team_id: "T000".into(), cookie });
    info
}

#[tokio::test]
async fn slack_threads_are_read_apart_and_the_unfollowed_ones_said_missing() {
    let sec = |ms: i64| format!("{}.{:03}", (DAY + ms) / 1000, (DAY + ms) % 1000);
    let at = move |ms: i64, sub: i64| format!("{}{sub:03}", sec(ms));
    let raw = move |ms: i64, sub: i64, user: &str, text: &str| json!({"type": "message", "ts": at(ms, sub), "user": user, "text": text});
    let mut root = raw(5000, 0, "U001", "root");
    root["thread_ts"] = root["ts"].clone();
    root["reply_count"] = json!(2);
    root["latest_reply"] = json!(at(9000, 0));
    let mut broadcast = raw(8000, 0, "U001", "broadcast");
    broadcast["subtype"] = json!("thread_broadcast");
    broadcast["thread_ts"] = root["ts"].clone();
    let mut reply = raw(9000, 0, "U000", "reply");
    reply["thread_ts"] = root["ts"].clone();
    let old_ts = at(-90_000, 0);
    let mut old = raw(-90_000, 0, "U001", "old root");
    old["thread_ts"] = json!(old_ts);
    let mut late = raw(9500, 0, "U001", "late reply");
    late["thread_ts"] = json!(old_ts);
    let history = [
        raw(9900, 2, "U001", "x2"),
        raw(9900, 1, "U001", "x1"),
        broadcast.clone(),
        root.clone(),
        raw(1000, 0, "U001", "start"),
        old.clone(),
    ];
    let limited = Arc::new(AtomicUsize::new(0));
    let held_back = limited.clone();
    let server = FakeHttp::start(move |request| {
        let form: HashMap<String, String> = url::form_urlencoded::parse(request.body.as_bytes()).into_owned().collect();
        let mut body = match request.path().trim_start_matches("/api/") {
            "users.conversations" => json!({"channels": [
                {"id": "C001", "name": "general", "is_channel": true}, {"id": "C002", "name": "quiet", "is_channel": true}]}),
            "client.counts" => json!({"channels": [
                {"id": "C001", "latest": at(9900, 2), "last_read": at(0, 0)},
                {"id": "C002", "latest": at(-50_000, 0), "last_read": at(0, 0)}], "ims": [], "mpims": []}),
            "conversations.history" if form["limit"] == "1" => json!({"messages": [history[0]], "has_more": false}),
            "conversations.history" => {
                assert_eq!((form["channel"].as_str(), form["inclusive"].as_str()), ("C001", "true"));
                let within = |m: &&Value| {
                    let ts = m["ts"].as_str().unwrap();
                    ts <= form["latest"].as_str() && ts >= form["oldest"].as_str()
                };
                let held: Vec<&Value> = history.iter().filter(within).collect();
                let page: Vec<&Value> = held.iter().take(3).copied().collect();
                json!({"messages": page, "has_more": held.len() > 3, "is_limited": held_back.load(Ordering::SeqCst) == 1})
            }
            "conversations.replies" if form["ts"] == old_ts => json!({"messages": [old, late]}),
            "conversations.replies" => json!({"messages": [root, broadcast, reply]}),
            "subscriptions.thread.getView" => {
                let mut root = old.clone();
                root["channel"] = json!("C001");
                root["latest_reply"] = late["ts"].clone();
                json!({"threads": [{"root_msg": root, "latest_replies": []}], "has_more": false})
            }
            "conversations.mark" | "chat.postMessage" | "users.setPresence" => panic!("a read writes nothing"),
            _ => json!({"members": [], "saved_items": []}),
        };
        body["ok"] = json!(true);
        respond(200, &body.to_string())
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let mut reader = Reader::open(slack_info(&server), &dir.path().join("none.sqlite"), no_key()).unwrap();
    for limit in [1, 2, 50] {
        let (said, gaps, last) = walk(&mut reader, since(DAY, limit)).await;
        assert_eq!(sorted(said), ["broadcast", "late reply", "reply", "root", "start", "x1", "x2"], "pages of {limit}");
        assert!(!last.complete && gaps.len() == 1 && reasons(&gaps).contains("threads you follow"));
    }
    let bounded = Query { until: Some(DAY + 5000), ..since(DAY + 1000, 50) };
    let (said, ..) = walk(&mut reader, bounded).await;
    assert_eq!(sorted(said), ["root", "start"]);
    limited.store(1, Ordering::SeqCst);
    let mut reader = Reader::open(slack_info(&server), &dir.path().join("none.sqlite"), no_key()).unwrap();
    let (_, gaps, _) = walk(&mut reader, Query { room: Some("C001".into()), ..since(DAY, 50) }).await;
    assert!(reasons(&gaps).contains("holds back"));
}

#[tokio::test]
async fn teams_walks_back_by_last_change_inside_one_conversation() {
    const ROOM: &str = "19:chat@thread.v2";
    let me = "8:orgid:00000000-0000-4000-8000-0000000000aa";
    let message = |id: i64, version: i64, text: &str| {
        json!({"id": id.to_string(), "messagetype": "RichText/Html", "contenttype": "text", "content": format!("<p>{text}</p>"),
            "from": "https://x/v1/users/ME/contacts/8:orgid:bob", "imdisplayname": "Bob",
            "originalarrivaltime": iso(id), "version": version.to_string()})
    };
    let pages = [
        vec![message(DAY - 9000, DAY + 9500, "ancient edited"), message(DAY + 9000, DAY + 9000, "newest")],
        vec![],
        vec![message(DAY + 100, DAY + 5000, "edited since"), message(DAY + 4000, DAY + 4000, "middle")],
        vec![message(DAY + 50, DAY + 50, "early"), message(DAY - 10, DAY - 10, "yesterday")],
        vec![message(DAY - 9001, DAY - 9001, "never asked for")],
    ];
    let base = Arc::new(Mutex::new(String::new()));
    let shared = base.clone();
    let foreign = Arc::new(AtomicUsize::new(0));
    let elsewhere = foreign.clone();
    let server = FakeHttp::start(move |request| {
        assert_eq!(request.method, "GET");
        if request.path().starts_with("/api/csa/") {
            let chat = json!({"id": ROOM, "chatType": "chat", "isOneOnOne": true, "isRead": false,
                "members": [{"mri": me}, {"mri": "8:orgid:bob"}],
                "lastMessage": {"messageType": "RichText/Html", "content": "<p>newest</p>", "from": "8:orgid:bob",
                    "imDisplayName": "Bob", "composeTime": iso(DAY + 9000), "id": (DAY + 9000).to_string()}});
            return respond(200, &json!({"chats": [chat], "teams": []}).to_string());
        }
        if request.path().ends_with("/users/ME/conversations") {
            return respond(200, r#"{"conversations":[],"_metadata":{}}"#);
        }
        if !request.path().ends_with("/messages") {
            return respond(404, "{}");
        }
        let page: usize = params(request).get("syncState").map_or(0, |page| page.parse().unwrap());
        let room = if elsewhere.load(Ordering::SeqCst) == 1 { "19:other@thread.v2" } else { ROOM };
        let back = format!(
            "{}api/chatsvc/fr/v1/users/ME/conversations/{}/messages?syncState={}",
            shared.lock().unwrap(),
            room.replace(':', "%3A"),
            page + 1
        );
        let metadata = if page + 1 < pages.len() { json!({"backwardLink": back}) } else { json!({}) };
        respond(200, &json!({"messages": pages[page], "_metadata": metadata}).to_string())
    })
    .await;
    *base.lock().unwrap() = server.url.to_string();
    let mut info = account(rv_core::teams::auth::ORIGIN);
    info.user_id = me.into();
    info.auth_token = String::new();
    info.teams = Some(rv_core::teams::auth::TeamsAccount {
        tenant_id: "00000000-0000-4000-8000-000000000001".into(),
        refresh: Zeroizing::new("synthetic-refresh".into()),
    });
    let url = server.url.as_str().trim_end_matches('/');
    let routes = rv_core::teams::auth::Routes {
        chat: format!("{url}/api/chatsvc/fr"),
        aggregator: format!("{url}/api/csa/emea"),
        ..Default::default()
    };
    let tokens = rv_core::teams::auth::Tokens::preset(&rv_core::teams::session(&info).unwrap(), routes, "s", "a");
    let dir = tempfile::tempdir().unwrap();
    let open =
        || Reader::open_on(info.clone(), &dir.path().join("none.sqlite"), no_key(), Some(tokens.clone())).unwrap();
    for limit in [1, 50] {
        let (said, gaps, last) = walk(&mut open(), since(DAY, limit)).await;
        assert_eq!(sorted(said), ["early", "edited since", "middle", "newest"], "pages of {limit}");
        assert!(last.complete && gaps.is_empty(), "{gaps:?}");
    }
    assert!(server.requests().iter().all(|r| !r.target.contains("syncState=4")), "it stops once past the start");
    foreign.store(1, Ordering::SeqCst);
    let (said, gaps, last) = walk(&mut open(), since(DAY, 50)).await;
    assert_eq!((said, last.complete), (vec!["newest".to_owned()], false));
    assert!(reasons(&gaps).contains("unexpected answer"));
}

#[tokio::test]
async fn vibez_pages_by_position_and_finds_followed_threads() {
    let fixture: Value = serde_json::from_str(include_str!("../../../../../docs/protocol/v1.fixture.json")).unwrap();
    let base = fixture["message"].clone();
    let message = move |id: &str, position: u64, ts: i64, author: &str| {
        let mut m = base.clone();
        m["id"] = json!(id);
        m["text"] = json!(id);
        m["position"] = json!(position.to_string());
        m["revision"] = json!(position.to_string());
        m["created_at"] = json!(iso(ts));
        m["author"] = json!({"id": format!("{author}-id"), "username": author, "display_name": ""});
        m
    };
    let mut root = message("root", 12, DAY + 200, "bob");
    root["thread"] = json!({"replies": "2", "last_reply_at": iso(DAY + 800)});
    let mut reply = message("reply", 20, DAY + 800, "me");
    reply["reply_to"] = json!("root");
    let mut shown = message("also here", 19, DAY + 700, "me");
    shown["reply_to"] = json!("root");
    shown["also_in_room"] = json!(true);
    let mut old = message("old-root", 2, DAY - 5000, "bob");
    old["thread"] = json!({"replies": "1", "last_reply_at": iso(DAY + 900)});
    let mut late = message("late reply", 21, DAY + 900, "bob");
    late["reply_to"] = json!("old-root");
    let history = [
        shown.clone(),
        root.clone(),
        message("twin b", 11, DAY + 100, "bob"),
        message("twin a", 10, DAY + 100, "bob"),
        old.clone(),
    ];
    let answers = fixture.clone();
    let server = FakeHttp::start(move |request| {
        assert_eq!(request.method, "GET");
        assert!(request.headers.values().any(|v| v == "Bearer synthetic-token") || request.path().starts_with("/.well"));
        let before: u64 = params(request).get("before").map_or(u64::MAX, |p| p.parse().unwrap());
        let older = |m: &&Value| m["position"].as_str().unwrap().parse::<u64>().unwrap() < before;
        let read_state = |root: &str| json!({"root_id": root, "room_id": "room-id", "membership_version": "v", "position": "0", "revision": "1", "unread": "0"});
        let body = match request.path() {
            "/.well-known/vibez" => answers["discovery"].clone(),
            "/api/v1/sync/snapshot" => json!({"protocol_version": 1, "rooms": [answers["room"]], "messages": [], "cursor": "c"}),
            "/api/v1/rooms/room-id/messages" => {
                let held: Vec<&Value> = history.iter().filter(older).collect();
                json!({"messages": held.iter().take(2).collect::<Vec<_>>(), "has_more": held.len() > 2})
            }
            "/api/v1/messages/root/thread" => {
                let replies = [&reply, &shown];
                let held: Vec<_> = replies.into_iter().filter(older).collect();
                json!({"root": root, "messages": held.iter().take(1).collect::<Vec<_>>(), "has_more": held.len() > 1, "read_state": read_state("root")})
            }
            "/api/v1/messages/old-root/thread" => {
                json!({"root": old, "messages": [late], "has_more": false, "read_state": read_state("old-root")})
            }
            "/api/v1/threads" => json!({"threads": [{"root": old, "room_id": "room-id", "last_reply_position": "21",
                "last_reply_at": iso(DAY + 900), "replies": "1", "participants": [], "following": true, "unread": "0", "mentions": "0"}], "next": null}),
            other => panic!("unexpected request {other}"),
        };
        respond(200, &body.to_string())
    })
    .await;
    let mut info = account(server.url.as_str());
    info.native = Some(Identity { instance_id: "fixture-instance".into(), data_epoch: "fixture-epoch".into() });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vibez.sqlite");
    let app = rv_core::native::store::NativeStore::open(&path, info.native.clone().unwrap()).unwrap();
    let snapshot = |rooms: Vec<Value>| {
        serde_json::from_value(json!({"protocol_version": 1, "rooms": rooms, "messages": [], "cursor": "c"})).unwrap()
    };
    app.snapshot(&snapshot(vec![fixture["room"].clone()])).unwrap();
    app.enqueue("queued", "room-id", "waiting", "me").unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut reader = Reader::open(info.clone(), &path, no_key()).unwrap();
    for limit in [1, 50] {
        let (said, gaps, last) = walk(&mut reader, since(DAY, limit)).await;
        assert_eq!(sorted(said), ["also here", "late reply", "reply", "root", "twin a", "twin b"], "pages of {limit}");
        assert!(!last.complete && gaps.len() == 1 && reasons(&gaps).contains("threads you follow"));
    }
    let latest = Query { room: Some("room-id".into()), unsent: true, limit: 2, ..Default::default() };
    let answer = reader.read(&latest, BUDGET).await.unwrap();
    assert_eq!(texts(&answer), ["also here", "waiting"]);
    assert_eq!(answer.messages[1].row.outbox_status.as_deref(), Some("pending"));
    assert_eq!(std::fs::read(&path).unwrap(), before);

    info.native = Some(Identity { instance_id: "another".into(), data_epoch: "fixture-epoch".into() });
    let moved = Reader::open(info, &dir.path().join("none.sqlite"), no_key()).unwrap().rooms().await.unwrap_err();
    assert!(moved.to_string().contains("identity"));
}

#[tokio::test]
async fn whatsapp_is_read_from_the_state_its_engine_holds() {
    use base64::Engine;
    use rv_whatsapp_engine::vault::Vault;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.bin");
    let key = [7u8; 32];
    let (held, _) = Vault::open(&path, &key).unwrap();
    let chat = "33600000000@s.whatsapp.net";
    let message = |id: &str, ts: i64, mine: bool| {
        let id = format!("{chat}/{id}");
        let sender = if mine { "me" } else { chat };
        (
            id.clone(),
            json!({"id": id, "chat": chat, "name": "Ana", "sender": sender, "author": "Ana", "text": id, "ts": ts, "mine": mine}),
        )
    };
    let messages: serde_json::Map<String, Value> =
        [message("a", DAY - 100, false), message("b", DAY, false), message("c", DAY + 50, true)].into_iter().collect();
    let projection =
        json!({"messages": messages, "reactions": {}, "chat_names": {}, "avatars": {}, "unread": {chat: 1}});
    held.seal(&serde_json::to_vec(&json!({"version": 1, "backend": {}, "projection": projection})).unwrap()).unwrap();
    let before = std::fs::read(&path).unwrap();

    let info = account(&format!("{}ab12", rv_core::whatsapp::SCHEME));
    let keys: KeySource = Arc::new(move |entry, has_state| {
        assert!(entry.contains("ab12") && has_state, "a missing key is never made up");
        Box::pin(async move { Ok(base64::engine::general_purpose::STANDARD.encode(key)) })
    });
    let mut reader = Reader::open(info.clone(), &path, keys.clone()).unwrap();
    let (rooms, _) = reader.rooms().await.unwrap();
    assert_eq!((rooms[0].name.as_str(), rooms[0].last_ts, rooms[0].unread), ("+33600000000", DAY + 50, 1));
    let bounded = Query { until: Some(DAY + 60), ..since(DAY, 1) };
    let (said, gaps, last) = walk(&mut reader, bounded).await;
    assert_eq!(said, [format!("{chat}/c"), format!("{chat}/b")]);
    assert!(!last.complete && reasons(&gaps).contains("WhatsApp gives older messages"));
    let inside = Query { room: Some(chat.into()), until: Some(DAY + 60), mine: true, ..since(DAY - 100, 9) };
    let answer = reader.read(&inside, BUDGET).await.unwrap();
    assert_eq!((texts(&answer), answer.complete), (vec![format!("{chat}/c").as_str()], true));
    assert_eq!(reader.search(chat, "/B").await.unwrap().len(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let old = std::time::SystemTime::now() - Duration::from_secs(600);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
    let mut reader = Reader::open(info.clone(), &path, keys.clone()).unwrap();
    let recent = Query { room: Some(chat.into()), ..since(chrono::Utc::now().timestamp_millis() - 1000, 9) };
    let answer = reader.read(&recent, BUDGET).await.unwrap();
    assert!(answer.messages.is_empty() && reasons(&answer.gaps).contains("last saved"));
    let missing = Reader::open(info, &dir.path().join("none.bin"), keys).unwrap().rooms().await.unwrap_err();
    assert!(matches!(missing, Fault::Unavailable(_)));
}
