//! A Teams account against a fake aggregator and chat service: the list with
//! its read state, history paged through the backward link, a room catch-up,
//! and the token each service is sent.
mod common;

use std::sync::Arc;

use common::{FakeHttp, Request, Response, respond};
use rv_core::session::SessionInfo;
use rv_core::store::Store;
use rv_core::teams::auth::{Routes, TeamsAccount, Tokens};
use rv_core::teams::sync::TeamsSync;
use serde_json::{Value, json};
use zeroize::Zeroizing;

const ME: &str = "8:orgid:00000000-0000-4000-8000-0000000000aa";
const ROOM: &str = "19:chat@thread.v2";
const HIDDEN_PERSON: &str = "8:orgid:00000000-0000-4000-8000-000000000002";
const HIDDEN_CHAT: &str = "19:00000000-0000-4000-8000-000000000002_00000000-0000-4000-8000-0000000000aa@unq.gbl.spaces";
const NEWCOMER: &str = "8:orgid:00000000-0000-4000-8000-0000000000bb";
const NEW_CHAT: &str = "19:00000000-0000-4000-8000-0000000000aa_00000000-0000-4000-8000-0000000000bb@unq.gbl.spaces";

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

fn message(id: i64, text: &str) -> Value {
    json!({
        "id": id.to_string(), "messagetype": "RichText/Html", "contenttype": "text",
        "content": format!("<p>{text}</p>"), "from": "https://x/v1/users/ME/contacts/8:orgid:bob",
        "imdisplayname": "Bob", "originalarrivaltime": chrono::DateTime::from_timestamp_millis(id).unwrap().to_rfc3339(),
        "version": id.to_string(),
    })
}

fn sync(server: &FakeHttp) -> (Arc<Store>, TeamsSync) {
    let store = Arc::new(Store::in_memory().unwrap());
    (store.clone(), TeamsSync::new(store, tokens(server), ME, "Me"))
}

fn tokens(server: &FakeHttp) -> Arc<Tokens> {
    let base = server.url.as_str().trim_end_matches('/');
    let routes = Routes {
        chat: format!("{base}/api/chatsvc/fr"),
        aggregator: format!("{base}/api/csa/emea"),
        ..Default::default()
    };
    Tokens::preset(&rv_core::teams::session(&info()).unwrap(), routes, "skype-x", "agg-y")
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

fn handler(server_url: String) -> impl Fn(&Request) -> Response + Send + Sync + 'static {
    move |request: &Request| {
        let path = request.path();
        if path.starts_with("/api/csa/") {
            assert_eq!(header(request, "authorization"), Some("Bearer agg-y"));
            return respond(
                200,
                &json!({
                    "chats": [{"id": ROOM, "chatType": "chat", "isOneOnOne": true, "isRead": false,
                        "members": [{"mri": ME}, {"mri": "8:orgid:bob"}],
                        "lastMessage": {"messageType": "RichText/Html", "content": "<p>new</p>", "from": "8:orgid:bob",
                            "imDisplayName": "Bob", "composeTime": "2026-10-20T10:00:00Z", "id": "300"}},
                        {"id": HIDDEN_CHAT, "chatType": "chat", "isOneOnOne": true, "isRead": true, "hidden": true,
                            "members": [{"mri": ME}, {"mri": HIDDEN_PERSON}]}],
                    "teams": [{"id": "team", "displayName": "Ops", "channels": [
                        {"id": "19:general@thread.tacv2", "displayName": "General", "isMessageRead": true}]}],
                })
                .to_string(),
            );
        }
        assert_eq!(header(request, "authentication"), Some("skypetoken=skype-x"));
        if path.ends_with("/users/ME/conversations") {
            return respond(200, &json!({"conversations": [], "_metadata": {}}).to_string());
        }
        if request.method == "GET" && path.ends_with(&format!("/users/ME/conversations/{NEW_CHAT}")) {
            return respond(
                200,
                &json!({"id": NEW_CHAT, "threadProperties": {"threadType": "chat"},
                    "lastMessage": {"id": "1792540700000", "messagetype": "RichText/Html", "content": "<p>hello</p>",
                        "from": format!("https://x/v1/users/ME/contacts/{NEWCOMER}"), "imdisplayname": "Nina",
                        "composetime": "2026-10-20T10:00:00Z"}})
                .to_string(),
            );
        }
        if request.method == "POST" && path.ends_with("/v1/threads") {
            let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
            assert_eq!(body["properties"]["threadType"], "chat");
            assert_eq!(body["members"].as_array().unwrap().len(), 3, "me and the two others");
            return respond(
                201,
                &json!({"threadResource": {"id": "19:group@thread.v2", "type": "Thread"}}).to_string(),
            );
        }
        if request.method == "PUT" && path.ends_with("/v1/threads/19:group@thread.v2/properties") {
            assert!(request.target.contains("name=topic"));
            assert_eq!(serde_json::from_str::<serde_json::Value>(&request.body).unwrap()["topic"], "Devs");
            return respond(200, "{}");
        }
        assert!(path.contains("/conversations/19:chat@thread.v2/messages"), "{path}");
        let query = request.target.split_once('?').map(|(_, q)| q).unwrap_or_default();
        if query.contains("syncState=older") {
            return respond(200, &json!({"messages": [message(100, "first")], "_metadata": {}}).to_string());
        }
        if query.contains("startTime=200") {
            return respond(
                200,
                &json!({"messages": [message(300, "new"), message(200, "second edited")]}).to_string(),
            );
        }
        let back = format!("{}api/chatsvc/fr/v1/users/ME/conversations/{ROOM}/messages?syncState=older", server_url);
        let mut gone = message(250, "");
        gone["properties"] = json!({"deletetime": "251"});
        respond(
            200,
            &json!({"messages": [gone, message(200, "second")], "_metadata": {"backwardLink": back}}).to_string(),
        )
    }
}

