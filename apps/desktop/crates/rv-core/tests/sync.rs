mod common;

use std::sync::Arc;

use common::{FakeHttp, Request, Response, respond};
use rv_core::normalize::{Message, Room, Subscription};
use rv_core::rest::{Credentials, RestClient};
use rv_core::store::Store;
use rv_core::sync::SyncEngine;
use serde_json::json;

async fn engine(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> (FakeHttp, Arc<Store>, SyncEngine) {
    let server = FakeHttp::start(handler).await;
    let store = Arc::new(Store::in_memory().unwrap());
    let rest = RestClient::new(server.url.clone());
    rest.set_credentials(Some(Credentials { auth_token: "tok".into(), user_id: "me".into() }));
    let sync = SyncEngine::new(store.clone(), rest, "me", "me");
    (server, store, sync)
}

fn message(id: &str, text: &str, updated_at: i64) -> Message {
    Message {
        id: id.into(),
        rid: "r".into(),
        text: Some(text.into()),
        ts: 1000,
        author_id: "u".into(),
        updated_at,
        ..Default::default()
    }
}

fn param<'a>(r: &'a Request, key: &str) -> Option<&'a str> {
    r.target.split_once('?')?.1.split('&').find_map(|p| p.strip_prefix(&format!("{key}=")))
}

#[tokio::test]
async fn room_catch_up_applies_edits_then_deletions() {
    let (server, store, sync) = engine(|r| {
        let doc = json!({"_id":"m1","rid":"r","msg":"edited","ts":{"$date":1000},"_updatedAt":{"$date":5000},"u":{"_id":"u"}});
        match param(r, "type") {
            Some("UPDATED") => respond(200, &json!({"success":true,"result":{"updated":[doc],"cursor":{"next":null}}}).to_string()),
            Some("DELETED") => respond(
                200,
                &json!({"success":true,"result":{"deleted":[{"_id":"m2","_deletedAt":{"$date":6000}}],"cursor":{"next":null}}}).to_string(),
            ),
            _ => respond(400, "{}"),
        }
    })
    .await;
    store.write(|w| {
        w.upsert_message(&message("m1", "original", 1000));
        w.upsert_message(&message("m2", "doomed", 1000));
        w.write_cursor("r", "messages", 1000);
    });
    sync.catch_up_room("r").await.unwrap();
    let texts: Vec<String> = store.messages("r", 10).iter().filter_map(|m| m.text.clone()).collect();
    assert_eq!(texts, ["edited"]);
    assert_eq!(store.cursor("r", "messages"), Some(5000));
    assert_eq!(store.cursor("r", "messages-deleted-v2"), Some(6000));
    let kinds: Vec<String> = server.requests().iter().filter_map(|r| param(r, "type").map(str::to_owned)).collect();
    assert_eq!(kinds, ["UPDATED", "DELETED"]);
}

#[tokio::test]
async fn a_room_without_cursor_is_left_alone() {
    let (server, _store, sync) = engine(|_| respond(500, "{}")).await;
    sync.catch_up_room("r").await.unwrap();
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn reconciliation_keeps_a_new_room_and_its_queued_send() {
    let store = Arc::new(Store::in_memory().unwrap());
    let arriving = store.clone();
    let server = FakeHttp::start(move |_| {
        arriving.write(|w| {
            w.upsert_room(&Room { rid: "new".into(), kind: "c".into(), updated_at: 1, ..Default::default() });
            w.upsert_subscription(&Subscription { rid: "new".into(), open: true, updated_at: 1, ..Default::default() });
            w.insert_outbox("draft", "new", "hello", None);
        });
        respond(200, r#"{"success":true,"update":[{"rid":"kept"}]}"#)
    })
    .await;
    let rest = RestClient::new(server.url.clone());
    rest.set_credentials(Some(Credentials { auth_token: "tok".into(), user_id: "me".into() }));
    let sync = SyncEngine::new(store.clone(), rest, "me", "me");
    store.write(|w| {
        w.upsert_subscription(&Subscription { rid: "gone".into(), updated_at: 1, ..Default::default() });
        w.insert_outbox("old", "gone", "obsolete", None);
    });
    sync.reconcile_rooms().await.unwrap();
    assert_eq!(store.rooms()[0].rid, "new");
    let queued = store.pending_outbox();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].id, "draft");
}

