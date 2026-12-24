//! A saved Slack account against a fake Web API: sign-in and its secret, the
//! refusals that end a session, the conversation list, the history paged by
//! exact `ts`, threads, and a session that never speaks another server's API.
mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use common::{FakeHttp, Request, Response, dropped, respond};
use rv_core::rest::{RestClient, is_token_rejected};
use rv_core::session::{Session, SessionEvent, SessionInfo};
use rv_core::slack::sync::SlackSync;
use rv_core::slack::{METHODS, SlackAccount};
use rv_core::store::Store;
use serde_json::{Value, json};
use zeroize::Zeroizing;

const TOKEN: &str = "xoxc-000-synthetic";
const COOKIE: &str = "xoxd-synthetic%2Fbytes%3D%3D";

fn form(request: &Request) -> HashMap<String, String> {
    url::form_urlencoded::parse(request.body.as_bytes()).into_owned().collect()
}

fn method(request: &Request) -> &str {
    request.path().trim_start_matches("/api/")
}

fn ok(body: Value) -> Response {
    let mut body = body;
    body["ok"] = json!(true);
    respond(200, &body.to_string())
}

fn auth() -> Response {
    ok(json!({"url": "https://t000.slack.com/", "team": "Team", "user": "me", "team_id": "T000", "user_id": "U000"}))
}

fn user(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name, "profile": {"display_name": name.to_uppercase(), "image_72": format!("https://avatars.example.test/{id}.png")}})
}

fn sync(server: &FakeHttp) -> (Arc<Store>, SlackSync) {
    let store = Arc::new(Store::in_memory().unwrap());
    let rest = RestClient::slack(server.url.clone(), Zeroizing::new(COOKIE.to_owned()));
    rest.set_credentials(Some(rv_core::rest::Credentials { auth_token: TOKEN.into(), user_id: "U000".into() }));
    (store.clone(), SlackSync::new(store, rest, "U000", "me"))
}

#[tokio::test]
async fn sign_in_checks_the_identity_and_the_secret_round_trips() {
    let server = FakeHttp::start(|_| auth()).await;
    let info = rv_core::slack::login_at(&server.url, TOKEN, COOKIE, None).await.unwrap();
    assert_eq!(
        (info.base_url.as_str(), info.user_id.as_str(), info.username.as_str()),
        ("https://t000.slack.com", "U000", "me")
    );
    let account = info.slack.clone().unwrap();
    assert_eq!((account.team_id.as_str(), account.cookie.as_str()), ("T000", COOKIE));
    let request = &server.requests()[0];
    assert_eq!((request.method.as_str(), request.path()), ("POST", "/api/auth.test"));
    assert_eq!(request.headers["authorization"], format!("Bearer {TOKEN}"));
    assert_eq!(request.headers["cookie"], format!("d={COOKIE}"));
    assert!(request.headers["content-type"].starts_with("application/x-www-form-urlencoded"));

    assert_eq!(info.genre(), "slack");
    let secret = info.secret();
    assert_eq!(SessionInfo::from_secret(&secret), Some(info.clone()));
    assert!(!format!("{info:?}").contains(COOKIE) && !format!("{info:?}").contains(TOKEN));
    for (key, value) in [
        ("baseUrl", json!("https://t000.slack.com.evil.test")),
        ("baseUrl", json!("http://t000.slack.com")),
        ("slackCookie", json!("xoxd-a; b=c")),
        ("slackTeamId", json!("t000")),
        ("authToken", json!("xoxb-bot")),
    ] {
        let mut forged = secret.clone();
        forged[key] = value;
        assert!(SessionInfo::from_secret(&forged).is_none(), "{key}");
    }

    let mismatch = rv_core::slack::login_at(&server.url, TOKEN, COOKIE, Some(("T999", "U000"))).await.unwrap_err();
    assert_eq!(mismatch.error.as_deref(), Some("identity_mismatch"));
    let before = server.requests().len();
    let refused = rv_core::slack::login_at(&server.url, "xoxp-not-a-session", COOKIE, None).await.unwrap_err();
    assert_eq!(refused.error.as_deref(), Some("invalid_credentials"));
    assert_eq!(server.requests().len(), before, "nothing leaves for malformed credentials");
}