#[tokio::test]
async fn the_list_history_and_catch_up() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, sync) = sync(&server);

    sync.catch_up_global().await.unwrap();
    let rooms = store.rooms();
    let chat = rooms.iter().find(|r| r.rid == ROOM).expect("the chat");
    assert_eq!((chat.name.as_str(), chat.alert), ("Bob", true));
    let general = rooms.iter().find(|r| r.rid == "19:general@thread.tacv2").expect("the channel");
    assert_eq!((general.group_name.as_deref(), general.alert), (Some("Ops"), false));

    let page = sync.load_history(ROOM, None).await.unwrap();
    assert_eq!(page.count, 2);
    let ids: Vec<String> = store.messages(ROOM, 50).into_iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![format!("{ROOM}/200")], "the deleted message is not stored");

    let older = sync.load_history(ROOM, Some(200)).await.unwrap();
    assert_eq!(older.count, 1);
    assert!(store.messages(ROOM, 50).iter().any(|m| m.id == format!("{ROOM}/100")));

    sync.catch_up_room(ROOM).await.unwrap();
    let texts: Vec<Option<String>> = store.messages(ROOM, 50).into_iter().map(|m| m.text).collect();
    assert!(texts.contains(&Some("new".into())) && texts.contains(&Some("second edited".into())), "{texts:?}");
    assert!(server.requests().iter().any(|r| r.target.contains("startTime=200")));
}

