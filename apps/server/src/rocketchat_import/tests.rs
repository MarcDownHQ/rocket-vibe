use std::collections::HashMap;

use chrono::{DateTime, Utc};
use mongodb::bson::{self, Document, doc};
use sqlx::PgPool;

use super::changes::Pass;
use super::rooms::Member;
use super::{Import, Person, Report, Source, join_target};
use crate::{App, auth};

const PASSWORD: &str = "test-password-2026";

fn at(minute: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_780_000_000 + minute * 60, 0).unwrap()
}

fn date(minute: i64) -> bson::DateTime {
    bson::DateTime::from_millis(at(minute).timestamp_millis())
}

fn sent(id: &str, author: &str, minute: i64, text: &str) -> Document {
    doc! {
        "_id": id, "rid": "R", "msg": text,
        "u": {"_id": author, "username": author, "name": author},
        "ts": date(minute), "_updatedAt": date(minute),
    }
}

async fn import(app: &App) -> Import<'_> {
    let mut people = HashMap::new();
    let mut usernames = HashMap::new();
    for (id, username) in sqlx::query_as::<_, (String, String)>("SELECT id,username FROM users")
        .fetch_all(&app.pool)
        .await
        .unwrap()
    {
        usernames.insert(username.clone(), username.clone());
        people.insert(username.clone(), Person { id, username });
    }
    Import {
        app,
        source: Source::offline().await,
        report: Report::default(),
        people,
        usernames,
        renamed: HashMap::new(),
        emoji: HashMap::new(),
        data_epoch: String::new(),
        joins: HashMap::new(),
    }
}

