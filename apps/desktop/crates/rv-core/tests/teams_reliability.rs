//! A Teams account whose services refuse, cut, lose or reorder what they are
//! asked: what the user keeps, and what is asked again.
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{FakeHttp, Request, Response, dropped, respond};
use rv_core::outbox::Outbox;
use rv_core::rest::RestClient;
use rv_core::session::{Session, SessionEvent, SessionInfo};
use rv_core::store::Store;
use rv_core::sync::SyncEngine;
use rv_core::teams::auth::{Endpoints, Routes, TeamsAccount, Tokens};
use rv_core::teams::sync::TeamsSync;
use rv_core::uploads::Uploads;
use serde_json::{Value, json};
use zeroize::Zeroizing;

const ME: &str = "8:orgid:00000000-0000-4000-8000-0000000000aa";
const BOB: &str = "8:orgid:00000000-0000-4000-8000-0000000000bb";
const ROOM: &str = "19:chat@thread.v2";
const DIRECT: &str = "19:00000000-0000-4000-8000-0000000000aa_00000000-0000-4000-8000-0000000000bb@unq.gbl.spaces";
const CHAT: &str = "/api/chatsvc/fr/v1/users/ME/conversations";

fn info() -> SessionInfo {
    SessionInfo {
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
    }
}

fn tokens(server: &FakeHttp) -> Arc<Tokens> {
    let base = server.url.as_str().trim_end_matches('/');
    let routes = Routes {
        chat: format!("{base}/api/chatsvc/fr"),
        ams: format!("{base}/ams"),
        aggregator: format!("{base}/api/csa/emea"),
        middle_tier: format!("{base}/api/mt/emea"),
        trouter: format!("{base}/trouter"),
        registrar: format!("{base}/registrar"),
        ..Default::default()
    };
    Tokens::preset_on(&rv_core::teams::session(&info()).unwrap(), Endpoints::on(base), routes, "skype-1", "agg-1")
}

/// The sign-in and the lists every account reads; `None` for what they do not answer.
fn everyday(request: &Request, chats: &Value) -> Option<Response> {
    let path = request.path();
    let ok = |body: Value| Some(respond(200, &body.to_string()));
    if path.starts_with("/login/") {
        return ok(json!({"access_token": "renewed", "expires_in": 3600}));
    }
    if path.starts_with("/api/csa/") {
        return ok(json!({"chats": chats, "teams": []}));
    }
    if path == CHAT {
        return ok(json!({"conversations": [], "_metadata": {}}));
    }
    if path.starts_with("/api/mt/") {
        return ok(json!({"value": []}));
    }
    if request.method == "GET" && path.ends_with("/consumptionhorizons") {
        return ok(json!({"consumptionhorizons": []}));
    }
    None
}

fn chat(id: i64) -> Value {
    json!([{"id": ROOM, "chatType": "chat", "isOneOnOne": true, "isRead": true,
        "members": [{"mri": ME}, {"mri": BOB}], "lastMessage": last(id)}])
}

fn last(id: i64) -> Value {
    json!({"messageType": "RichText/Html", "content": "<p>last</p>", "from": BOB, "imDisplayName": "Bob",
        "composeTime": chrono::DateTime::from_timestamp_millis(id).unwrap().to_rfc3339(), "id": id.to_string()})
}

async fn account(answer: impl Fn(&Request) -> Response + Send + Sync + 'static) -> (FakeHttp, Arc<Store>, TeamsSync) {
    let server = FakeHttp::start(answer).await;
    let store = Arc::new(Store::in_memory().unwrap());
    let teams = TeamsSync::new(store.clone(), tokens(&server), ME, "Me");
    (server, store, teams)
}

fn engine(server: &FakeHttp, store: &Arc<Store>) -> (RestClient, Arc<SyncEngine>) {
    let rest = RestClient::new(server.url.clone());
    (rest.clone(), Arc::new(SyncEngine::for_teams(store.clone(), rest, tokens(server), "Me", ME)))
}

fn message(id: i64) -> Value {
    json!({
        "id": id.to_string(), "messagetype": "RichText/Html", "contenttype": "text",
        "content": format!("<p>message {id}</p>"), "from": format!("https://x/v1/users/ME/contacts/{BOB}"),
        "imdisplayname": "Bob", "version": id.to_string(), "conversationid": ROOM,
        "originalarrivaltime": chrono::DateTime::from_timestamp_millis(id).unwrap().to_rfc3339(),
        "composetime": chrono::DateTime::from_timestamp_millis(id).unwrap().to_rfc3339(),
    })
}