#[tokio::test]
async fn send_edit_react_delete_and_mark_read() {
    let server = FakeHttp::start(|request: &Request| {
        assert_eq!(header(request, "authentication"), Some("skypetoken=skype-x"));
        match (request.method.as_str(), request.path().ends_with("/messages")) {
            ("POST", true) => respond(201, r#"{"OriginalArrivalTime":1792540504421}"#),
            ("GET", _) => respond(200, &message(500, "fetched").to_string()),
            _ => respond(200, ""),
        }
    })
    .await;
    let (store, sync) = sync(&server);
    let id = sync.send(ROOM, None, "hi <there>", "c-1").await.unwrap();
    assert_eq!(id, "1792540504421");
    let sent: Value = serde_json::from_str(&server.requests()[0].body).unwrap();
    assert_eq!(
        (sent["content"].as_str(), sent["clientmessageid"].as_str()),
        (Some("<p>hi &lt;there&gt;</p>"), Some("c-1"))
    );

    let msg = format!("{ROOM}/500");
    sync.react(&msg, ":thumbsup:", true).await.unwrap();
    sync.react(&msg, "thumbsup", false).await.unwrap();
    sync.react(&msg, "fire", true).await.unwrap();
    assert!(sync.react(&msg, "not_an_emoji", true).await.is_err(), "only glyphs Teams has a key for are sent");
    sync.edit(&msg, "changed").await.unwrap();
    sync.delete(&msg).await.unwrap();
    let requests = server.requests();
    let reacts: Vec<&Request> = requests.iter().filter(|r| r.target.contains("name=emotions")).collect();
    assert_eq!(reacts.len(), 3);
    assert_eq!((reacts[0].method.as_str(), reacts[1].method.as_str()), ("PUT", "DELETE"));
    assert_eq!(serde_json::from_str::<Value>(&reacts[0].body).unwrap()["emotions"]["key"], "like");
    assert_eq!(serde_json::from_str::<Value>(&reacts[2].body).unwrap()["emotions"]["key"], "fire");
    assert!(
        requests.iter().any(|r| r.method == "PUT" && r.path().ends_with("/messages/500") && r.body.contains("changed"))
    );
    assert!(requests.iter().any(|r| r.method == "DELETE" && r.path().ends_with("/messages/500")));

    assert!(store.messages(ROOM, 50).iter().any(|m| m.id == msg), "the reaction answer was stored");
    sync.mark_read(ROOM).await.unwrap();
    sync.mark_read(ROOM).await.unwrap();
    let marks: Vec<Request> =
        server.requests().into_iter().filter(|r| r.target.contains("name=consumptionhorizon")).collect();
    assert_eq!(marks.len(), 1, "an unchanged room is not marked twice");
    let horizon =
        serde_json::from_str::<Value>(&marks[0].body).unwrap()["consumptionhorizon"].as_str().unwrap().to_owned();
    assert!(horizon.starts_with("500;") && horizon.ends_with(";500"), "{horizon}");
}

#[tokio::test]
async fn pushed_messages_update_the_room_and_only_others_notify() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();

    let link = format!("https://x/v1/users/ME/conversations/{ROOM}");
    let mut theirs = message(1792540600000, "pushed");
    theirs["conversationLink"] = json!(link);
    let notified = sync.apply_event("NewMessage", &theirs).await.expect("a new message from Bob");
    assert_eq!(notified.text.as_deref(), Some("pushed"));
    let room = store.rooms().into_iter().find(|r| r.rid == ROOM).unwrap();
    assert_eq!((room.last_message.as_deref(), room.alert), (Some("pushed"), true));
    assert!(sync.apply_event("NewMessage", &theirs).await.is_none(), "the same message twice notifies once");

    let mut mine = message(1792540610000, "mine");
    mine["conversationLink"] = json!(link);
    mine["from"] = json!(format!("https://x/v1/users/ME/contacts/{ME}"));
    assert!(sync.apply_event("NewMessage", &mine).await.is_none());
    assert!(!store.rooms().into_iter().find(|r| r.rid == ROOM).unwrap().alert, "my own message reads the room");

    let mut gone = message(1792540600000, "");
    gone["conversationLink"] = json!(link);
    gone["properties"] = json!({"deletetime": "1"});
    assert!(sync.apply_event("MessageUpdate", &gone).await.is_none());
    assert!(!store.messages(ROOM, 50).iter().any(|m| m.id == format!("{ROOM}/1792540600000")));
}