/// Alice and Bob in one room the first pass has read: `m1` from Alice, `m2`
/// from Bob.
async fn imported(pool: PgPool) -> (App, String) {
    let app = App::from_pool(pool).await.unwrap();
    for name in ["alice", "bob"] {
        auth::create_user(&app, name, PASSWORD.into(), false)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO rooms(id,name,kind) VALUES('room','General','public')")
        .execute(&app.pool)
        .await
        .unwrap();
    let mut first = import(&app).await;
    let members = members(&first, None);
    first.join("room", &members).await.unwrap();
    let docs = vec![
        sent("m1", "alice", 1, "hello @bob"),
        sent("m2", "bob", 2, "hi"),
    ];
    let pass = Pass::first(at(0));
    assert_eq!(first.batch("room", docs, &pass).await.unwrap(), 2);
    drop(first);
    (app, "room".into())
}

fn members(import: &Import<'_>, read_until: Option<DateTime<Utc>>) -> Vec<Member> {
    ["alice", "bob"]
        .into_iter()
        .map(|name| Member {
            person: import.people[name].clone(),
            role: "member",
            favorite: false,
            read_until,
            room_key: None,
        })
        .collect()
}

async fn message(app: &App, id: &str) -> (String, bool, bool, i64, Option<DateTime<Utc>>) {
    sqlx::query_as("SELECT text,pinned,deleted,revision,edited_at FROM messages WHERE id=$1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

/// The messages told to connected clients since `position`, with their text.
async fn published(app: &App, position: i64) -> Vec<(String, String)> {
    sqlx::query_as("SELECT change #>> '{data,id}',COALESCE(change #>> '{data,text}','') FROM journal WHERE position>$1 AND change->>'type'='message_upsert' ORDER BY position")
        .bind(position)
        .fetch_all(&app.pool)
        .await
        .unwrap()
}

async fn position(app: &App) -> i64 {
    sqlx::query_scalar("SELECT position FROM instance WHERE singleton")
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn only_a_later_pass_publishes_new_messages_one_by_one(pool: PgPool) {
    let (app, room) = imported(pool).await;
    assert!(published(&app, 0).await.is_empty());
    let mut reply = sent("m3", "bob", 10, "in the thread");
    reply.insert("tmid", "m1");
    let docs = vec![sent("m2", "bob", 2, "hi"), reply];
    let mut later = import(&app).await;
    let pass = Pass::later(at(5));
    assert_eq!(later.batch(&room, docs.clone(), &pass).await.unwrap(), 1);
    let told: Vec<String> = published(&app, 0).await.into_iter().map(|m| m.0).collect();
    assert_eq!(told, ["rc-m3", "rc-m1"], "the reply, then its root");
    let before = position(&app).await;
    assert_eq!(later.batch(&room, docs, &pass).await.unwrap(), 0);
    assert_eq!(position(&app).await, before, "nothing new, nothing told");
}

#[sqlx::test]
async fn a_titled_card_keeps_its_link_once(pool: PgPool) {
    let (app, room) = imported(pool).await;
    let gif = "https://media.giphy.com/1.gif";
    let card = |id: &str, text: &str, attachment: Document| {
        let mut doc = sent(id, "bob", 3, text);
        doc.insert("attachments", vec![attachment]);
        doc
    };
    let docs = vec![
        card("gif", "", doc! {"title": "cat", "image_url": gif}),
        card("said", gif, doc! {"title": "cat", "image_url": gif}),
        card(
            "page",
            "",
            doc! {"title": "News", "title_link": "https://a.test/n", "image_url": gif},
        ),
        card(
            "local",
            "",
            doc! {"title": "scan", "title_link": "/file-upload/x"},
        ),
    ];
    let mut import = import(&app).await;
    import
        .batch(&room, docs, &Pass::first(at(0)))
        .await
        .unwrap();
    assert_eq!(message(&app, "rc-gif").await.0, format!("**cat**\n{gif}"));
    assert_eq!(
        message(&app, "rc-said").await.0,
        format!("**cat**\n\n{gif}")
    );
    assert_eq!(
        message(&app, "rc-page").await.0,
        "**News**\nhttps://a.test/n"
    );
    assert_eq!(message(&app, "rc-local").await.0, "**scan**");
}

#[sqlx::test]
async fn a_later_pass_brings_edits_pins_reactions_and_stars(pool: PgPool) {
    let (app, room) = imported(pool).await;
    let before = position(&app).await;
    let mut doc = sent("m1", "alice", 1, "hello again");
    doc.insert("editedAt", date(10));
    doc.insert("_updatedAt", date(11));
    doc.insert("pinned", true);
    doc.insert("pinnedAt", date(11));
    doc.insert("reactions", doc! {":+1:": {"usernames": ["bob"]}});
    doc.insert("starred", vec![doc! {"_id": "bob"}]);
    let mut later = import(&app).await;
    let pass = Pass::later(at(5));
    later.batch(&room, vec![doc.clone()], &pass).await.unwrap();
    let (text, pinned, _, revision, edited) = message(&app, "rc-m1").await;
    assert_eq!((text.as_str(), pinned), ("hello again", true));
    assert_eq!(edited, Some(at(10)));
    assert!(revision > before);
    let marks: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM message_reactions),(SELECT count(*) FROM message_stars),(SELECT count(*) FROM message_mentions)")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(marks, (1, 1, 0), "the edit withdrew the mention of Bob");
    assert_eq!(
        published(&app, before).await,
        [("rc-m1".to_owned(), "hello again".to_owned())]
    );
    assert_eq!(later.report.imported["messages_updated"], 1);

    let unchanged = position(&app).await;
    later.batch(&room, vec![doc.clone()], &pass).await.unwrap();
    assert_eq!(position(&app).await, unchanged);

    doc.insert("pinned", false);
    doc.insert("pinnedAt", date(20));
    doc.insert("_updatedAt", date(20));
    let pass = Pass::later(at(15));
    later.batch(&room, vec![doc], &pass).await.unwrap();
    assert!(!message(&app, "rc-m1").await.1, "unpinned on Rocket.Chat");
}

#[sqlx::test]
async fn what_was_done_on_vibez_since_stands(pool: PgPool) {
    let (app, room) = imported(pool).await;
    sqlx::query("UPDATE messages SET text='edited here',edited_at=$1,pinned=true WHERE id='rc-m1'")
        .bind(at(30))
        .execute(&app.pool)
        .await
        .unwrap();
    let mut doc = sent("m1", "alice", 1, "edited there first");
    doc.insert("editedAt", date(10));
    doc.insert("pinned", false);
    doc.insert("pinnedAt", date(3));
    doc.insert("_updatedAt", date(10));
    let mut later = import(&app).await;
    later
        .batch(&room, vec![doc], &Pass::later(at(5)))
        .await
        .unwrap();
    let (text, pinned, ..) = message(&app, "rc-m1").await;
    assert_eq!((text.as_str(), pinned), ("edited here", true));

    let bob = later.people["bob"].id.clone();
    sqlx::query("DELETE FROM members WHERE room_id=$1 AND user_id=$2")
        .bind(&room)
        .bind(&bob)
        .execute(&app.pool)
        .await
        .unwrap();
    let members = members(&later, None);
    assert!(later.join(&room, &members).await.unwrap().is_empty());
    assert_eq!(later.report.skipped["membership left on Vibez since"], 1);
}

#[sqlx::test]
async fn a_message_deleted_on_rocketchat_goes_and_does_not_come_back(pool: PgPool) {
    let (app, room) = imported(pool).await;
    let before = position(&app).await;
    let mut later = import(&app).await;
    later.delete(&room, "rc-m2").await.unwrap();
    later.delete(&room, "rc-m2").await.unwrap();
    later.delete(&room, "rc-never-imported").await.unwrap();
    assert_eq!(later.report.imported["messages_deleted"], 1);
    let (text, _, deleted, ..) = message(&app, "rc-m2").await;
    assert_eq!((text.as_str(), deleted), ("", true));
    assert_eq!(published(&app, before).await.len(), 1);
    let mut doc = sent("m2", "bob", 2, "hi, edited");
    doc.insert("editedAt", date(10));
    doc.insert("_updatedAt", date(10));
    later
        .batch(&room, vec![doc], &Pass::later(at(5)))
        .await
        .unwrap();
    assert!(message(&app, "rc-m2").await.2);

    let mut trace = sent("m1", "alice", 1, "");
    trace.insert("t", "rm");
    trace.insert("_updatedAt", date(12));
    later
        .batch(&room, vec![trace], &Pass::later(at(5)))
        .await
        .unwrap();
    assert!(message(&app, "rc-m1").await.2, "a kept trace deletes too");
}

#[sqlx::test]
async fn reads_move_forward_up_to_the_first_message_read_nowhere(pool: PgPool) {
    let (app, room) = imported(pool).await;
    let mut later = import(&app).await;
    let alice = later.people["alice"].id.clone();
    let bob = later.people["bob"].id.clone();
    let read = async |user: &str| -> i64 {
        sqlx::query_scalar("SELECT root_position FROM room_read_states WHERE user_id=$1")
            .bind(user)
            .fetch_one(&app.pool)
            .await
            .unwrap()
    };
    let at_of = async |id: &str| -> i64 {
        sqlx::query_scalar("SELECT position FROM messages WHERE id=$1")
            .bind(id)
            .fetch_one(&app.pool)
            .await
            .unwrap()
    };
    let pass = Pass::later(at(5));
    later
        .batch(&room, vec![sent("m3", "bob", 10, "three")], &pass)
        .await
        .unwrap();
    later.read_since(&room, &alice, at(10)).await.unwrap();
    assert_eq!(read(&alice).await, at_of("rc-m3").await);
    later.read_since(&room, &alice, at(2)).await.unwrap();
    assert_eq!(read(&alice).await, at_of("rc-m3").await, "never back");

    let native = position(&app).await + 1;
    sqlx::query("UPDATE instance SET position=$1 WHERE singleton")
        .bind(native)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO messages(id,room_id,author_id,operation_id,text,position,revision) VALUES('native',$1,$2,'native','written on Vibez',$3,$3)")
        .bind(&room)
        .bind(&bob)
        .bind(native)
        .execute(&app.pool)
        .await
        .unwrap();
    later
        .batch(&room, vec![sent("m4", "bob", 20, "four")], &pass)
        .await
        .unwrap();
    later.read_since(&room, &alice, at(20)).await.unwrap();
    assert_eq!(
        read(&alice).await,
        at_of("rc-m3").await,
        "Bob's Vibez message is still unread"
    );
}

#[sqlx::test]
async fn a_join_gives_the_history_to_the_named_account_only(pool: PgPool) {
    let app = App::from_pool(pool).await.unwrap();
    let chosen = auth::create_user(&app, "NewName", PASSWORD.into(), false)
        .await
        .unwrap();
    let mut import = import(&app).await;
    import.joins.insert("old.name".into(), "NewName".into());
    let user = |id: &str, name: &str| doc! {"_id": id, "username": name, "active": true};
    let homonym = import
        .create("rc-1", "NewName", &user("rc-1", "NewName"))
        .await
        .unwrap();
    assert_eq!(homonym.username, "NewName_rc");
    let joined = import
        .create("rc-2", "old.name", &user("rc-2", "old.name"))
        .await
        .unwrap();
    assert_eq!((joined.id, joined.username), (chosen.id, "NewName".into()));

    join_target(&app, "rc-2", "old.name", "NewName")
        .await
        .unwrap();
    for (rc, name, target) in [
        ("rc-2", "old.name", "nobody"),
        ("rc-2", "old.name", "NewName_rc"),
        ("rc-3", "someone.else", "NewName"),
    ] {
        assert!(join_target(&app, rc, name, target).await.is_err());
    }
}

async fn own_room(app: &App, id: &str) -> (String, String, Option<String>) {
    sqlx::query_as("SELECT kind,name,direct_pair FROM rooms WHERE id=$1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_direct_room_with_oneself_arrives_as_one(pool: PgPool) {
    let (app, _) = imported(pool).await;
    let mut import = import(&app).await;
    let alice = import.people["alice"].id.clone();
    let alone: Vec<Member> = members(&import, None).drain(..1).collect();
    let own = import
        .create_room("D1", &doc! {"_id": "D1", "uids": ["alice"]}, "d", &alone)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        own_room(&app, &own).await,
        (
            "direct".into(),
            "alice".into(),
            Some(format!("{alice}:{alice}"))
        )
    );
    let halved = import
        .create_room(
            "D2",
            &doc! {"_id": "D2", "uids": ["alice", "gone"]},
            "d",
            &alone,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(own_room(&app, &halved).await.0, "private");
}

#[sqlx::test]
async fn an_imported_private_room_becomes_the_direct_room_with_oneself(pool: PgPool) {
    let (app, _) = imported(pool).await;
    let mut import = import(&app).await;
    let alice = import.people["alice"].clone();
    let session = auth::login(&app, "alice".into(), PASSWORD.into())
        .await
        .unwrap();
    let account = auth::authenticate(&app, &auth::hash_token(&session.token))
        .await
        .unwrap();
    for room in ["own", "second"] {
        sqlx::query("INSERT INTO rooms(id,name,kind) VALUES($1,'alice','private')")
            .bind(room)
            .execute(&app.pool)
            .await
            .unwrap();
        let alone: Vec<Member> = members(&import, None).drain(..1).collect();
        import.join(room, &alone).await.unwrap();
    }
    let docs = vec![
        sent("n1", "alice", 1, "a note"),
        sent("n2", "alice", 2, "two"),
    ];
    import
        .batch("own", docs, &Pass::first(at(0)))
        .await
        .unwrap();
    let opened = crate::store::direct(&app, &account, &alice.id)
        .await
        .unwrap();

    import.make_own_direct("own", &alice).await.unwrap();
    assert_eq!(own_room(&app, "own").await.0, "direct");
    assert_eq!(own_room(&app, &opened.id).await.2, None);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE room_id='own'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(kept, 2);
    let again = crate::store::direct(&app, &account, &alice.id)
        .await
        .unwrap();
    assert_eq!(again.id, "own");

    let before = position(&app).await;
    import.make_own_direct("own", &alice).await.unwrap();
    import.make_own_direct("second", &alice).await.unwrap();
    assert_eq!(own_room(&app, "second").await.0, "private");
    assert_eq!(position(&app).await, before);
    assert_eq!(import.report.skipped.len(), 1);

    import.make_own_direct("room", &alice).await.unwrap();
    assert_eq!(own_room(&app, "room").await.0, "public");
}