#[tokio::test]
async fn reconciliation_purges_rooms_gone_from_the_server() {
    let (_server, store, sync) =
        engine(|_| respond(200, &json!({"success":true,"update":[{"rid":"kept","_id":"s1"}],"remove":[]}).to_string()))
            .await;
    store.write(|w| {
        for rid in ["kept", "gone"] {
            w.upsert_room(&Room { rid: rid.into(), kind: "c".into(), updated_at: 1, ..Default::default() });
            w.upsert_subscription(&Subscription { rid: rid.into(), open: true, updated_at: 1, ..Default::default() });
        }
    });
    sync.reconcile_rooms().await.unwrap();
    let rooms: Vec<String> = store.rooms().into_iter().map(|r| r.rid).collect();
    assert_eq!(rooms, ["kept"]);

    let (_server, store, sync) = engine(|_| respond(200, &json!({"success":true,"update":[]}).to_string())).await;
    store.write(|w| {
        w.upsert_room(&Room { rid: "kept".into(), kind: "c".into(), updated_at: 1, ..Default::default() });
        w.upsert_subscription(&Subscription { rid: "kept".into(), open: true, updated_at: 1, ..Default::default() });
    });
    sync.reconcile_rooms().await.unwrap();
    assert_eq!(store.rooms().len(), 1, "an empty list is not trusted");
}

#[tokio::test]
async fn empty_self_dm_history_still_checks_deletions_since_the_first_confirmed_send() {
    let (server, store, sync) = engine(|r| match param(r, "type") {
        Some("UPDATED") => respond(200, r#"{"result":{"updated":[],"cursor":{"next":null}}}"#),
        Some("DELETED") => respond(
            200,
            r#"{"result":{"deleted":[{"_id":"mine","_deletedAt":{"$date":2000}}],"cursor":{"next":null}}}"#,
        ),
        _ => respond(200, r#"{"messages":[]}"#),
    })
    .await;
    store.write(|w| {
        w.upsert_message(&Message { author_id: "me".into(), ..message("mine", "saved", 1000) });
        w.upsert_message(&message("sending", "draft", 0));
        w.write_cursor("r", "messages-deleted", 3000);
    });
    sync.load_history("r", "d", None).await.unwrap();
    sync.catch_up_room("r").await.unwrap();
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].path().ends_with("im.history"));
    assert_eq!(param(&requests[2], "next"), Some("1000"));
    assert_eq!(store.cursor("r", "messages-deleted-v2"), Some(2000));
    let remaining = store.messages("r", 10);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, "sending");
}

#[tokio::test]
async fn a_pruned_room_reads_every_deletion_past_one_catch_up() {
    let (server, store, sync) = engine(|r| {
        assert_eq!(param(r, "type"), Some("DELETED"));
        let from: i64 = param(r, "next").unwrap().parse().unwrap();
        let page = from / 1000;
        let next = (page < 5).then(|| (from + 1000).to_string());
        let deleted = json!([{"_id": format!("m{page}"), "_deletedAt": {"$date": from}}]);
        respond(200, &json!({"success":true,"result":{"deleted":deleted,"cursor":{"next":next}}}).to_string())
    })
    .await;
    store.write(|w| {
        for page in 1..=5 {
            w.upsert_message(&message(&format!("m{page}"), "pruned", 1000));
        }
    });
    sync.catch_up_bulk_deletion("r").await;
    assert!(store.messages("r", 10).is_empty());
    assert!(server.requests().len() <= 8);
}