#[tokio::test]
async fn a_chat_call_ended_after_a_restart_leaves_no_join_card() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, before) = sync(&server);
    before.catch_up_global().await.unwrap();
    let event = |id: i64, content: &str| {
        let mut raw = message(id, "");
        raw["messagetype"] = json!("Event/Call");
        raw["content"] = json!(content);
        raw["conversationLink"] = json!(format!("https://x/v1/users/ME/conversations/{ROOM}"));
        raw
    };
    let started = "<callEventType>callStarted</callEventType><callId>c-1</callId><partlist/>";
    let ended = "<ended/><callId>c-1</callId><partlist><part><duration>90</duration></part></partlist>";
    before.apply_event("NewMessage", &event(1792540600000, started)).await;
    let calls = || -> Vec<_> {
        let rows = store.messages(ROOM, 50).into_iter();
        rows.filter_map(|m| Some((m.id, m.system_type.filter(|kind| kind.starts_with("videoconf"))?, m.text))).collect()
    };
    let id = format!("{ROOM}/1792540600000");
    assert_eq!(calls(), [(id.clone(), "videoconf".to_owned(), Some(String::new()))]);

    let after = TeamsSync::new(store.clone(), tokens(&server), ME, "Me");
    after.apply_event("NewMessage", &event(1792540690000, ended)).await;
    assert_eq!(calls(), [(id, "videoconf-ended".to_owned(), Some("90".to_owned()))]);
}

#[tokio::test]
async fn a_first_message_from_someone_new_lists_its_chat_at_once() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    assert!(!store.rooms().iter().any(|r| r.rid == NEW_CHAT));

    let mut first = message(1792540700000, "hello");
    first["conversationLink"] = json!(format!("https://x/v1/users/ME/conversations/{NEW_CHAT}"));
    first["from"] = json!(format!("https://x/v1/users/ME/contacts/{NEWCOMER}"));
    first["imdisplayname"] = json!("Nina");
    let notified = sync.apply_event("NewMessage", &first).await.expect("the newcomer's message notifies");
    assert_eq!(notified.text.as_deref(), Some("hello"));
    let room = store.rooms().into_iter().find(|r| r.rid == NEW_CHAT).expect("the new chat is listed at once");
    assert_eq!((room.last_message.as_deref(), room.alert), (Some("hello"), true));
    assert!(store.messages(NEW_CHAT, 50).iter().any(|m| m.text.as_deref() == Some("hello")));
}

