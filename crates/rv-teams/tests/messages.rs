use std::collections::BTreeMap;

use rv_teams::translate::{Directory, message, unknown_people};
use serde_json::{Value, json};

/// Chat service messages by what they are, each with what its row shows (null
/// for none), read by both halves of the provider.
const CORPUS: &str = include_str!("messages.json");
const CHAT: &str = "19:chat@thread.v2";

fn people() -> Directory {
    let directory = Directory::default();
    directory.remember("8:orgid:ada", "Ada");
    directory.remember("8:orgid:bob", "Bob");
    directory
}

fn sent(raw: &Value) -> Value {
    let mut sent = json!({"id": "1794045600500", "from": "https://x/v1/users/ME/contacts/8:orgid:bob",
        "originalarrivaltime": "2026-11-07T10:00:00.5000000Z"});
    for (key, value) in raw.as_object().unwrap() {
        sent[key] = value.clone();
    }
    sent
}

#[test]
fn every_kind_of_message_shows_what_the_corpus_says() {
    let corpus: BTreeMap<String, Vec<Value>> = serde_json::from_str(CORPUS).unwrap();
    assert!(!corpus.is_empty());
    let mut wrong = Vec::new();
    for (group, cases) in corpus {
        for case in cases {
            let chat = case["chat"].as_str().unwrap_or(CHAT);
            let found = message(chat, &sent(&case["raw"]), &people()).map_or(Value::Null, |m| {
                let attachments = m.attachments.as_deref().map(|a| serde_json::from_str::<Value>(a).unwrap());
                json!({"text": m.text, "event": m.system_type, "attachments": attachments, "author": m.author_id})
            });
            let mut expected = case["shows"].clone();
            if let Some(expected) = expected.as_object_mut() {
                for (key, value) in
                    [("event", Value::Null), ("attachments", Value::Null), ("author", json!("8:orgid:bob"))]
                {
                    expected.entry(key).or_insert(value);
                }
            }
            if found != expected {
                wrong.push(format!("{group}: {}\n  found    {found}\n  expected {expected}", case["raw"]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_people_a_message_quotes_or_forwards_are_looked_up() {
    let corpus: BTreeMap<String, Vec<Value>> = serde_json::from_str(CORPUS).unwrap();
    let rows: Vec<Value> =
        corpus["quoted authors"].iter().chain(&corpus["forwards"]).map(|c| sent(&c["raw"])).collect();
    assert_eq!(unknown_people(&rows, &Directory::default(), "8:orgid:bob"), ["8:orgid:unknown", "8:orgid:ada"]);
}

#[test]
fn an_id_is_never_learned_as_a_name() {
    let directory = people();
    directory.remember("8:orgid:ada", "orgid:ada");
    directory.remember("8:orgid:ada", "8:orgid:ADA");
    assert_eq!(directory.name("8:orgid:ada").as_deref(), Some("Ada"));
    directory.remember("8:orgid:ada", "Ada: on leave");
    assert_eq!(directory.name("8:orgid:ada").as_deref(), Some("Ada: on leave"));
}

fn call(id: &str, content: &str) -> Value {
    json!({"id": id, "messagetype": "Event/Call", "from": "8:orgid:ada", "originalarrivaltime": "2026-11-07T10:30:00Z",
        "content": content})
}

const START: &str = "<callEventType>callStarted</callEventType><callId>c-1</callId><partlist/>";
const END: &str = "<ended/><callId>c-1</callId><partlist><part><duration>61.4</duration></part><part><duration>12</duration></part></partlist>";

#[test]
fn a_chat_calls_end_replaces_its_running_card() {
    let directory = people();
    let started = message(CHAT, &call("1794045600000", START), &directory).unwrap();
    assert_eq!((started.system_type.as_deref(), started.call_id.is_some()), (Some("videoconf"), true));
    let ended = message(CHAT, &call("1794047400000", END), &directory).unwrap();
    assert_eq!((ended.id.as_str(), ended.ts), (started.id.as_str(), 1794045600000));
    assert_eq!((ended.system_type.as_deref(), ended.text.as_deref()), (Some("videoconf-ended"), Some("61")));
}

#[test]
fn a_page_ties_a_call_to_its_end_in_any_order() {
    let directory = people();
    let (start, end) = (call("1794045600000", START), call("1794047400000", END));
    directory.learn_calls(&[end.clone(), start.clone()]);
    let ended = message(CHAT, &end, &directory).unwrap();
    assert_eq!(ended.id, message(CHAT, &start, &directory).unwrap().id);

    let earlier = people();
    message(CHAT, &end, &earlier).unwrap();
    let start = message(CHAT, &start, &earlier).unwrap();
    assert_eq!(
        (start.system_type.as_deref(), start.text.as_deref(), start.call_id),
        (Some("videoconf-ended"), Some("61"), None)
    );
}

#[test]
fn an_end_whose_start_is_not_known_is_told_by_its_call() {
    let directory = people();
    let end = call("1794047400000", END);
    assert_eq!(directory.startless_call(&end).as_deref(), Some("c-1"));
    directory.call_started("c-1", "1794045600000");
    assert_eq!(directory.startless_call(&end), None);
    assert_eq!(message(CHAT, &end, &directory).unwrap().ts, 1794045600000);
    let mut reply = end.clone();
    reply["parentMessageId"] = json!("1794045500000");
    assert_eq!(people().startless_call(&reply), None, "a channel's end replies to its start");
}

#[test]
fn the_older_call_form_is_read_too() {
    let directory = people();
    let kind = |content: &str| message(CHAT, &call("1794045600000", content), &directory).and_then(|m| m.system_type);
    assert_eq!(kind("<partlist type=\"started\" alt=\"\"></partlist>").as_deref(), Some("videoconf"));
    assert_eq!(
        kind("<partlist type=\"ended\"><part><duration>5</duration></part></partlist>").as_deref(),
        Some("videoconf-ended")
    );
    assert_eq!(kind("<partlist type=\"missed\"></partlist>").as_deref(), Some("videoconf-ended"));
    assert_eq!(kind("<partlist></partlist>"), None);
}