#[tokio::test]
async fn only_slack_refusals_end_a_session() {
    for code in ["not_authed", "invalid_auth", "token_expired", "token_revoked", "account_inactive"] {
        let server = FakeHttp::start(move |_| respond(200, &json!({"ok": false, "error": code}).to_string())).await;
        let error = rv_core::slack::login_at(&server.url, TOKEN, COOKIE, None).await.unwrap_err();
        assert!(is_token_rejected(&error), "{code}");
    }
    let answers: [fn() -> Response; 5] = [
        || respond(200, "<html>Sign in</html>"),
        || respond(503, r#"{"ok":false,"error":"invalid_auth"}"#),
        || respond(401, r#"{"message":"Unauthorized"}"#),
        || respond(200, r#"{"ok":false,"error":"channel_not_found"}"#),
        dropped,
    ];
    for answer in answers {
        let server = FakeHttp::start(move |_| answer()).await;
        let error = rv_core::slack::login_at(&server.url, TOKEN, COOKIE, None).await.unwrap_err();
        assert!(!is_token_rejected(&error), "{error:?}");
    }

    let limited = FakeHttp::queue(vec![
        Response { status: 429, headers: vec![("Retry-After".into(), "1".into())], ..Default::default() },
        auth(),
    ])
    .await;
    rv_core::slack::login_at(&limited.url, TOKEN, COOKIE, None).await.unwrap();
    assert_eq!(limited.requests().len(), 2, "one retry after the rate limit");

    let revoked = FakeHttp::start(|_| respond(200, r#"{"ok":false,"error":"token_revoked"}"#)).await;
    let dir = tempfile::tempdir().unwrap();
    let session = Session::start(info(&revoked), &dir.path().join("slack.sqlite")).unwrap();
    let mut events = session.events();
    session.reconnect_now();
    let expired = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(SessionEvent::Expired) = events.recv().await {
                return;
            }
        }
    })
    .await;
    assert!(expired.is_ok(), "a revoked token signs the session out");
    session.shutdown();
    session.store.close();
}

fn info(server: &FakeHttp) -> SessionInfo {
    SessionInfo {
        base_url: server.url.to_string().trim_end_matches('/').to_owned(),
        user_id: "U000".into(),
        username: "me".into(),
        auth_token: TOKEN.into(),
        native: None,
        mattermost: None,
        slack: Some(SlackAccount { team_id: "T000".into(), cookie: Zeroizing::new(COOKIE.into()) }),
        teams: None,
    }
}

fn workspace(request: &Request) -> Response {
    let form = form(request);
    match method(request) {
        "auth.test" => auth(),
        "rtm.connect" => respond(200, r#"{"ok":false,"error":"missing_scope"}"#),
        "saved.list" => ok(json!({"saved_items": []})),
        "users.getPresence" => ok(json!({"presence": "active"})),
        "emoji.list" => {
            ok(json!({"emoji": {"issou": "https://emoji.slack-edge.com/T000/issou/a.png", "ris": "alias:issou"}}))
        }
        "chat.postMessage" => {
            let ts = "1700000500.000001";
            ok(json!({"channel": form["channel"], "ts": ts,
                "message": {"type": "message", "user": "U000", "text": form["text"], "ts": ts, "client_msg_id": form["client_msg_id"]}}))
        }
        "chat.update" => ok(json!({"channel": form["channel"], "ts": form["ts"],
            "message": {"type": "message", "user": "U000", "text": form["text"], "edited": {"ts": "1700000600.000000"}}})),
        "chat.delete" | "reactions.add" | "conversations.mark" => ok(json!({})),
        "pins.add" | "saved.add" | "users.setPresence" | "users.profile.set" => ok(json!({})),
        "pins.remove" => respond(200, r#"{"ok":false,"error":"no_pin"}"#),
        "pins.list" => ok(json!({"items": [{"type": "message", "created_by": "U000",
            "message": {"ts": "1700000300.000100", "user": "U001", "text": "pinned", "pinned_to": ["C001"]}}]})),
        "search.messages" => ok(json!({"messages": {"total": 2, "matches": [
            {"type": "message", "ts": "1700000300.000100", "user": "U001", "text": "a needle", "channel": {"id": "C001"}},
            {"type": "message", "ts": "1700000301.000100", "user": "U001", "text": "elsewhere", "channel": {"id": "C002"}},
        ]}})),
        "reactions.remove" => respond(200, r#"{"ok":false,"error":"no_reaction"}"#),
        "users.list" => match form.get("cursor").map(String::as_str) {
            None => ok(json!({
                "members": [user("U000", "me"), user("U001", "alice"),
                    {"id": "B001", "name": "alertbot", "is_bot": true, "profile": {"real_name": "Alerts"}}],
                "response_metadata": {"next_cursor": "people2"},
            })),
            Some("people2") => ok(json!({
                "members": [user("U002", "bob"), {"id": "U003", "name": "alan", "deleted": true, "profile": {}},
                    {"id": "U004", "name": "zed", "profile": {"real_name": "Alice Zed"}}],
                "response_metadata": {"next_cursor": ""},
            })),
            Some(other) => panic!("unexpected cursor {other}"),
        },
        "conversations.open" => match form["users"].as_str() {
            "U001" => ok(json!({"channel": {"id": "D001"}})),
            "U001,U002" => ok(json!({"channel": {"id": "G001"}})),
            other => panic!("unexpected users {other}"),
        },
        "users.conversations" => match form.get("cursor").map(String::as_str) {
            None => ok(json!({
                "channels": [
                    {"id": "C001", "name": "general", "is_channel": true, "updated": 1_700_000_000_000_i64},
                    {"id": "D001", "is_im": true, "user": "U001"},
                ],
                "response_metadata": {"next_cursor": "page2"},
            })),
            Some("page2") => ok(json!({
                "channels": [
                    {"id": "G001", "is_mpim": true, "name": "mpdm-me--alice--bob-1"},
                    {"id": "C002", "name": "ops", "is_private": true},
                ],
                "response_metadata": {"next_cursor": ""},
            })),
            Some(other) => panic!("unexpected cursor {other}"),
        },
        "client.counts" => ok(json!({
            "channels": [
                {"id": "C001", "has_unreads": true, "mention_count": 2, "latest": "1700000300.000100", "last_read": "1700000100.000000"},
                {"id": "C002", "has_unreads": false, "mention_count": 0, "latest": "1700000100.000000"},
            ],
            "mpims": [{"id": "G001", "has_unreads": true, "mention_count": 0, "latest": "1700000200.000000"}],
            "ims": [{"id": "D001", "has_unreads": false, "mention_count": 0, "latest": "1700000250.000000"}],
        })),
        "conversations.history" => {
            let channel = form["channel"].clone();
            ok(
                json!({"messages": [{"ts": "1700000300.000100", "user": "U001", "text": format!("newest in {channel} <@U002>")}], "has_more": false}),
            )
        }
        "users.info" => {
            let id = form["user"].clone();
            let name = match id.as_str() {
                "U000" => "me",
                "U001" => "alice",
                "U002" => "bob",
                _ => return respond(200, r#"{"ok":false,"error":"user_not_found"}"#),
            };
            ok(json!({"user": user(&id, name)}))
        }
        other => panic!("unexpected method {other}"),
    }
}

#[tokio::test]
async fn the_list_pages_by_cursor_and_maps_counts() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let rooms: HashMap<String, _> = store.rooms().into_iter().map(|r| (r.rid.clone(), r)).collect();
    assert_eq!(rooms.len(), 4);
    let general = &rooms["C001"];
    assert_eq!((general.kind.as_str(), general.unread, general.mentions, general.alert), ("c", 2, 2, true));
    assert_eq!(general.last_message.as_deref(), Some("newest in C001 @bob"));
    assert_eq!(general.last_ts, 1_700_000_300_000);
    assert_eq!((rooms["C002"].kind.as_str(), rooms["C002"].unread, rooms["C002"].alert), ("p", 0, false));
    let group = &rooms["G001"];
    assert_eq!((group.kind.as_str(), group.unread, group.alert), ("d", 1, true));
    let dm = &rooms["D001"];
    assert_eq!((dm.kind.as_str(), dm.dm_other_uid.as_deref()), ("d", Some("U001")));
    let pages: Vec<Option<String>> = server
        .requests()
        .iter()
        .filter(|r| method(r) == "users.conversations")
        .map(|r| form(r).get("cursor").cloned())
        .collect();
    assert_eq!(pages, [None, Some("page2".to_owned())]);
    assert!(server.requests().iter().filter(|r| method(r) == "conversations.history").all(|r| form(r)["limit"] == "1"));

    let looping = FakeHttp::start(|r| match method(r) {
        "users.conversations" => ok(json!({"channels": [], "response_metadata": {"next_cursor": "again"}})),
        _ => ok(json!({})),
    })
    .await;
    let (_, sync) = self::sync(&looping);
    assert!(sync.catch_up_global().await.is_err(), "a repeated cursor is a loop, not a list");
}

/// An Enterprise Grid workspace, whose people cannot list their conversations.
fn grid(request: &Request) -> Response {
    let form = form(request);
    match method(request) {
        "users.conversations" => respond(200, r#"{"ok":false,"error":"enterprise_is_restricted"}"#),
        "client.userBoot" => ok(json!({
            "channels": [{"id": "C001", "name": "general", "is_channel": true}, {"id": "C002", "name": "old", "is_archived": true}],
            "ims": [{"id": "D001", "user": "U001", "is_open": true}],
        })),
        "client.dms" => {
            assert_eq!((form["include_closed"].as_str(), form["include_channel"].as_str()), ("true", "true"));
            match form.get("cursor").map(String::as_str) {
                None => ok(json!({
                    "ims": [{"id": "D001", "channel": {"id": "D001", "user": "U001"}}],
                    "response_metadata": {"next_cursor": "older"},
                })),
                Some("older") => {
                    ok(json!({"ims": [{"id": "D002", "channel": {"id": "D002", "user": "U002", "is_open": false}}]}))
                }
                Some(other) => panic!("unexpected cursor {other}"),
            }
        }
        _ => workspace(request),
    }
}

#[tokio::test]
async fn a_direct_conversation_closed_in_slack_leaves_the_list_until_its_next_message() {
    let closed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let told = closed.clone();
    let server = FakeHttp::start(move |r| match method(r) {
        "client.userBoot" if told.load(std::sync::atomic::Ordering::SeqCst) => ok(json!({"channels": [], "ims": []})),
        "client.userBoot" => ok(json!({"channels": [], "ims": [{"id": "D001", "user": "U001", "is_open": true}]})),
        "client.counts" => ok(json!({"channels": [], "mpims": [], "ims": []})),
        _ => workspace(r),
    })
    .await;
    let (store, sync) = sync(&server);
    let listed = || store.rooms().iter().any(|r| r.rid == "D001");
    sync.catch_up_global().await.unwrap();
    assert!(listed());
    sync.apply_event("im_close", &json!({"type": "im_close", "user": "U000", "channel": "D001"})).await;
    assert!(!listed());
    closed.store(true, std::sync::atomic::Ordering::SeqCst);
    sync.catch_up_global().await.unwrap();
    assert!(!listed(), "still closed after a reconnection");
    let message =
        json!({"type": "message", "channel": "D001", "user": "U001", "ts": "1700000900.000100", "text": "hi"});
    sync.apply_event("message", &message).await;
    assert!(listed());
    sync.apply_event("im_marked", &json!({"channel": "D001", "ts": "1700000900.000100", "unread_count_display": 0}))
        .await;
    assert!(listed(), "read, and open again");
}

#[tokio::test]
async fn a_restricted_grid_roster_keeps_closed_direct_conversations_off_the_list() {
    let server = FakeHttp::start(grid).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let mut rooms: Vec<_> =
        store.rooms().into_iter().map(|r| (r.rid.clone(), r.kind.clone(), r.dm_other_uid.clone())).collect();
    rooms.sort();
    let row = |rid: &str, kind: &str, uid: Option<&str>| (rid.to_owned(), kind.to_owned(), uid.map(str::to_owned));
    assert_eq!(rooms, [row("C001", "c", None), row("D001", "d", Some("U001"))]);
    let message =
        json!({"type": "message", "channel": "D002", "user": "U002", "ts": "1700000900.000100", "text": "hi"});
    sync.apply_event("message", &message).await;
    assert!(
        store.rooms().iter().any(|r| r.rid == "D002" && r.dm_other_uid.as_deref() == Some("U002")),
        "known all along"
    );

    let without_ims = FakeHttp::start(|r| match method(r) {
        "client.userBoot" => ok(json!({"channels": []})),
        _ => grid(r),
    })
    .await;
    let (_, sync) = self::sync(&without_ims);
    assert!(sync.catch_up_global().await.is_err(), "a list without its direct conversations is incomplete");
}

/// 120 messages, two by two in the same millisecond, newest first, honouring
/// `latest`, `oldest` and `inclusive` the way Slack does.
fn channel_history(request: &Request) -> Response {
    let all: Vec<String> =
        (0..120).rev().map(|i| format!("{}.{:06}", 1_700_000_000 + i / 2, 100 + (i % 2) * 800)).collect();
    let form = form(request);
    let inclusive = form.get("inclusive").is_some_and(|v| v == "true");
    let key = |ts: &str| ts.replace('.', "").parse::<u64>().unwrap();
    let within: Vec<&String> = all
        .iter()
        .filter(|ts| match form.get("latest") {
            Some(l) => key(ts) < key(l) || (inclusive && key(ts) == key(l)),
            None => true,
        })
        .filter(|ts| match form.get("oldest") {
            Some(o) => key(ts) > key(o) || (inclusive && key(ts) == key(o)),
            None => true,
        })
        .collect();
    let limit: usize = form.get("limit").and_then(|l| l.parse().ok()).unwrap_or(100);
    let page: Vec<Value> = within.iter().take(limit).map(|ts| json!({"ts": ts, "user": "U001", "text": ts})).collect();
    ok(json!({"messages": page, "has_more": within.len() > limit}))
}

#[tokio::test]
async fn history_pages_back_by_the_exact_ts() {
    let server = FakeHttp::start(|r| match method(r) {
        "users.info" => ok(json!({"user": user("U001", "alice")})),
        _ => channel_history(r),
    })
    .await;
    let (store, sync) = sync(&server);
    let first = sync.load_history("C001", None).await.unwrap();
    assert_eq!(first.count, 50);
    let second = sync.load_history("C001", first.oldest_ts).await.unwrap();
    assert_eq!(second.count, 50);
    let third = sync.load_history("C001", second.oldest_ts).await.unwrap();
    assert_eq!(third.count, 20);
    let stored = store.messages("C001", 1000);
    assert_eq!(stored.len(), 120, "no twin of a millisecond is lost at a page edge");
    assert_eq!(stored[0].id, "C001:1700000000.000100");
    assert_eq!(stored[1].id, "C001:1700000000.000900", "the same millisecond, ordered by id");
    let bounds: Vec<(Option<String>, Option<String>)> = server
        .requests()
        .iter()
        .filter(|r| method(r) == "conversations.history")
        .map(|r| (form(r).get("latest").cloned(), form(r).get("inclusive").cloned()))
        .collect();
    assert_eq!(bounds[1], (Some("1700000035.000100".to_owned()), None));
    assert_eq!(bounds[2], (Some("1700000010.000100".to_owned()), None));

    let (_, fresh) = self::sync(&server);
    fresh.load_history("C001", Some(1_700_000_010_000)).await.unwrap();
    let last = server.requests().into_iter().rev().find(|r| method(r) == "conversations.history").unwrap();
    assert_eq!(form(&last)["latest"], "1700000010.000999");
    assert_eq!(form(&last)["inclusive"], "true");

    let before = server.requests().len();
    sync.catch_up_room("C001").await.unwrap();
    let reads: Vec<Option<String>> =
        server.requests()[before..].iter().map(|r| form(r).get("oldest").cloned()).collect();
    assert_eq!(reads, [None], "the newest page reaches what is stored: nothing else to read");
    let (store, behind) = self::sync(&server);
    behind.load_history("C001", Some(1_700_000_010_000)).await.unwrap();
    let before = server.requests().len();
    behind.catch_up_room("C001").await.unwrap();
    let reads: Vec<Option<String>> =
        server.requests()[before..].iter().map(|r| form(r).get("oldest").cloned()).collect();
    assert_eq!(reads, [None, Some("1700000010.000900".to_owned())], "a gap is filled from the newest stored ts");
    assert_eq!(store.messages("C001", 1000).len(), 72);
}

/// A server whose room and thread hold `left`, `limited` when it holds some back.
async fn holding(left: Vec<Value>, limited: bool) -> FakeHttp {
    FakeHttp::start(move |r| match method(r) {
        "conversations.history" | "conversations.replies" => {
            let form = form(r);
            let below = |m: &Value| form.get("latest").is_none_or(|l| m["ts"].as_str().unwrap() < l.as_str());
            let page: Vec<Value> = left.iter().filter(|m| below(m)).cloned().collect();
            ok(json!({"messages": page, "has_more": false, "is_limited": limited}))
        }
        _ => workspace(r),
    })
    .await
}

fn said(ts: &str, more: Value) -> Value {
    let mut message = json!({"type": "message", "channel": "C002", "ts": ts, "user": "U001", "text": ts});
    more.as_object().unwrap().iter().for_each(|(k, v)| message[k] = v.clone());
    message
}

const TIMES: [&str; 4] = ["1700000401.000000", "1700000402.000000", "1700000403.000000", "1700000404.000000"];

#[tokio::test]
async fn what_was_deleted_while_away_leaves_with_the_next_page() {
    let left = vec![
        said(TIMES[2], json!({"text": "edited", "edited": {"ts": "1700000500.000000"}})),
        said(TIMES[1], json!({"subtype": "tombstone", "thread_ts": TIMES[1], "text": "This message was deleted."})),
        said(TIMES[0], json!({})),
    ];
    for by_catch_up in [true, false] {
        let server = holding(left.clone(), false).await;
        let (store, sync) = sync(&server);
        for ts in TIMES {
            sync.ingest_one("C002", &said(ts, json!({}))).await;
        }
        sync.ingest_one("C002", &said("1700000100.000000", json!({}))).await;
        if by_catch_up {
            sync.catch_up_room("C002").await.unwrap();
        } else {
            sync.load_history("C002", None).await.unwrap();
        }
        assert_eq!(
            texts(&store, "C002"),
            ["1700000100.000000", TIMES[0], "edited"],
            "older than the page: not its business (catch-up: {by_catch_up})"
        );
    }
}

#[tokio::test]
async fn a_page_slack_cut_short_deletes_nothing_and_a_bound_spares_what_is_newer() {
    let limited = holding(vec![said(TIMES[0], json!({}))], true).await;
    let (store, sync) = self::sync(&limited);
    for ts in TIMES {
        sync.ingest_one("C002", &said(ts, json!({}))).await;
    }
    sync.load_history("C002", None).await.unwrap();
    assert_eq!(texts(&store, "C002"), TIMES);

    let whole = holding(vec![said(TIMES[0], json!({}))], false).await;
    let (store, sync) = self::sync(&whole);
    for ts in TIMES {
        sync.ingest_one("C002", &said(ts, json!({}))).await;
    }
    sync.load_history("C002", Some(1_700_000_403_000)).await.unwrap();
    assert_eq!(texts(&store, "C002"), [TIMES[0], TIMES[2], TIMES[3]]);
}

#[tokio::test]
async fn a_reply_deleted_while_away_leaves_its_thread() {
    let reply = json!({"thread_ts": TIMES[0]});
    let server = holding(vec![said(TIMES[0], reply.clone()), said(TIMES[2], reply.clone())], false).await;
    let (store, sync) = sync(&server);
    for ts in TIMES {
        sync.ingest_one("C002", &said(ts, reply.clone())).await;
    }
    let root = format!("C002:{}", TIMES[0]);
    sync.load_thread(&root).await.unwrap();
    let kept: Vec<String> = store.thread_messages(&root).into_iter().filter_map(|m| m.text).collect();
    assert_eq!(kept, [TIMES[0], TIMES[2]]);
}

#[tokio::test]
async fn deleting_a_message_that_has_replies_takes_its_words_away() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    for ts in [TIMES[0], TIMES[1]] {
        sync.apply_event("message", &said(ts, json!({}))).await;
    }
    let tombstone =
        said(TIMES[0], json!({"subtype": "tombstone", "thread_ts": TIMES[0], "text": "This message was deleted."}));
    let gone = json!({"type": "message", "subtype": "message_changed", "channel": "C002", "ts": TIMES[2], "message": tombstone});
    assert!(sync.apply_event("message", &gone).await.is_none());
    assert_eq!(texts(&store, "C002"), [TIMES[1]]);
}

#[tokio::test]
async fn a_reply_in_my_thread_notifies_until_i_leave_it() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let mut second = 0;
    let mut reply = |root: &str, more: Value| {
        second += 1;
        let mut frame = said(&format!("1700000{}.000000", 500 + second), json!({"thread_ts": root}));
        more.as_object().unwrap().iter().for_each(|(k, v)| frame[k] = v.clone());
        frame
    };
    sync.apply_event("message", &said(TIMES[0], json!({"user": "U000"}))).await;
    let heard = sync.apply_event("message", &reply(TIMES[0], json!({}))).await.expect("a reply to my message");
    assert_eq!(heard.for_me, Some(true));
    assert_eq!(room(&store, "C002").unread, 0, "the room itself stays read, as Slack counts it");
    let started = reply("1700000001.000000", json!({"parent_user_id": "U000"}));
    assert!(sync.apply_event("message", &started).await.is_some(), "my root is not stored, Slack names its author");

    let others = reply(TIMES[1], json!({}));
    assert!(sync.apply_event("message", &others).await.is_none(), "a thread I have nothing to do with");
    sync.apply_event("message", &reply(TIMES[1], json!({"user": "U000"}))).await;
    assert!(sync.apply_event("message", &reply(TIMES[1], json!({}))).await.is_some(), "I wrote in it");

    let followed = |name: &str| json!({"type": name, "subscription": {"type": "thread", "channel": "C002", "thread_ts": TIMES[1]}});
    sync.apply_event("thread_unsubscribed", &followed("thread_unsubscribed")).await;
    assert!(sync.apply_event("message", &reply(TIMES[1], json!({}))).await.is_none(), "I left it");
    sync.apply_event("thread_subscribed", &followed("thread_subscribed")).await;
    assert!(sync.apply_event("message", &reply(TIMES[1], json!({}))).await.is_some());
}

#[tokio::test]
async fn a_muted_room_counts_its_mentions_only_and_follows_a_change_elsewhere() {
    let muted = Arc::new(std::sync::Mutex::new("C002".to_owned()));
    let told = muted.clone();
    let server = FakeHttp::start(move |r| match method(r) {
        "users.prefs.get" => ok(json!({"prefs": {"muted_channels": *told.lock().unwrap()}})),
        _ => workspace(r),
    })
    .await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    assert_eq!(store.room_notifications("C002"), (None, true));
    assert_eq!(store.room_notifications("C001"), (None, false));
    sync.apply_event("message", &said(TIMES[0], json!({}))).await;
    assert_eq!((room(&store, "C002").unread, room(&store, "C002").alert), (0, false));
    sync.apply_event("message", &said(TIMES[1], json!({"text": "<@U000>"}))).await;
    assert_eq!((room(&store, "C002").unread, room(&store, "C002").mentions), (1, 1));

    "C001".clone_into(&mut muted.lock().unwrap());
    sync.apply_event("pref_change", &json!({"type": "pref_change", "name": "sidebar_theme"})).await;
    assert!(store.room_notifications("C002").1, "another preference");
    sync.apply_event("pref_change", &json!({"type": "pref_change", "name": "muted_channels"})).await;
    assert_eq!((store.room_notifications("C002").1, store.room_notifications("C001").1), (false, true));
}

#[tokio::test]
async fn joins_and_leaves_are_shown_and_leave_the_room_read() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    for (ts, subtype) in TIMES.iter().zip(["channel_join", "channel_leave", "group_join", "group_leave"]) {
        let frame = said(ts, json!({"subtype": subtype, "text": "<@U000> has joined the channel"}));
        assert!(sync.apply_event("message", &frame).await.is_none(), "{subtype}");
    }
    assert_eq!((room(&store, "C002").unread, room(&store, "C002").alert), (0, false));
    assert_eq!(store.messages("C002", 50).len(), 4);
}

#[tokio::test]
async fn a_room_left_archived_or_renamed_elsewhere_follows_at_once() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let renamed = json!({"type": "channel_rename", "channel": {"id": "C001", "name": "lounge", "created": 1}});
    sync.apply_event("channel_rename", &renamed).await;
    assert_eq!(room(&store, "C001").name, "lounge");
    assert!(room(&store, "C001").last_message.is_some(), "its preview stays");
    sync.apply_event("channel_archive", &json!({"type": "channel_archive", "channel": "C001", "user": "U001"})).await;
    sync.apply_event("group_left", &json!({"type": "group_left", "channel": "C002"})).await;
    assert!(store.rooms().iter().all(|r| r.rid != "C001" && r.rid != "C002"));
}

#[tokio::test]
async fn a_group_i_am_in_mentions_me_by_its_handle() {
    let server = FakeHttp::start(|r| match method(r) {
        "usergroups.list" => ok(json!({"usergroups": [
            {"id": "S001", "handle": "devs", "users": ["U000", "U001"]}, {"id": "S002", "handle": "ops", "users": ["U001"]}]})),
        _ => workspace(r),
    })
    .await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let heard = sync.apply_event("message", &said(TIMES[0], json!({"text": "<!subteam^S001> ship it"}))).await.unwrap();
    assert_eq!((heard.message.text.as_deref(), heard.for_me), (Some("@devs ship it"), Some(true)));
    let heard = sync.apply_event("message", &said(TIMES[1], json!({"text": "<!subteam^S002> look"}))).await.unwrap();
    assert_eq!((heard.message.text.as_deref(), heard.for_me), (Some("@ops look"), Some(false)));
    assert_eq!(room(&store, "C002").mentions, 1);
    assert_eq!(server.requests().iter().filter(|r| method(r) == "usergroups.list").count(), 1);
}

#[tokio::test]
async fn a_file_slack_only_names_is_read_before_it_is_shown() {
    let server = FakeHttp::start(|r| match (method(r), form(r).get("file").map(String::as_str)) {
        ("files.info", Some("F001")) => {
            ok(json!({"file": {"id": "F001", "name": "plan.pdf", "mimetype": "application/pdf",
            "size": 9, "url_private": "https://files.slack.com/plan.pdf"}}))
        }
        ("files.info", _) => ok(json!({"ok": false, "error": "file_not_found"})),
        _ => workspace(r),
    })
    .await;
    let (store, sync) = sync(&server);
    let stub = |id: &str| json!({"id": id, "mode": "file_access", "file_access": "check_file_info"});
    let shared = said(TIMES[0], json!({"text": "", "files": [stub("F001"), stub("F002")]}));
    sync.ingest_one("C002", &shared).await;
    let shown = store.messages("C002", 5)[0].attachments.clone().unwrap();
    let shown: Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(shown[0]["title"], "plan.pdf");
    assert_eq!(shown[0]["title_link"], "https://files.slack.com/plan.pdf");
    assert_eq!(shown[1], json!({"title": "Shared file"}));
}

#[tokio::test]
async fn a_thread_keeps_one_root() {
    let root = json!({"ts": "1700000000.000100", "thread_ts": "1700000000.000100", "user": "U001", "text": "root", "reply_count": 3, "latest_reply": "1700000003.000000"});
    let reply = |n: i64| json!({"ts": format!("170000000{n}.000000"), "thread_ts": "1700000000.000100", "user": "U001", "text": format!("reply {n}")});
    let server = FakeHttp::start(move |r| match method(r) {
        "users.info" => ok(json!({"user": user("U001", "alice")})),
        "conversations.replies" => match form(r).get("cursor").map(String::as_str) {
            None => ok(json!({"messages": [root, reply(1), reply(2)], "has_more": true, "response_metadata": {"next_cursor": "more"}})),
            Some(_) => ok(json!({"messages": [root, reply(3)], "has_more": false})),
        },
        other => panic!("unexpected method {other}"),
    })
    .await;
    let (store, sync) = sync(&server);
    sync.load_thread("C001:1700000000.000100").await.unwrap();
    let thread = store.thread_messages("C001:1700000000.000100");
    assert_eq!(thread.len(), 4);
    assert_eq!(thread.iter().filter(|m| m.id == "C001:1700000000.000100").count(), 1);
    assert!(
        thread
            .iter()
            .filter(|m| m.id != "C001:1700000000.000100")
            .all(|m| m.thread_id.as_deref() == Some("C001:1700000000.000100"))
    );
    assert_eq!(thread[0].thread_count, 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slack_session_speaks_only_slack() {
    let server = FakeHttp::start(workspace).await;
    let dir = tempfile::tempdir().unwrap();
    let session = Session::start(info(&server), &dir.path().join("slack.sqlite")).unwrap();
    let s = session.clone();
    tokio::time::timeout(Duration::from_secs(10), async {
        while s.store.rooms().len() < 4 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the catch-up lists the rooms, socket or not");
    assert!(server.requests().iter().any(|r| method(r) == "rtm.connect"), "the live socket is asked for");
    assert!(s.room_info("C001").await.is_ok());
    assert!(s.open_room("C001", "c").await.is_ok());
    assert!(s.react("C001:1700000300.000100", ":+1:", true).await.is_ok());
    assert!(s.react("C001:1700000300.000100", ":+1:", false).await.is_ok(), "no_reaction is the wanted state");
    assert!(s.edit("C001", "C001:1700000300.000100", "**x**").await.is_ok());
    assert!(s.delete("C001", "C001:1700000300.000100").await.is_ok());
    assert!(s.pin("C001:1700000300.000100").await.is_ok());
    assert!(s.unpin("C001:1700000300.000100").await.is_ok(), "no_pin is the wanted state");
    let pinned = s.marked("C001", false).await.unwrap();
    assert!(pinned.len() == 1 && pinned[0].pinned, "pinned_to names the room");
    assert!(s.star("C001:1700000300.000100", true).await.is_ok());
    assert!(s.store.messages_by_id(&["C001:1700000300.000100".to_owned()])[0].starred_by("U000"), "saved is my star");
    let saved = server.requests().into_iter().find(|r| method(r) == "saved.add").unwrap();
    assert_eq!((form(&saved)["item_id"].as_str(), form(&saved)["ts"].as_str()), ("C001", "1700000300.000100"));
    let found = s.search("C001", "needle").await.unwrap();
    assert_eq!(found.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["C001:1700000300.000100"], "this room only");
    let search = server.requests().into_iter().find(|r| method(r) == "search.messages").unwrap();
    assert_eq!(form(&search)["query"], "needle in:<#C001>");
    assert!(s.set_status("busy", "lunch").await.is_ok());
    let presence = server.requests().into_iter().find(|r| method(r) == "users.setPresence").unwrap();
    assert_eq!(form(&presence)["presence"], "away", "Slack has no busy");
    assert!(server.requests().iter().any(|r| method(r) == "users.profile.set" && form(r)["profile"].contains("lunch")));
    assert!(s.set_favorite("C001", true).await.is_err());
    assert!(s.me().await.is_err());
    let found = s.spotlight("AL").await.unwrap();
    let people: Vec<String> = found
        .iter()
        .map(|f| match f {
            rv_core::rooms::Found::User { username, .. } => username.clone(),
            rv_core::rooms::Found::Room { name, .. } => name.clone(),
        })
        .collect();
    assert_eq!(people, ["alice", "zed"], "real names match; bots and deactivated accounts do not");
    assert!(s.spotlight("bo").await.is_ok());
    let lists = server.requests().iter().filter(|r| method(r) == "users.list").count();
    assert_eq!(lists, 2, "the people are read once, every page");
    assert_eq!(s.open_dm("alice").await.unwrap(), "D001");
    assert!(s.group_dms_supported());
    assert_eq!(s.open_group_dm(&["alice".to_owned(), "bob".to_owned()]).await.unwrap(), "G001");
    assert!(s.open_dm("nobody").await.is_err(), "only someone the directory knows");
    assert!(s.join_channel("C001").await.is_err());
    assert!(s.invite_link("C001").await.is_err());
    assert!(s.create_channel("team", false).await.is_err());
    assert!(s.refresh_custom_emojis().await.is_err());
    assert!(s.call_available().await);
    assert!(!s.threads_available() && !s.unread_marks_available());
    assert!(s.thread_inbox_available() && s.thread_follow_available() && s.thread_inbox_polled());
    s.mark_read("C001").await;
    s.send("C001", "hello").await;
    assert!(s.store.pending_outbox().is_empty(), "the send is delivered");
    assert!(s.store.has_message("C001:1700000500.000001"), "under Slack's own ts");
    let sent = server.requests().into_iter().find(|r| method(r) == "chat.postMessage").unwrap();
    assert!(form(&sent).contains_key("client_msg_id"));
    let edited = server.requests().into_iter().find(|r| method(r) == "chat.update").unwrap();
    assert_eq!(form(&edited)["text"], "*x*");
    assert_eq!(form(&edited)["parse"], "none", "Slack re-parses an edit without it");
    assert!(server.requests().iter().any(|r| method(r) == "conversations.mark"));
    let link = s.permalink("c", Some("general"), "C001", "C001:1700000300.000100").await;
    assert!(link.ends_with("/archives/C001/p1700000300000100"), "{link}");
    let lists = || server.requests().iter().filter(|r| method(r) == "users.conversations").count();
    let before = lists();
    session.reconnect_now();
    tokio::time::timeout(Duration::from_secs(10), async {
        while lists() == before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a refresh reads the list again");
    for request in server.requests() {
        assert_eq!(request.method, "POST", "{}", request.target);
        assert!(request.path().starts_with("/api/") && !request.path().starts_with("/api/v"), "{}", request.target);
        assert!(METHODS.contains(&method(&request)), "{}", request.target);
    }
    session.shutdown();
    session.store.close();
}

fn room(store: &Store, rid: &str) -> rv_core::store::RoomRow {
    store.rooms().into_iter().find(|r| r.rid == rid).unwrap()
}

fn texts(store: &Store, rid: &str) -> Vec<String> {
    store.messages(rid, 50).into_iter().filter_map(|m| m.text).collect()
}

#[tokio::test]
async fn a_live_message_moves_the_preview_and_the_unread_count() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let frame =
        json!({"type": "message", "channel": "C002", "ts": "1700000400.000001", "user": "U001", "text": "hey <@U000>"});
    let incoming = sync.apply_event("message", &frame).await;
    assert_eq!(
        incoming.map(|heard| (heard.message.id, heard.for_me)),
        Some(("C002:1700000400.000001".to_owned(), Some(true)))
    );
    let ops = room(&store, "C002");
    assert_eq!((ops.unread, ops.mentions, ops.alert), (1, 1, true));
    assert_eq!(ops.last_message.as_deref(), Some("hey @me"));
    assert_eq!(texts(&store, "C002"), ["hey @me"]);
    assert!(sync.apply_event("message", &frame).await.is_none(), "a repeated frame is not a new message");
}

#[tokio::test]
async fn my_own_message_and_a_reply_leave_the_badge_and_the_preview() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let mine = json!({"type": "message", "channel": "C002", "ts": "1700000400.000001", "user": "U000", "text": "mine"});
    assert!(sync.apply_event("message", &mine).await.is_none());
    assert_eq!((room(&store, "C002").unread, room(&store, "C002").last_message.as_deref()), (0, Some("mine")));
    let reply = json!({"type": "message", "channel": "C002", "ts": "1700000500.000001", "thread_ts": "1700000300.000001", "user": "U001", "text": "re"});
    assert!(sync.apply_event("message", &reply).await.is_none(), "a reply in a thread of others notifies nobody");
    assert_eq!(room(&store, "C002").last_message.as_deref(), Some("mine"), "a reply is not the preview");
    assert_eq!(room(&store, "C002").unread, 0, "Slack counts no thread reply as a channel unread");
    let named = json!({"type": "message", "channel": "C002", "ts": "1700000600.000001", "thread_ts": "1700000300.000001", "user": "U001", "text": "<@U000> re"});
    assert!(sync.apply_event("message", &named).await.is_some(), "but one naming me does");
    assert_eq!(room(&store, "C002").unread, 1);
}

#[tokio::test]
async fn live_edits_and_deletions_target_the_exact_ts() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    for ts in ["1700000400.000001", "1700000400.000002"] {
        sync.apply_event(
            "message",
            &json!({"type": "message", "channel": "C002", "ts": ts, "user": "U001", "text": ts}),
        )
        .await;
    }
    let edit = json!({
        "type": "message", "subtype": "message_changed", "channel": "C002", "ts": "1700000450.000000",
        "message": {"type": "message", "ts": "1700000400.000001", "user": "U001", "text": "edited", "edited": {"ts": "1700000450.000000"}},
    });
    assert!(sync.apply_event("message", &edit).await.is_none(), "an edit notifies nobody");
    let deletion = json!({"type": "message", "subtype": "message_deleted", "channel": "C002", "ts": "1700000460.000000", "deleted_ts": "1700000400.000002"});
    sync.apply_event("message", &deletion).await;
    assert_eq!(texts(&store, "C002"), ["edited"]);
}

#[tokio::test]
async fn a_marked_frame_clears_the_badge_and_a_reaction_rereads_its_message() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    assert!(room(&store, "C001").alert);
    let marked = json!({"type": "channel_marked", "channel": "C001", "ts": "1700000300.000100", "unread_count_display": 0, "mention_count_display": 0});
    sync.apply_event("channel_marked", &marked).await;
    assert_eq!((room(&store, "C001").unread, room(&store, "C001").alert), (0, false));

    let before = server.requests().len();
    let reaction = json!({"type": "reaction_added", "user": "U001", "reaction": "tada", "item": {"type": "message", "channel": "C001", "ts": "1700000300.000100"}});
    sync.apply_event("reaction_added", &reaction).await;
    let reread = &server.requests()[before..];
    assert!(reread.iter().any(|r| method(r) == "conversations.history" && form(r)["latest"] == "1700000300.000100"));
    assert_eq!(texts(&store, "C001"), ["newest in C001 @bob"]);
}

#[tokio::test]
async fn a_frame_for_a_room_off_the_list_writes_no_room() {
    let server = FakeHttp::start(workspace).await;
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    let frame =
        json!({"type": "message", "channel": "C999", "ts": "1700000400.000001", "user": "U001", "text": "elsewhere"});
    sync.apply_event("message", &frame).await;
    assert!(store.rooms().iter().all(|r| r.rid != "C999"));
}

fn outbox(server: &FakeHttp) -> (Arc<Store>, rv_core::outbox::Outbox) {
    let store = Arc::new(Store::in_memory().unwrap());
    let rest = RestClient::slack(server.url.clone(), Zeroizing::new(COOKIE.to_owned()));
    rest.set_credentials(Some(rv_core::rest::Credentials { auth_token: TOKEN.into(), user_id: "U000".into() }));
    let sync = Arc::new(rv_core::sync::SyncEngine::for_slack(store.clone(), rest.clone(), "me", "U000"));
    (store.clone(), rv_core::outbox::Outbox::new(store, rest, sync, "U000", "me"))
}

fn status(store: &Store, rid: &str, id: &str) -> Option<String> {
    store.messages(rid, 50).into_iter().find(|m| m.id == id).and_then(|m| m.outbox_status)
}

#[tokio::test]
async fn a_reply_carries_its_thread_and_the_room_broadcast() {
    let server = FakeHttp::start(workspace).await;
    let (store, outbox) = outbox(&server);
    outbox.enqueue_reply("C001", "in thread", Some("C001:1700000000.000100"), true);
    outbox.process().await;
    let sent = server.requests().into_iter().find(|r| method(r) == "chat.postMessage").unwrap();
    let form = form(&sent);
    assert_eq!((form["thread_ts"].as_str(), form["reply_broadcast"].as_str()), ("1700000000.000100", "true"));
    assert!(store.pending_outbox().is_empty());
}

#[tokio::test]
async fn a_refusal_fails_the_send_without_a_lookup() {
    let server = FakeHttp::start(|r| match method(r) {
        "chat.postMessage" => respond(200, r#"{"ok":false,"error":"is_archived"}"#),
        other => panic!("unexpected {other}"),
    })
    .await;
    let rest = RestClient::slack(server.url.clone(), Zeroizing::new(COOKIE.to_owned()));
    rest.set_credentials(Some(rv_core::rest::Credentials { auth_token: TOKEN.into(), user_id: "U000".into() }));
    let direct = rest.post("chat.postMessage", rv_core::rest::CallOptions::params([("channel", "C001")])).await;
    assert!(
        direct.as_ref().is_err_and(|e| e.understood && e.error.as_deref() == Some("is_archived")),
        "the refusal must read as Slack's own: {direct:?}"
    );
    let (store, outbox) = outbox(&server);
    let id = outbox.enqueue("C001", "hi", None);
    outbox.process().await;
    assert_eq!(status(&store, "C001", &id).as_deref(), Some("failed"));
    assert_eq!(server.requests().len(), 2);
}

/// A 502 to the send, then a history holding one message from me with `marker`.
fn lost_answer(marker: String) -> impl Fn(&Request) -> Response + Send + Sync + 'static {
    move |r: &Request| match method(r) {
        "chat.postMessage" => respond(502, "Bad Gateway"),
        "conversations.history" => ok(json!({"has_more": false, "messages": [
            {"type": "message", "user": "U000", "text": "hi", "ts": "1700000500.000009",
             "client_msg_id": marker.clone()},
        ]})),
        "users.info" => ok(json!({"user": user("U000", "me")})),
        other => panic!("unexpected {other}"),
    }
}

use rv_core::slack::translate::client_msg_id;

#[tokio::test]
async fn a_lost_answer_is_not_settled_by_another_rows_marker() {
    let id = rv_core::outbox::generate_message_id();
    let server = FakeHttp::start(lost_answer(client_msg_id(&id))).await;
    let (store, outbox) = outbox(&server);
    let queued = outbox.enqueue("C001", "hi", None);
    assert_ne!(queued, id, "ids are fresh");
    outbox.process().await;
    assert_eq!(status(&store, "C001", &queued).as_deref(), Some("failed"), "a marker of another row proves nothing");
    assert_eq!(server.requests().iter().filter(|r| method(r) == "chat.postMessage").count(), 1, "never replayed");
}

#[tokio::test]
async fn a_lost_answer_finds_the_message_it_sent() {
    let server = FakeHttp::start(|r: &Request| match method(r) {
        "chat.postMessage" => respond(502, "Bad Gateway"),
        "conversations.history" => ok(json!({"has_more": false, "messages": []})),
        other => panic!("unexpected {other}"),
    })
    .await;
    let (store, outbox) = outbox(&server);
    let id = outbox.enqueue("C001", "hi", None);
    outbox.process().await;
    assert_eq!(status(&store, "C001", &id).as_deref(), Some("failed"), "absent from the window: delivery unknown");

    let marker = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let seen = marker.clone();
    let server = FakeHttp::start(move |r: &Request| match method(r) {
        "chat.postMessage" => {
            *seen.lock().unwrap() = form(r)["client_msg_id"].clone();
            respond(502, "Bad Gateway")
        }
        "conversations.history" => ok(json!({"has_more": false, "messages": [
            {"type": "message", "user": "U000", "text": "hi", "ts": "1700000500.000009", "client_msg_id": seen.lock().unwrap().clone()},
        ]})),
        "users.info" => ok(json!({"user": user("U000", "me")})),
        other => panic!("unexpected {other}"),
    })
    .await;
    let (store, outbox) = self::outbox(&server);
    let id = outbox.enqueue("C001", "hi", None);
    outbox.process().await;
    assert_eq!(*marker.lock().unwrap(), client_msg_id(&id));
    assert!(store.pending_outbox().is_empty(), "my own marker proves the delivery");
    assert!(store.has_message("C001:1700000500.000009"));
}

/// A Quip `load-data` answer: a title, a heading and a one-item list, at `version`.
fn quip_document(version: u64) -> Vec<u8> {
    use rv_canvas::wire::Message;
    let section = |id: &str, position: &str, kind: u64, style: u64| {
        Message::default().with_str(1, id).with_int(2, 1000).with_str(8, position).with_int(9, kind).with_int(10, style)
    };
    let text = |t: &str| Message::default().with_message(1, &Message::default().with_str(1, t));
    let data = Message::default()
        .with_message(3, &Message::default().with_str(1, "TH1").with_int(2, 5))
        .with_message(6, &Message::default().with_str(1, "DOC1").with_int(2, 9).with_int(48, version))
        .with_message(
            7,
            &section("s-title", "aaa", 64, 48)
                .with_message(12, &Message::default().with_message(58, &Message::default().with_str(1, "Plan"))),
        )
        .with_message(7, &section("s-h", "aab", 0, 1).with_message(12, &text("Plan")))
        .with_message(7, &section("s-list", "aac", 1, 5))
        .with_message(
            7,
            &section("s-ship", "aad", 0, 0)
                .with_message(12, &text("ship"))
                .with_message(13, &Message::default().with_str(1, "s-list").with_int(4, 5)),
        );
    Message::default().with_message(2, &Message::default().with_int(1, 1).with_message(2, &data)).encode()
}

#[tokio::test]
async fn a_canvas_reads_as_notes_and_is_saved_over_the_version_read() {
    use base64::Engine as _;
    let edits = Arc::new(std::sync::Mutex::new(Vec::<HashMap<String, String>>::new()));
    let seen = edits.clone();
    let server = FakeHttp::start(move |request| {
        let form = form(request);
        match request.path() {
            "/canvas/-/load-data/editor/1" => {
                let asked = base64::engine::general_purpose::STANDARD.decode(&form["request_binary"]).unwrap();
                assert_eq!(asked, rv_canvas::load_request("TH1", 1));
                assert_eq!(form["token"], TOKEN);
                return Response { binary: Some(quip_document(3000)), ..respond(200, "") };
            }
            "/canvas/-/edit-document" => {
                seen.lock().unwrap().push(form);
                return Response { binary: Some(Vec::new()), ..respond(200, "") };
            }
            _ => {}
        }
        match method(request) {
            "conversations.info" => match form["channel"].as_str() {
                "C001" => ok(json!({"channel": {"id": "C001", "properties": {"canvas": {"file_id": "F001"}}}})),
                _ => ok(json!({"channel": {"id": "C002", "properties": {}}})),
            },
            "quip.lookupThreadIds" => ok(json!({"lookup": {"F001": "TH1"}})),
            "files.info" => ok(json!({"file": {"id": "F001", "updated": 1_700_000_500, "last_editor": "U001"}})),
            "users.info" => ok(json!({"user": user("U001", "alice")})),
            other => panic!("unexpected {other}"),
        }
    })
    .await;
    let (_, sync) = sync(&server);
    let notes = sync.notes("C001").await.unwrap();
    assert_eq!(notes.markdown, "# Plan\n\n- ship\n");
    assert_eq!(notes.revision, "3000");
    assert!(notes.editable);
    assert_eq!(notes.updated_by.as_deref(), Some("ALICE"));
    let stale = sync.save_notes("C001", "# Plan v2", "2000").await.unwrap_err();
    assert_eq!(stale.error.as_deref(), Some(rv_core::notes::CONFLICT));
    sync.save_notes("C001", "# Plan\n\n- ship\n", "3000").await.unwrap();
    assert!(edits.lock().unwrap().is_empty(), "nothing changed, nothing sent");
    sync.save_notes("C001", "# Plan v2\n\n- ship\n", "3000").await.unwrap();
    let empty = sync.notes("C002").await.unwrap();
    assert_eq!((empty.markdown.as_str(), empty.revision.as_str(), empty.editable), ("", "0", false));
    let edits = edits.lock().unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!((edits[0]["thread"].as_str(), edits[0]["document"].as_str()), ("TH1", "DOC1"));
    assert_eq!(edits[0]["title"], "Plan");
    assert_eq!(edits[0]["session"].len(), 12);
    let data = base64::engine::general_purpose::STANDARD.decode(&edits[0]["data_binary"]).unwrap();
    let sections = rv_canvas::wire::Message::parse(&data).unwrap().messages(1);
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].string(1).as_deref(), Some("s-h"));
    let document = sections[0].message(38).unwrap();
    assert_eq!(rv_canvas::edit::document_text(document.bytes(5).unwrap()), Some((false, "Plan v2".to_owned())));
}

/// A followed thread as `subscriptions.thread.getView` answers it.
fn followed(channel: &str, ts: &str, author: &str, latest: &str, last_read: &str, reply: Value) -> Value {
    json!({
        "root_msg": {
            "user": author, "ts": ts, "thread_ts": ts, "text": format!("root {ts}"), "channel": channel,
            "reply_count": 3, "reply_users_count": 2, "reply_users": ["U001", "U002"],
            "latest_reply": latest, "subscribed": true, "last_read": last_read,
        },
        "latest_replies": [reply],
    })
}

fn slack_reply(channel: &str, root: &str, ts: &str, user: &str, text: &str) -> Value {
    json!({"user": user, "ts": ts, "text": text, "thread_ts": root, "channel": channel, "parent_user_id": "U001"})
}

fn view_answer(threads: Vec<Value>, has_more: bool) -> Response {
    ok(
        json!({"threads": threads, "has_more": has_more, "max_ts": "1700009999.000000", "new_threads_count": 0, "total_unread_replies": 1}),
    )
}

fn thread_people(request: &Request) -> Option<Response> {
    (method(request) == "users.info").then(|| {
        let id = form(request)["user"].clone();
        ok(json!({"user": user(&id, &id.to_lowercase())}))
    })
}

#[tokio::test]
async fn the_followed_threads_page_by_the_last_threads_latest_reply() {
    let server = FakeHttp::start(|r| {
        if let Some(answer) = thread_people(r) {
            return answer;
        }
        assert_eq!(method(r), "subscriptions.thread.getView");
        let f = form(r);
        assert_eq!(f["priority_mode"], "all");
        match f.get("current_ts").map(String::as_str) {
            None => view_answer(
                vec![
                    followed(
                        "C001",
                        "1700000100.000100",
                        "U001",
                        "1700000900.000200",
                        "1700000800.000000",
                        slack_reply("C001", "1700000100.000100", "1700000900.000200", "U002", "see <@U000>"),
                    ),
                    followed(
                        "D001",
                        "1700000200.000100",
                        "U001",
                        "1700000700.000200",
                        "1700000700.000200",
                        slack_reply("D001", "1700000200.000100", "1700000700.000200", "U002", "nothing new"),
                    ),
                ],
                true,
            ),
            Some("1700000700.000200") => view_answer(
                vec![followed(
                    "C404",
                    "1700000300.000100",
                    "U000",
                    "1700000600.000200",
                    "1700000600.000200",
                    slack_reply("C404", "1700000300.000100", "1700000600.000200", "U002", "older"),
                )],
                false,
            ),
            Some(other) => panic!("paged by {other}"),
        }
    })
    .await;
    let (store, sync) = sync(&server);
    store.write(|w| {
        for (rid, kind) in [("C001", "c"), ("D001", "d")] {
            w.upsert_room(&rv_core::normalize::Room {
                rid: rid.to_owned(),
                kind: kind.to_owned(),
                name: Some(format!("room-{rid}")),
                ..Default::default()
            });
        }
    });
    use rv_core::slack::threads;
    use rv_core::thread_inbox::{Filter, Scope};

    let page = threads::page(&sync, Filter::Followed, None).await.unwrap();
    assert_eq!(page.next.as_deref(), Some("1700000700.000200"));
    let [named, direct] = &page.entries[..] else { panic!("{:?}", page.entries) };
    assert_eq!(named.root.id, "C001:1700000100.000100");
    assert_eq!(named.root.rid, "C001");
    assert_eq!(named.room, "room-C001");
    assert_eq!(named.last_reply, 1_700_000_900_000);
    assert_eq!(named.replies, 3);
    assert_eq!(named.participants.iter().map(|p| p.username.as_str()).collect::<Vec<_>>(), ["u001", "u002"]);
    assert_eq!((named.unread_replies, named.unread_mentions), (1, 1));
    assert!(named.mentioned && !named.participated);
    assert_eq!((direct.unread_replies, direct.unread_mentions), (0, 0));
    assert!(direct.participated && !direct.mentioned, "a thread in a direct conversation counts as mine");
    assert!(store.messages("C001", 10).is_empty(), "listing a thread does not touch its room's history");

    let last = threads::page(&sync, Filter::Followed, page.next.as_deref()).await.unwrap();
    assert_eq!(last.next, None);
    let mine = &last.entries[0];
    assert_eq!(mine.room, "", "a channel not listed keeps an empty name");
    assert!(mine.participated && !mine.mentioned);
    assert!(Scope::Participated.matches(mine) && !Scope::Others.matches(mine));
    assert!(METHODS.contains(&"subscriptions.thread.getView"));
    for request in server.requests() {
        assert!(METHODS.contains(&method(&request)), "{}", request.target);
    }
}

#[tokio::test]
async fn the_unread_list_walks_the_pages_and_totals_read_one() {
    let server = FakeHttp::start(|r| {
        if let Some(answer) = thread_people(r) {
            return answer;
        }
        let quiet = |ts: &str, latest: &str| {
            followed("C001", ts, "U001", latest, latest, slack_reply("C001", ts, latest, "U002", "old"))
        };
        match method(r) {
            "client.counts" => {
                assert_eq!(form(r)["thread_counts_by_channel"], "true");
                ok(json!({"threads": {"has_unreads": true, "mention_count": 2, "mention_count_by_channel": {"C001": 2}, "unread_count_by_channel": {"C001": 9}}}))
            }
            "subscriptions.thread.getView" => match form(r).get("current_ts").map(String::as_str) {
                None => view_answer(vec![quiet("1700000100.000100", "1700000900.000000")], true),
                Some("1700000900.000000") => view_answer(
                    vec![
                        quiet("1700000200.000100", "1700000800.000000"),
                        followed(
                            "C001",
                            "1700000300.000100",
                            "U001",
                            "1700000700.000000",
                            "1700000600.000000",
                            slack_reply("C001", "1700000300.000100", "1700000700.000000", "U002", "new"),
                        ),
                    ],
                    false,
                ),
                Some(other) => panic!("paged by {other}"),
            },
            other => panic!("unexpected {other}"),
        }
    })
    .await;
    let (_, sync) = sync(&server);
    use rv_core::slack::threads;
    use rv_core::thread_inbox::Filter;
    let page = threads::page(&sync, Filter::Unread, None).await.unwrap();
    assert_eq!(page.next, None);
    let ids: Vec<&str> = page.entries.iter().map(|e| e.root.id.as_str()).collect();
    assert_eq!(ids, ["C001:1700000300.000100"]);
    assert_eq!(page.entries[0].unread_replies, 1);
    let totals = threads::totals(&sync).await.unwrap();
    assert_eq!((totals.unread_threads, totals.unread_mentions), (0, 2), "the badge reads one page, no more");
}

#[tokio::test]
async fn marks_go_forward_only_and_follows_reach_slack() {
    let following = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let state = following.clone();
    let server = FakeHttp::start(move |r| {
        use std::sync::atomic::Ordering;
        if let Some(answer) = thread_people(r) {
            return answer;
        }
        let f = form(r);
        match method(r) {
            "subscriptions.thread.getView" => view_answer(
                vec![followed(
                    "C001",
                    "1700000100.000100",
                    "U001",
                    "1700000900.000200",
                    "1700000800.000000",
                    slack_reply("C001", "1700000100.000100", "1700000900.000200", "U002", "new"),
                )],
                false,
            ),
            "subscriptions.thread.mark" => {
                assert_eq!(f["channel"], "C001");
                assert_eq!(f["thread_ts"], "1700000100.000100");
                assert_eq!(f["ts"], "1700000900.000200", "to the latest reply, exact");
                ok(json!({}))
            }
            "subscriptions.thread.clearAll" => ok(json!({"marked": 1, "undo_ts": "1700001000.000000"})),
            "subscriptions.thread.add" | "subscriptions.thread.remove" => {
                assert_eq!((f["channel"].as_str(), f["thread_ts"].as_str()), ("C001", "1700000100.000100"));
                state.store(method(r) == "subscriptions.thread.add", Ordering::SeqCst);
                ok(json!({}))
            }
            "subscriptions.thread.get" => {
                let list = if state.load(Ordering::SeqCst) { vec![f["thread_ts"].clone()] } else { Vec::new() };
                ok(json!({"subscriptions": list}))
            }
            other => panic!("unexpected {other}"),
        }
    })
    .await;
    let (_, sync) = sync(&server);
    use rv_core::slack::threads;
    use rv_core::thread_inbox::Filter;
    let root = "C001:1700000100.000100";
    let count = |name: &str| server.requests().iter().filter(|r| method(r) == name).count();

    threads::page(&sync, Filter::Followed, None).await.unwrap();
    assert!(threads::mark_read(&sync, "C001", root).await.unwrap());
    assert!(!threads::mark_read(&sync, "C001", root).await.unwrap(), "nothing newer: no second mark");
    assert_eq!(count("subscriptions.thread.mark"), 1);

    assert!(threads::following(&sync, root).await.unwrap());
    threads::follow(&sync, root, false).await.unwrap();
    assert!(!threads::following(&sync, root).await.unwrap());
    assert!(!threads::mark_read(&sync, "C001", root).await.unwrap(), "a thread I do not follow is not marked");
    assert_eq!(count("subscriptions.thread.mark"), 1);
    threads::follow(&sync, root, true).await.unwrap();
    assert!(threads::following(&sync, root).await.unwrap());

    threads::mark_all_read(&sync).await.unwrap();
    assert_eq!(count("subscriptions.thread.clearAll"), 1);
    assert!(threads::follow(&sync, "not-a-slack-id", true).await.is_err());
}