#[tokio::test]
async fn a_location_only_group_opens_survives_sync_and_accepts_the_first_message() {
    let server = FakeHttp::start(|request| {
        if request.method == "POST" && request.path().ends_with("/v1/threads") {
            if header(request, "authentication") != Some("skypetoken=skype-x")
                || header(request, "authorization") != Some("Bearer spaces-fixture")
            {
                return respond(403, "{}");
            }
            if header(request, "x-ms-client-version").is_none() || header(request, "accept") != Some("application/json")
            {
                return respond(400, "{}");
            }
            let body: Value = serde_json::from_str(&request.body).unwrap();
            assert_eq!(
                body["members"],
                json!([
                    {"id": ME, "role": "Admin"},
                    {"id": NEWCOMER, "role": "Admin"},
                    {"id": HIDDEN_PERSON, "role": "Admin"}
                ])
            );
            let mut answer = respond(201, "{}");
            answer.headers.push((
                "Location".into(),
                "https://emea.ng.msg.teams.microsoft.com/v1/threads/19%3Anew%40thread.v2?view=full".into(),
            ));
            return answer;
        }
        if request.method == "POST" && request.path().ends_with("/conversations/19:new@thread.v2/messages") {
            assert_eq!(header(request, "authorization"), None);
            return respond(201, r#"{"OriginalArrivalTime":"123"}"#);
        }
        handler(String::new())(request)
    })
    .await;
    let (store, sync) = sync(&server);
    sync.directory.remember(NEWCOMER, "Ada");
    sync.directory.remember(HIDDEN_PERSON, "Uma");
    let rid = sync.open_group(&[NEWCOMER.to_owned(), HIDDEN_PERSON.to_owned()]).await.unwrap();
    assert_eq!(rid, "19:new@thread.v2");
    assert_eq!(server.requests().len(), 1);
    assert!(store.rooms().iter().any(|room| room.rid == rid && room.name == "Ada, Uma"));
    sync.catch_up_global().await.unwrap();
    assert!(store.rooms().iter().any(|room| room.rid == rid));
    assert_eq!(sync.send(&rid, None, "hello", "321").await.unwrap(), "123");
    assert_eq!(server.requests().iter().filter(|r| r.path().ends_with("/v1/threads")).count(), 1);
}

#[tokio::test]
async fn a_refused_group_is_neither_reposted_nor_listed() {
    let server = FakeHttp::queue(vec![respond(403, "{}")]).await;
    let (store, sync) = sync(&server);
    let error = sync.open_group(&[NEWCOMER.to_owned(), HIDDEN_PERSON.to_owned()]).await.unwrap_err();
    assert_eq!(error.status, 403);
    assert_eq!(server.requests().len(), 1);
    assert!(store.rooms().is_empty());
}

#[tokio::test]
async fn a_group_chat_is_created_listed_and_renamed() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();

    let (a, b) = ("8:orgid:00000000-0000-4000-8000-000000000001", "8:orgid:00000000-0000-4000-8000-000000000002");
    sync.directory.remember(a, "Fairouz");
    sync.directory.remember(b, "Emilie");
    let rid = sync.open_group(&[a.to_owned(), b.to_owned()]).await.unwrap();
    assert_eq!(rid, "19:group@thread.v2");
    let room = store.rooms().into_iter().find(|r| r.rid == rid).expect("listed at once");
    assert_eq!(room.name.as_str(), "Fairouz, Emilie");
    assert!(sync.renamable(&rid));
    sync.rename(&rid, "Devs", "tenant").await.unwrap();
    let room = store.rooms().into_iter().find(|r| r.rid == rid).unwrap();
    assert_eq!(room.name.as_str(), "Devs");
    assert!(!sync.renamable(ROOM), "a one-to-one keeps its name");
    assert!(sync.open_group(&["nobody@example.com".to_owned(), a.to_owned()]).await.is_err());
}

#[tokio::test]
async fn a_chat_teams_hides_is_listed_again_once_opened_here() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();
    assert!(!store.rooms().iter().any(|r| r.rid == HIDDEN_CHAT), "hidden until asked for");

    assert_eq!(sync.open_direct(HIDDEN_PERSON).await.unwrap(), HIDDEN_CHAT);
    assert!(store.rooms().iter().any(|r| r.rid == HIDDEN_CHAT), "listed, so the room can open");

    sync.catch_up_global().await.unwrap();
    sync.reconcile_rooms().await.unwrap();
    assert!(store.rooms().iter().any(|r| r.rid == HIDDEN_CHAT), "the next catch-up does not hide it again");
}

#[tokio::test]
async fn a_new_one_on_one_is_listed_before_its_first_message() {
    let url = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let shared = url.clone();
    let server = FakeHttp::start(move |r| handler(shared.lock().unwrap().clone())(r)).await;
    *url.lock().unwrap() = server.url.to_string();
    let (store, sync) = sync(&server);
    sync.catch_up_global().await.unwrap();

    let her = "8:orgid:00000000-0000-4000-8000-000000000001";
    sync.directory.remember(her, "Fairouz");
    let rid = sync.open_direct(her).await.unwrap();
    assert_eq!(rid, "19:00000000-0000-4000-8000-000000000001_00000000-0000-4000-8000-0000000000aa@unq.gbl.spaces");
    assert_eq!(sync.open_direct(her).await.unwrap(), rid, "opening it again finds the same chat");
    let room = store.rooms().into_iter().find(|r| r.rid == rid).expect("listed at once");
    assert_eq!((room.name.as_str(), room.alert), ("Fairouz", false));

    sync.catch_up_global().await.unwrap();
    sync.reconcile_rooms().await.unwrap();
    assert!(store.rooms().iter().any(|r| r.rid == rid), "kept until Teams lists it");
    assert!(sync.open_direct("nobody@example.com").await.is_err(), "a handle no search gave");
}