/// A page of 50, newest first, ending at `newest`.
fn full_page(newest: i64) -> Vec<Value> {
    (0..50).map(|n| message(newest - n)).collect()
}

fn count(server: &FakeHttp, wanted: impl Fn(&Request) -> bool) -> usize {
    server.requests().iter().filter(|r| wanted(r)).count()
}

fn ids(store: &Store) -> Vec<i64> {
    let mut ids: Vec<i64> =
        store.messages(ROOM, 500).iter().map(|m| m.id.rsplit('/').next().unwrap().parse().unwrap()).collect();
    ids.sort_unstable();
    ids
}

fn row(store: &Store, rid: &str) -> Option<rv_core::store::RoomRow> {
    store.rooms().into_iter().find(|r| r.rid == rid)
}

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(12), "{what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn database() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn audience(request: &Request) -> &'static str {
    let named = |host: &str| request.body.contains(host);
    match () {
        _ if named("graph.microsoft.com") => "graph",
        _ if named("api.spaces.skype.com") => "spaces",
        _ => "other",
    }
}

#[tokio::test]
async fn only_the_sign_ins_own_audience_refused_ends_the_account() {
    let server = FakeHttp::start(|request| match audience(request) {
        "graph" => respond(400, r#"{"error":"interaction_required"}"#),
        _ => respond(400, r#"{"error":"invalid_grant"}"#),
    })
    .await;
    let tokens = tokens(&server);
    let refused = tokens.refused();
    let graph = tokens.graph().await.unwrap_err();
    assert!(!rv_core::rest::is_token_rejected(&graph), "one service refused is not the account");
    assert!(!*refused.borrow());
    tokens.forget_chat().await;
    let spaces = tokens.chat().await.unwrap_err();
    assert!(rv_core::rest::is_token_rejected(&spaces));
    assert!(*refused.borrow());
}

#[tokio::test]
async fn an_account_authz_forbids_keeps_its_session_and_says_why() {
    let server = FakeHttp::start(|request| match request.path() {
        "/authz" => respond(403, r#"{"errorCode":"UserLicenseNotPresent","message":"No licence."}"#),
        _ => respond(200, r#"{"access_token":"spaces-2","expires_in":3600}"#),
    })
    .await;
    let tokens = tokens(&server);
    tokens.forget_chat().await;
    let error = tokens.chat().await.unwrap_err();
    assert_eq!(error.status, 403);
    assert!(!rv_core::rest::is_token_rejected(&error));
    assert!(!*tokens.refused().borrow());
    let said = format!("{error:?}");
    assert!(said.contains("UserLicenseNotPresent") && said.contains("No licence."), "{said}");
}

#[tokio::test]
async fn a_refused_sign_in_reaches_the_user() {
    let server = FakeHttp::start(|request| match request.path() {
        path if path.starts_with("/login/") => respond(400, r#"{"error":"invalid_grant"}"#),
        _ => respond(401, "{}"),
    })
    .await;
    let dir = database();
    let session = Session::start_on(info(), &dir.path().join("a.db"), Some(tokens(&server))).unwrap();
    let mut events = session.events();
    let expired = async { while !matches!(events.recv().await, Ok(SessionEvent::Expired)) {} };
    tokio::time::timeout(Duration::from_secs(10), expired).await.expect("Expired was never sent");
    session.shutdown();
}

#[tokio::test]
async fn a_refused_live_socket_renews_the_token_it_was_opened_with() {
    let base = Arc::new(Mutex::new(String::new()));
    let own = base.clone();
    let server = FakeHttp::start(move |request| {
        let skype =
            request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("x-skypetoken")).map(|(_, v)| v.clone());
        match request.path() {
            "/v4/a" if skype.as_deref() == Some("skype-1") => respond(401, ""),
            "/v4/a" => respond(503, ""),
            "/authz" => {
                let base = own.lock().unwrap().clone();
                let body = json!({"tokens": {"skypeToken": "skype-2", "expiresIn": 3600}, "regionGtms": {
                    "chatServiceAfd": format!("{base}/api/chatsvc/fr"), "chatSvcAggAfd": format!("{base}/api/csa/emea"),
                    "calling_trouterUrl": format!("{base}/trouter")}});
                respond(200, &body.to_string())
            }
            _ => everyday(request, &json!([])).unwrap_or_else(|| respond(404, "")),
        }
    })
    .await;
    *base.lock().unwrap() = server.url.as_str().trim_end_matches('/').to_owned();
    let (live, _events) = rv_core::teams::live::spawn(tokens(&server));
    live.open();
    eventually("the socket was never allocated again", || {
        server.requests().iter().any(|r| r.path() == "/v4/a" && r.headers.values().any(|v| v == "skype-2"))
    })
    .await;
}

#[tokio::test]
async fn a_night_away_leaves_no_hole_between_the_old_rows_and_the_newest_page() {
    let (_server, store, teams) = account(|request| {
        if request.path().ends_with("/messages") {
            let after = request.target.contains("startTime=");
            let rows = if after { full_page(1_000_199) } else { full_page(1_000_300) };
            return respond(200, &json!({"messages": rows}).to_string());
        }
        everyday(request, &chat(1_000_300)).unwrap_or_else(|| respond(404, "{}"))
    })
    .await;
    for id in 1_000_001..1_000_010 {
        teams.ingest_one(ROOM, &message(id));
    }
    teams.load_history(ROOM, None).await.unwrap();
    assert_eq!(ids(&store), (1_000_251..=1_000_300).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_message_pushed_after_a_night_away_does_not_hide_the_hole() {
    let (_server, store, teams) = account(|request| {
        if request.path().ends_with("/messages") {
            return respond(200, &json!({"messages": full_page(1_000_301)}).to_string());
        }
        everyday(request, &chat(1_000_300)).unwrap_or_else(|| respond(404, "{}"))
    })
    .await;
    teams.ingest_one(ROOM, &message(1_000_001));
    teams.catch_up_global().await.unwrap();
    assert!(teams.apply_event("NewMessage", &message(1_000_301)).await.is_some(), "still announced");
    assert_eq!(ids(&store).first(), Some(&1_000_252), "the old rows behind the hole are gone");
    assert_eq!(ids(&store).len(), 50);
}

#[tokio::test]
async fn an_old_message_edited_since_is_no_end_of_the_history() {
    let (_server, store, teams) = account(|request| {
        let base =
            format!("http://{}", request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("host")).unwrap().1);
        if request.path().ends_with("/messages") {
            if request.target.contains("syncState=older") {
                return respond(200, &json!({"messages": [message(1_000_100)]}).to_string());
            }
            let mut rows = full_page(1_000_300);
            let mut edited = message(1_000_050);
            edited["version"] = json!("1000299");
            rows[1] = edited;
            let back = format!("{base}{CHAT}/{ROOM}/messages?syncState=older");
            return respond(200, &json!({"messages": rows, "_metadata": {"backwardLink": back}}).to_string());
        }
        everyday(request, &chat(1_000_300)).unwrap_or_else(|| respond(404, "{}"))
    })
    .await;
    let newest = teams.load_history(ROOM, None).await.unwrap();
    assert_eq!((newest.oldest_ts, newest.more), (Some(1_000_251), Some(true)));
    let older = teams.load_history(ROOM, newest.oldest_ts).await.unwrap();
    assert_eq!((older.count, older.more), (1, Some(false)));
    assert!(ids(&store).contains(&1_000_100));
}

#[tokio::test]
async fn an_empty_page_with_a_link_is_not_the_end_of_the_history() {
    let (_server, store, teams) = account(|request| {
        let base =
            format!("http://{}", request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("host")).unwrap().1);
        let back = |state: &str| json!({"backwardLink": format!("{base}{CHAT}/{ROOM}/messages?syncState={state}")});
        let body = match request.target.rsplit("syncState=").next().filter(|_| request.target.contains("syncState")) {
            Some("a") => json!({"messages": [], "_metadata": back("b")}),
            Some(_) => json!({"messages": [message(100)]}),
            None => json!({"messages": [message(200)], "_metadata": back("a")}),
        };
        respond(200, &body.to_string())
    })
    .await;
    teams.load_history(ROOM, None).await.unwrap();
    let older = teams.load_history(ROOM, Some(200)).await.unwrap();
    assert_eq!((older.count, older.more), (1, Some(false)));
    assert_eq!(ids(&store), [100, 200]);
}

#[tokio::test]
async fn a_long_thread_is_read_through_its_older_pages() {
    let (_server, store, teams) = account(|request| {
        let base =
            format!("http://{}", request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("host")).unwrap().1);
        let reply = |id: i64| {
            let mut m = message(id);
            m["conversationid"] = json!(format!("{ROOM};messageid=100"));
            m
        };
        if request.path().ends_with("/messages/100") {
            return respond(200, &message(100).to_string());
        }
        if request.target.contains("syncState=older") {
            return respond(200, &json!({"messages": [reply(150)]}).to_string());
        }
        let back = format!("{base}{CHAT}/{ROOM};messageid=100/messages?syncState=older");
        respond(200, &json!({"messages": [reply(200)], "_metadata": {"backwardLink": back}}).to_string())
    })
    .await;
    teams.load_thread(&format!("{ROOM}/100")).await.unwrap();
    assert!(store.has_message(&format!("{ROOM}/150")) && store.has_message(&format!("{ROOM}/200")));
}

#[tokio::test]
async fn a_list_cut_short_forgets_no_room() {
    let cut = Arc::new(AtomicUsize::new(0));
    let refused = cut.clone();
    let (_server, store, teams) = account(move |request| {
        if request.path() == CHAT {
            if refused.load(Ordering::SeqCst) == 1 {
                return respond(503, "");
            }
            let only_here = json!({"id": DIRECT, "threadProperties": {"threadType": "chat"},
                "lastMessage": message(500), "properties": {}});
            return respond(200, &json!({"conversations": [only_here]}).to_string());
        }
        everyday(request, &chat(300)).unwrap_or_else(|| respond(404, "{}"))
    })
    .await;
    teams.catch_up_global().await.unwrap();
    assert!(row(&store, DIRECT).is_some());
    cut.store(1, Ordering::SeqCst);
    let again = TeamsSync::new(store.clone(), tokens(&_server), ME, "Me");
    again.catch_up_global().await.unwrap();
    again.reconcile_rooms().await.unwrap();
    assert!(row(&store, DIRECT).is_some(), "a refused list proves nothing gone");
}

#[tokio::test]
async fn a_read_elsewhere_and_a_new_topic_reach_the_room() {
    let (_server, store, teams) = account(|request| {
        if request.path() == format!("{CHAT}/{ROOM}") {
            return respond(200, &json!({"id": ROOM, "threadProperties": {"topic": "Renamed"}}).to_string());
        }
        let mut chats = chat(300);
        chats[0]["isRead"] = json!(false);
        chats[0]["isOneOnOne"] = json!(false);
        chats[0]["title"] = json!("Before");
        everyday(request, &chats).unwrap_or_else(|| respond(404, "{}"))
    })
    .await;
    teams.catch_up_global().await.unwrap();
    assert!(row(&store, ROOM).unwrap().unread > 0);
    let read = json!({"id": ROOM, "properties": {"consumptionhorizon": "300;1;300"}});
    teams.apply_event("ConversationUpdate", &read).await;
    assert_eq!(row(&store, ROOM).unwrap().unread, 0);
    let link = format!("https://x/v1/threads/{ROOM}");
    teams.apply_event("ThreadUpdate", &json!({"id": ROOM, "conversationLink": link})).await;
    assert_eq!(row(&store, ROOM).unwrap().name, "Renamed");
}

#[tokio::test]
async fn a_chat_marked_unread_in_teams_is_unread_until_opened() {
    let (server, store, teams) = account(|request| match request.method.as_str() {
        "PUT" => respond(200, "{}"),
        _ => everyday(request, &chat(300)).unwrap_or_else(|| respond(404, "{}")),
    })
    .await;
    teams.catch_up_global().await.unwrap();
    teams.ingest_one(ROOM, &message(300));
    teams.mark_read(ROOM).await.unwrap();
    let marked = json!({"id": ROOM, "properties": {"consumptionHorizonBookmark": "299;5;299"}});
    teams.apply_event("ConversationUpdate", &marked).await;
    let sub = row(&store, ROOM).unwrap();
    assert!(sub.unread > 0 || sub.alert, "marked unread in Teams");
    teams.mark_read(ROOM).await.unwrap();
    let cleared = |r: &Request| r.method == "PUT" && r.target.contains("name=consumptionHorizonBookmark");
    assert_eq!(count(&server, cleared), 1);
    let sub = row(&store, ROOM).unwrap();
    assert!(sub.unread == 0 && !sub.alert);
}

#[tokio::test]
async fn an_untitled_group_no_list_describes_is_named_from_its_roster_once() {
    let (server, store, teams) = account(|request| {
        if request.path().ends_with(&format!("/v1/threads/{ROOM}")) {
            return respond(200, &json!({"members": [{"id": ME}, {"id": BOB}]}).to_string());
        }
        if request.path().starts_with("/api/mt/") {
            return respond(200, &json!({"value": [{"mri": BOB, "displayName": "Bob Martin"}]}).to_string());
        }
        let mut chats = chat(300);
        chats[0]["isOneOnOne"] = json!(false);
        chats[0]["members"] = json!([]);
        chats[0]["lastMessage"] = json!({"id": "300", "from": ME, "content": "", "messageType": "Text"});
        everyday(request, &chats).unwrap_or_else(|| respond(404, "{}"))
    })
    .await;
    teams.catch_up_global().await.unwrap();
    teams.catch_up_global().await.unwrap();
    assert!(row(&store, ROOM).unwrap().name.contains("Bob"), "{}", row(&store, ROOM).unwrap().name);
    assert_eq!(count(&server, |r| r.path().contains("/v1/threads/")), 1);
}

#[tokio::test]
async fn one_stranger_does_not_leave_a_whole_batch_unnamed() {
    let stranger = "8:orgid:00000000-0000-4000-8000-0000000000cc";
    let (server, _store, teams) = account(move |request| {
        let asked: Vec<String> = serde_json::from_str(&request.body).unwrap_or_default();
        if request.path().ends_with("/fetchShortProfile") {
            if asked.iter().any(|m| m == stranger) {
                return respond(400, "{}");
            }
            return respond(200, &json!({"value": [{"mri": BOB, "displayName": "Bob"}]}).to_string());
        }
        assert!(request.path().ends_with("/fetchFederated"), "{}", request.path());
        respond(200, &json!({"value": [{"mri": stranger, "displayName": "Elsewhere"}]}).to_string())
    })
    .await;
    let asked = [BOB, stranger, "8:live:visitor", "28:bot"].map(str::to_owned);
    let rows = teams.service.profiles(&asked).await;
    let mut names: Vec<&str> = rows.iter().filter_map(|r| r["displayName"].as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Bob", "Elsewhere"]);
    assert_eq!(count(&server, |r| r.body.contains("visitor") || r.body.contains("28:bot")), 0);
}

#[tokio::test]
async fn a_bearer_refused_early_is_renewed_once() {
    let (server, _store, teams) = account(|request| {
        let bearer =
            request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("authorization")).map(|(_, v)| v.as_str());
        match (request.path(), bearer) {
            (path, _) if path.starts_with("/login/") => respond(200, r#"{"access_token":"renewed","expires_in":3600}"#),
            (_, Some("Bearer renewed")) => {
                respond(200, &json!({"value": [{"mri": BOB, "displayName": "Bob"}]}).to_string())
            }
            _ => respond(401, ""),
        }
    })
    .await;
    assert_eq!(teams.service.profiles(&[BOB.to_owned()]).await.len(), 1);
    assert_eq!(count(&server, |r| r.path().starts_with("/login/")), 1);
}

#[tokio::test]
async fn a_rate_limited_read_waits_as_told_and_a_post_is_never_repeated() {
    let reads = Arc::new(AtomicUsize::new(0));
    let (server, _store, teams) = account(move |request| {
        let limited = Response { headers: vec![("Retry-After".into(), "1".into())], ..respond(429, "{}") };
        if request.method == "POST" || reads.fetch_add(1, Ordering::SeqCst) == 0 {
            return limited;
        }
        respond(200, &json!({"messages": [message(100)]}).to_string())
    })
    .await;
    let start = Instant::now();
    teams.load_history(ROOM, None).await.unwrap();
    assert!(start.elapsed() >= Duration::from_millis(900));
    let error = teams.send(ROOM, None, "hello", "1").await.unwrap_err();
    assert_eq!((error.status, error.retry_after), (429, Some(1)));
    assert_eq!(count(&server, |r| r.method == "POST" && r.path().ends_with("/messages")), 1);
}

#[tokio::test]
async fn typing_is_told_at_teams_pace_and_never_in_a_channel() {
    let (server, _store, teams) = account(|_| respond(201, "{}")).await;
    for _ in 0..3 {
        teams.set_typing(ROOM, true).await.unwrap();
        teams.set_typing("19:general@thread.tacv2", true).await.unwrap();
    }
    assert_eq!(count(&server, |r| r.body.contains("Control/Typing")), 1);
    teams.set_typing(ROOM, false).await.unwrap();
    teams.set_typing(ROOM, false).await.unwrap();
    assert_eq!(count(&server, |r| r.body.contains("Control/ClearTyping")), 1);
    assert_eq!(server.requests().len(), 2);
}

/// A chat service that loses or refuses the first sends, as `post` says.
async fn sending(
    post: impl Fn(usize) -> Option<Response> + Send + Sync + 'static,
) -> (FakeHttp, Arc<Store>, Arc<Outbox>) {
    let posts = AtomicUsize::new(0);
    let held: Mutex<Vec<Value>> = Mutex::default();
    let server = FakeHttp::start(move |request| {
        if request.method != "POST" {
            return respond(200, &json!({"messages": *held.lock().unwrap()}).to_string());
        }
        if let Some(refused) = post(posts.fetch_add(1, Ordering::SeqCst)) {
            return refused;
        }
        let id = chrono::Utc::now().timestamp_millis();
        let mut stored = message(id);
        stored["from"] = json!(format!("https://x/v1/users/ME/contacts/{ME}"));
        stored["clientmessageid"] = serde_json::from_str::<Value>(&request.body).unwrap()["clientmessageid"].clone();
        held.lock().unwrap().push(stored);
        respond(201, &json!({"OriginalArrivalTime": id}).to_string())
    })
    .await;
    let store = Arc::new(Store::in_memory().unwrap());
    let (rest, sync) = engine(&server, &store);
    let outbox = Arc::new(Outbox::new(store.clone(), rest, sync, ME, "Me"));
    (server, store, outbox)
}

#[tokio::test]
async fn a_send_refused_for_now_leaves_by_itself_later() {
    for refusal in [respond(429, "{}"), respond(503, ""), dropped()] {
        let once = refusal.clone();
        let (server, store, outbox) = sending(move |n| (n == 0).then(|| once.clone())).await;
        let retries = tokio::spawn(Outbox::keep_retrying(Arc::downgrade(&outbox)));
        outbox.enqueue(ROOM, "hello", None);
        outbox.process().await;
        assert_eq!(store.pending_outbox().len(), 1, "{refusal:?}");
        eventually("the message never left", || store.pending_outbox().is_empty()).await;
        assert_eq!(count(&server, |r| r.method == "POST"), 2);
        assert_eq!(store.messages(ROOM, 10).len(), 1);
        assert!(store.messages(ROOM, 10)[0].outbox_status.is_none());
        retries.abort();
    }
}

#[tokio::test]
async fn a_send_lost_every_time_is_shown_failed_in_the_end() {
    let (server, store, outbox) = sending(|_| Some(respond(502, ""))).await;
    outbox.enqueue(ROOM, "hello", None);
    for _ in 0..6 {
        outbox.process().await;
    }
    assert_eq!(count(&server, |r| r.method == "POST"), 4);
    assert_eq!(store.messages(ROOM, 10)[0].outbox_status.as_deref(), Some("failed"));
}

/// Graph and the chat service for one file sent to `ROOM` or `DIRECT`.
struct Drive {
    puts: Mutex<Vec<(String, usize)>>,
    invites: Mutex<Vec<Vec<String>>>,
    posts: Mutex<Vec<Value>>,
}

fn drive(taken: &'static [&'static str]) -> (Arc<Drive>, impl Fn(&Request) -> Response + Send + Sync + 'static) {
    let drive = Arc::new(Drive { puts: Mutex::default(), invites: Mutex::default(), posts: Mutex::default() });
    let own = drive.clone();
    let answer = move |request: &Request| {
        let (path, method) = (request.path(), request.method.as_str());
        let host = &request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("host")).unwrap().1;
        let graph = path.strip_prefix("/graph").map(|p| p.trim_start_matches("/v1.0").to_owned());
        if let Some(graph) = graph.as_deref() {
            let named = |name: &str| graph.contains(&format!("folder:/{name}"));
            return match method {
                "GET" if graph.contains("root:/") => {
                    respond(200, r#"{"id":"folder","parentReference":{"driveId":"drive"}}"#)
                }
                "GET" if graph.contains("folder:/") => {
                    let found = taken.iter().any(|name| named(name) && graph.ends_with(name));
                    if found { respond(200, r#"{"id":"theirs"}"#) } else { respond(404, "{}") }
                }
                "GET" => respond(
                    200,
                    &json!({"id": "mine", "name": "report 1.pdf", "webUrl": "https://x/report", "sharepointIds": {
                        "siteUrl": "https://x", "listItemUniqueId": "unique"}})
                    .to_string(),
                ),
                "PUT" => {
                    own.puts.lock().unwrap().push((request.target.clone(), request.raw.len()));
                    respond(201, r#"{"id":"mine"}"#)
                }
                _ if graph.ends_with("/createUploadSession") => {
                    own.puts.lock().unwrap().push((request.target.clone(), 0));
                    respond(200, &json!({"uploadUrl": format!("http://{host}/session")}).to_string())
                }
                _ if graph.ends_with("/invite") => {
                    let body: Value = serde_json::from_str(&request.body).unwrap();
                    let asked: Vec<String> = body["recipients"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|r| r["objectId"].as_str().unwrap().to_owned())
                        .collect();
                    let foreign = asked.iter().any(|oid| oid.ends_with("cc"));
                    own.invites.lock().unwrap().push(asked);
                    if foreign { respond(400, "{}") } else { respond(200, "{}") }
                }
                _ => respond(500, ""),
            };
        }
        if path.contains("/v1/threads/") {
            if path.contains("unq.gbl.spaces") || path.contains("48:notes") {
                return respond(404, "{}");
            }
            let stranger = "8:orgid:00000000-0000-4000-8000-0000000000cc";
            return respond(200, &json!({"members": [{"id": ME}, {"id": BOB}, {"id": stranger}]}).to_string());
        }
        if method == "POST" && path.ends_with("/messages") {
            own.posts.lock().unwrap().push(serde_json::from_str(&request.body).unwrap());
            return respond(201, r#"{"OriginalArrivalTime": 1000}"#);
        }
        if path.ends_with("/messages") {
            return respond(200, r#"{"messages": []}"#);
        }
        everyday(request, &json!([])).unwrap_or_else(|| respond(404, "{}"))
    };
    (drive, answer)
}

async fn upload(
    server: &FakeHttp,
    rid: &str,
    name: &str,
    bytes: &[u8],
) -> (Arc<Store>, Arc<Uploads>, tempfile::TempDir) {
    let store = Arc::new(Store::in_memory().unwrap());
    let (rest, sync) = engine(server, &store);
    let uploads = Arc::new(Uploads::new(store.clone(), rest, sync));
    let dir = database();
    let file = dir.path().join("file");
    std::fs::write(&file, bytes).unwrap();
    uploads.enqueue(rid, &file.to_string_lossy(), name, "application/pdf", None, false, None);
    uploads.process().await;
    (store, uploads, dir)
}

#[tokio::test]
async fn a_file_never_replaces_the_one_already_there() {
    let (drive, answer) = drive(&[]);
    let server = FakeHttp::start(answer).await;
    let (store, _, _dir) = upload(&server, ROOM, "10:30 report?.pdf", b"bytes").await;
    assert!(store.pending_uploads().is_empty());
    let (target, _) = drive.puts.lock().unwrap()[0].clone();
    assert!(target.contains("@microsoft.graph.conflictBehavior=rename"), "{target}");
    assert!(target.contains("10_30%20report_.pdf"), "{target}");
    let post = drive.posts.lock().unwrap()[0].clone();
    let files: Value = serde_json::from_str(post["properties"]["files"].as_str().unwrap()).unwrap();
    assert_eq!(files[0]["fileName"], "report 1.pdf", "the name Microsoft gave");
    assert_eq!(files[0]["title"], "10:30 report?.pdf");
}

#[tokio::test]
async fn a_teams_preview_is_shared_only_with_its_room_and_only_after_the_bytes_arrive() {
    for status in [201, 403] {
        let (drive, answer) = drive(&[]);
        let server = FakeHttp::start(move |request| {
            let host = &request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("host")).unwrap().1;
            match request.path() {
                "/graph/v1.0/drives/drive/items/mine/thumbnails" => respond(
                    200,
                    &json!({
                        "value": [{"medium": {"width": 176, "height": 96, "url": format!("http://{host}/signed")}}]
                    })
                    .to_string(),
                ),
                "/signed" => Response { status: 200, binary: Some(vec![255, 216, 255, 1]), ..Default::default() },
                "/ams/v1/objects/" => respond(201, r#"{"id":"0-fr-preview"}"#),
                "/ams/v1/objects/0-fr-preview/content/imgpsh" => respond(status, ""),
                _ => answer(request),
            }
        })
        .await;
        let (store, _, _dir) = upload(&server, ROOM, "report.pdf", b"original").await;
        assert!(store.pending_uploads().is_empty());
        let requests = server.requests();
        let signed = requests.iter().find(|r| r.path() == "/signed").unwrap();
        assert!(!signed.headers.keys().any(|k| k.eq_ignore_ascii_case("authorization")));
        let create = requests.iter().find(|r| r.path() == "/ams/v1/objects/").unwrap();
        let body: Value = serde_json::from_str(&create.body).unwrap();
        assert_eq!(body["permissions"], json!({ (ROOM): ["read"] }));
        assert_eq!(body["sharingMode"], "Attached");
        let put = requests.iter().find(|r| r.path().ends_with("/content/imgpsh")).unwrap();
        assert_eq!(put.raw, [255, 216, 255, 1]);
        for req in [create, put] {
            assert!(
                req.headers
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v == "Bearer calling-fixture")
            );
        }
        let posts = drive.posts.lock().unwrap();
        assert_eq!(posts.len(), 1);
        let post = &posts[0];
        let files: Value = serde_json::from_str(post["properties"]["files"].as_str().unwrap()).unwrap();
        assert_eq!(files[0]["objectUrl"], "https://x/report");
        if status == 201 {
            assert_eq!(post["amsreferences"], json!(["0-fr-preview"]));
            assert_eq!(
                files[0]["filePreview"],
                json!({
                    "previewUrl": format!("{}ams/v1/objects/0-fr-preview/views/imgo",server.url),
                    "previewWidth": 176, "previewHeight": 96,
                })
            );
        } else {
            assert!(post.get("amsreferences").is_none());
            assert!(files[0].get("filePreview").is_none());
        }
    }
}

#[tokio::test]
async fn one_member_graph_refuses_does_not_keep_the_file_from_the_others() {
    let (drive, answer) = drive(&[]);
    let server = FakeHttp::start(answer).await;
    upload(&server, ROOM, "a.pdf", b"bytes").await;
    let asked: Vec<usize> = drive.invites.lock().unwrap().iter().map(Vec::len).collect();
    assert_eq!(asked, [2, 1, 1]);
    assert_eq!(drive.posts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_file_reaches_a_colleague_never_written_to_and_my_own_notes() {
    let (drive, answer) = drive(&[]);
    let server = FakeHttp::start(answer).await;
    upload(&server, DIRECT, "a.pdf", b"bytes").await;
    assert_eq!(drive.invites.lock().unwrap()[0], [BOB.trim_start_matches("8:orgid:")]);
    upload(&server, "48:notes", "a.pdf", b"bytes").await;
    assert_eq!(drive.invites.lock().unwrap().len(), 1, "nobody to share my own notes with");
    assert_eq!(drive.posts.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_big_file_goes_in_pieces_that_resume_under_a_free_name() {
    const SIZE: usize = 12 << 20;
    let (drive, answer) = drive(&["big.pdf"]);
    let pieces: Arc<Mutex<Vec<String>>> = Arc::default();
    let own = pieces.clone();
    let server = FakeHttp::start(move |request| {
        if request.path() != "/session" {
            return answer(request);
        }
        if request.method == "GET" {
            return respond(200, r#"{"nextExpectedRanges":["5242880-"]}"#);
        }
        let range = request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-range")).unwrap().1.clone();
        assert!(!request.headers.keys().any(|k| k.eq_ignore_ascii_case("authorization")), "a pre-signed address");
        let mut pieces = own.lock().unwrap();
        pieces.push(range);
        match pieces.len() {
            1 => respond(202, r#"{"nextExpectedRanges":["5242880-"]}"#),
            2 => respond(503, ""),
            3 => respond(202, r#"{"nextExpectedRanges":["10485760-"]}"#),
            _ => respond(201, r#"{"id":"mine"}"#),
        }
    })
    .await;
    let (store, _, _dir) = upload(&server, ROOM, "big.pdf", &vec![7; SIZE]).await;
    assert!(store.pending_uploads().is_empty());
    assert!(drive.puts.lock().unwrap()[0].0.contains("big%201.pdf"), "{:?}", drive.puts.lock().unwrap());
    let total = SIZE;
    assert_eq!(
        *pieces.lock().unwrap(),
        [
            format!("bytes 0-5242879/{total}"),
            format!("bytes 5242880-10485759/{total}"),
            format!("bytes 5242880-10485759/{total}"),
            format!("bytes 10485760-{}/{total}", total - 1),
        ]
    );
}

#[tokio::test]
async fn a_file_refused_for_now_is_tried_again() {
    let (drive, answer) = drive(&[]);
    let first = AtomicUsize::new(0);
    let server = FakeHttp::start(move |request| {
        if request.method == "PUT" && first.fetch_add(1, Ordering::SeqCst) < 3 {
            return respond(429, "{}");
        }
        answer(request)
    })
    .await;
    let (store, _uploads, _dir) = upload(&server, ROOM, "a.pdf", b"bytes").await;
    eventually("the file never left", || store.pending_uploads().is_empty()).await;
    assert_eq!(drive.posts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_just_sent_message_teams_does_not_know_yet_can_be_edited() {
    let now = chrono::Utc::now().timestamp_millis();
    let reads = AtomicUsize::new(0);
    let (server, _store, teams) = account(move |request| match request.method.as_str() {
        "GET" if reads.fetch_add(1, Ordering::SeqCst) == 0 => respond(404, "{}"),
        "GET" => respond(200, &message(now).to_string()),
        _ => respond(200, "{}"),
    })
    .await;
    teams.edit(&format!("{ROOM}/{now}"), "after").await.unwrap();
    assert_eq!(count(&server, |r| r.method == "PUT" && r.body.contains("after")), 1);
}

#[tokio::test]
async fn a_delete_carries_a_length() {
    let (server, _store, teams) = account(|_| respond(200, "{}")).await;
    let _ = teams.delete(&format!("{ROOM}/100")).await;
    let request = server.requests().into_iter().find(|r| r.method == "DELETE").unwrap();
    assert!(request.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("content-length") && v == "0"));
}