#[tokio::test]
async fn starting_the_same_group_again_checks_the_roster_and_opens_it_once() {
    let roster = json!({"id":"19:g@thread.v2", "properties":{"threadType":"chat"},
        "members":[{"id":ME},{"id":NEWCOMER},{"id":HIDDEN_PERSON}]});
    let server = FakeHttp::queue(vec![
        respond(201, r#"{"threadResource":{"id":"19:g@thread.v2"}}"#),
        respond(200, &roster.to_string()),
    ])
    .await;
    let (store, sync) = sync(&server);
    let mut people = [NEWCOMER.to_owned(), HIDDEN_PERSON.to_owned()];
    let rid = sync.open_group(&people).await.unwrap();
    people.reverse();
    assert_eq!(sync.open_group(&people).await.unwrap(), rid);
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].method, "GET");
    assert!(requests[1].path().ends_with("/v1/threads/19:g@thread.v2"));
    assert_eq!(store.rooms().len(), 1);
}

/// A chat service that keeps every POST as a message of its own, as Teams
/// does (probed 2026-12-23), and answers a read as `read` says.
async fn chat_with_outbox(
    read: impl Fn(usize) -> Option<Response> + Send + Sync + 'static,
    post: impl Fn(usize) -> Option<Response> + Send + Sync + 'static,
) -> (FakeHttp, Arc<Store>, TeamsSync, rv_core::outbox::Outbox, Arc<std::sync::Mutex<Vec<Value>>>) {
    let held: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
    let (kept, reads) = (held.clone(), std::sync::atomic::AtomicUsize::new(0));
    let server = FakeHttp::start(move |request: &Request| {
        let mut held = kept.lock().unwrap();
        if request.method == "POST" {
            let sent: Value = serde_json::from_str(&request.body).unwrap();
            let id = chrono::Utc::now().timestamp_millis() + held.len() as i64;
            let mut stored = message(id, "hello");
            stored["from"] = json!(format!("https://x/v1/users/ME/contacts/{ME}"));
            stored["clientmessageid"] = sent["clientmessageid"].clone();
            held.push(stored);
            return post(held.len()).unwrap_or_else(|| respond(201, &json!({"OriginalArrivalTime": id}).to_string()));
        }
        let n = reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        read(n).unwrap_or_else(|| respond(200, &json!({"messages": *held}).to_string()))
    })
    .await;
    let store = Arc::new(Store::in_memory().unwrap());
    let rest = rv_core::rest::RestClient::new(server.url.clone());
    let engine = rv_core::sync::SyncEngine::for_teams(store.clone(), rest.clone(), tokens(&server), "Me", ME);
    let teams = TeamsSync::new(store.clone(), tokens(&server), ME, "Me");
    let outbox = rv_core::outbox::Outbox::new(store.clone(), rest, Arc::new(engine), ME, "Me");
    (server, store, teams, outbox, held)
}

fn shown(store: &Store) -> Vec<(String, Option<String>)> {
    store.messages(ROOM, 50).into_iter().map(|m| (m.id, m.outbox_status)).collect()
}

fn id_of(raw: &Value) -> String {
    format!("{ROOM}/{}", raw["id"].as_str().unwrap())
}

#[tokio::test]
async fn an_accepted_message_the_chat_does_not_show_yet_is_not_a_failed_one() {
    let empty = || respond(200, r#"{"messages": []}"#);
    let (server, store, teams, outbox, held) = chat_with_outbox(move |_| Some(empty()), |_| None).await;
    let row = outbox.enqueue(ROOM, "hello", None);
    outbox.process().await;
    let sent = held.lock().unwrap()[0].clone();
    assert_eq!(shown(&store), [(id_of(&sent), None)]);
    outbox.retry(&row);
    outbox.process().await;
    assert_eq!(server.requests().iter().filter(|r| r.method == "POST").count(), 1);
    teams.ingest_one(ROOM, &sent);
    assert_eq!(shown(&store), [(id_of(&sent), None)], "Teams' own copy takes the row's place");
}

#[tokio::test]
async fn an_explicit_retry_looks_for_the_message_before_sending_it_again() {
    let (server, store, _, outbox, held) =
        chat_with_outbox(|n| (n < 2).then(|| respond(200, r#"{"messages": []}"#)), |_| Some(respond(502, ""))).await;
    let row = outbox.enqueue(ROOM, "hello", None);
    outbox.process().await;
    assert_eq!(shown(&store), [(row.clone(), Some("failed".into()))]);
    outbox.retry(&row);
    outbox.process().await;
    let sent = held.lock().unwrap().clone();
    assert_eq!((sent.len(), server.requests().iter().filter(|r| r.method == "POST").count()), (1, 1));
    assert_eq!(shown(&store), [(id_of(&sent[0]), None)]);
}

#[tokio::test]
async fn a_pushed_copy_ends_the_send_still_waiting() {
    let (_server, store, teams, outbox, held) =
        chat_with_outbox(|_| Some(respond(503, "")), |_| Some(respond(502, ""))).await;
    let row = outbox.enqueue(ROOM, "hello", None);
    outbox.process().await;
    assert_eq!(shown(&store), [(row, Some("pending".into()))]);
    let mut pushed = held.lock().unwrap()[0].clone();
    pushed["conversationLink"] = json!(format!("https://x/v1/users/ME/conversations/{ROOM}"));
    teams.apply_event("NewMessage", &pushed).await;
    assert_eq!(shown(&store), [(id_of(&pushed), None)]);
    assert!(store.pending_outbox().is_empty());
}

#[tokio::test]
async fn a_message_teams_took_twice_shows_once_and_is_deleted_whole() {
    let (server, store, teams, _outbox, _) = chat_with_outbox(|_| None, |_| None).await;
    let copy = |id: i64, from: &str| {
        let mut m = message(id, "hello");
        m["from"] = json!(format!("https://x/v1/users/ME/contacts/{from}"));
        m["clientmessageid"] = json!("77");
        m["conversationLink"] = json!(format!("https://x/v1/users/ME/conversations/{ROOM}"));
        m
    };
    let (first, second) = (copy(1000, ME), copy(2000, ME));
    teams.ingest_one(ROOM, &second);
    teams.ingest_one(ROOM, &first);
    teams.apply_event("NewMessage", &second).await;
    assert_eq!(shown(&store), [(id_of(&first), None)], "whichever came first");
    teams.ingest_one(ROOM, &copy(3000, "8:orgid:bob"));
    assert_eq!(shown(&store).len(), 2, "someone else's client id proves nothing");
    teams.delete(&id_of(&first)).await.unwrap();
    let deleted: Vec<String> = server
        .requests()
        .iter()
        .filter(|r| r.method == "DELETE")
        .map(|r| r.path().rsplit('/').next().unwrap().to_owned())
        .collect();
    assert_eq!(deleted, ["1000", "2000"]);
    let mut gone = second.clone();
    gone["properties"] = json!({"deletetime": "2500"});
    teams.apply_event("MessageUpdate", &gone).await;
    assert_eq!(shown(&store).len(), 1);
}

#[test]
fn words_written_in_teams_show_as_they_were_typed() {
    use rv_core::teams::translate::html_to_markdown;
    for (html, shown) in [
        ("<p><strong>Note: </strong>text</p>", "Note: text"),
        ("<p>foo<strong>bar</strong> <em>x</em>y</p>", "foobar xy"),
        ("<p>__init__ 2*3*4 ~a~ `b` snake_case</p>", "__init__ 2*3*4 ~a~ `b` snake_case"),
        ("<p># no</p>", "# no"),
        ("<p>1. no</p>", "1. no"),
        (r"<p>\\srv\_x C:\_y</p>", r"\\srv\_x C:\_y"),
        ("<p><b>2*3*4</b></p>", "2*3*4"),
        ("<a href=\"https://x.y/A_(b)\">[J-1] x</a>", "[J-1] x"),
    ] {
        assert_eq!(rv_core::runs::preview(&html_to_markdown(html)), shown, "{html}");
    }
}
