//! Trouter's socket.io 0.9 frames, `type:id:endpoint:data`, and the chat
//! events its pushed requests carry.

use serde_json::{Value, json};

#[derive(Debug, PartialEq)]
pub enum Frame {
    Connect,
    Heartbeat,
    /// A named event (`trouter.connected`, `trouter.message_loss`), with the
    /// frame id to acknowledge when it had one.
    Event {
        name: String,
        ack: Option<String>,
    },
    /// A pushed request; `ack` is the frame id to acknowledge, when it had one.
    Request {
        envelope: Value,
        ack: Option<String>,
    },
    Other,
}

pub fn parse(text: &str) -> Frame {
    let mut parts = text.splitn(4, ':');
    let kind = parts.next().unwrap_or_default();
    let id = parts.next().unwrap_or_default().trim_end_matches('+');
    let _endpoint = parts.next();
    let data = parts.next().unwrap_or_default();
    let ack = (!id.is_empty()).then(|| id.to_owned());
    match kind {
        "1" => Frame::Connect,
        "2" => Frame::Heartbeat,
        "5" => serde_json::from_str::<Value>(data)
            .ok()
            .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_owned))
            .map_or(Frame::Other, |name| Frame::Event { name, ack }),
        "3" => match serde_json::from_str::<Value>(data) {
            Ok(envelope) if envelope.is_object() => Frame::Request { envelope, ack },
            _ => Frame::Other,
        },
        _ => Frame::Other,
    }
}

pub const HEARTBEAT: &str = "2::";

/// The event that proves the socket is mine.
pub fn authenticate(skype: &str, connect_params: &Value) -> String {
    let event = json!({"name": "user.authenticate", "args": [{"headers": {"X-Skypetoken": skype}, "connectparams": connect_params}]});
    format!("5:::{event}")
}

/// The socket's activity, as Teams' web app reports it (`state` "active" or
/// "inactive"): Unified Presence counts an endpoint reporting through its
/// transport as present only while it says so.
pub fn user_activity(active: bool, cv: &str) -> String {
    let state = if active { "active" } else { "inactive" };
    let event = json!({"name": "user.activity", "args": [{"state": state, "cv": cv}]});
    format!("5:::{event}")
}

/// Trouter's acknowledgement of a `trouter.message_loss` event, carrying the
/// event's own arguments; unacknowledged, the event comes back again.
pub fn processed_message_loss(text: &str) -> Option<String> {
    let event: Value = serde_json::from_str(text.splitn(4, ':').nth(3)?).ok()?;
    let args = event.get("args")?;
    Some(format!("5:::{}", json!({"name": "trouter.processed_message_loss", "args": args})))
}

fn header<'a>(envelope: &'a Value, name: &str) -> Option<&'a str> {
    let headers = envelope.get("headers")?.as_object()?;
    headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).and_then(|(_, value)| value.as_str())
}

/// The answer a pushed request expects, or Trouter delivers it again. It
/// carries back what the request named itself with, as Teams' web app does.
pub fn reply(envelope: &Value) -> Option<String> {
    let id = envelope.get("id")?;
    let mut headers = json!({"trouter-client": "{\"cd\":0}"});
    headers["trouter-request"] = match header(envelope, "trouter-request") {
        Some(request) => json!(request),
        None => json!(json!({"id": id, "src": "rv"}).to_string()),
    };
    if let Some(cv) = header(envelope, "MS-CV") {
        headers["MS-CV"] = json!(format!("{cv}.0"));
    }
    for name in ["X-Microsoft-Skype-Chain-ID", "X-Microsoft-Skype-Message-ID", "trouter-is-broadcast"] {
        if let Some(value) = header(envelope, name) {
            headers[name] = json!(value);
        }
    }
    let body = crate::calling::acceptance_reply(envelope).unwrap_or_default();
    if !body.is_empty() {
        headers["Content-Type"] = json!("application/json");
    }
    let answer = json!({"id": id, "status": 200, "headers": headers, "body": body});
    Some(format!("3:::{answer}"))
}

/// What a pushed request carries: JSON, or JSON gzipped then base64, which the
/// request's header says or its first bytes show.
pub(crate) fn pushed(envelope: &Value) -> Option<Value> {
    let Value::String(raw) = envelope.get("body")? else { return envelope.get("body").cloned() };
    let zipped = header(envelope, "X-Microsoft-Skype-Content-Encoding").is_some_and(|v| v.eq_ignore_ascii_case("gzip"))
        || raw.starts_with("H4sI");
    if zipped && let Some(read) = unbase64(raw).and_then(|b| gunzip(&b)).and_then(|b| serde_json::from_slice(&b).ok()) {
        return Some(read);
    }
    serde_json::from_str(raw).ok()
}

pub fn ack(id: &str) -> String {
    format!("6:::{id}")
}

/// A pushed request's chat event: its resource type and resource, the
/// conversation link kept on it.
pub fn chat_event(envelope: &Value) -> Option<(String, Value)> {
    let body = pushed(envelope)?;
    let kind = body.get("resourceType").and_then(Value::as_str)?.to_owned();
    let mut resource = body.get("resource").cloned().filter(Value::is_object)?;
    if resource.get("conversationLink").is_none()
        && let Some(link) = body.get("resourceLink").and_then(Value::as_str)
    {
        resource["conversationLink"] = json!(link.split("/messages/").next().unwrap_or(link));
    }
    Some((kind, resource))
}

/// The presence changes Unified Presence pushes to the chat registration's
/// `unifiedPresenceService` path, for the people it was asked to watch:
/// `{presence: [{mri, presence: {availability, activity, ...}}]}`.
pub fn presence_push(envelope: &Value) -> Option<Value> {
    let url = envelope.get("url").and_then(Value::as_str)?;
    if !url.trim_end_matches('/').ends_with("/unifiedPresenceService") {
        return None;
    }
    let body = pushed(envelope)?;
    body.get("presence").is_some_and(Value::is_array).then_some(body)
}

/// A call pushed to the calling registration (`SkypeSpacesWeb`): `evt` 107
/// rings, the conversation events after it (115 joined elsewhere, 116 over)
/// end the ring of the same call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallPush {
    Ring(Box<Ring>),
    Moved { call_id: Option<String>, answered_elsewhere: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ring {
    pub call_id: String,
    pub caller_mri: String,
    pub caller_name: Option<String>,
    /// Declines it: a `DELETE` with a `callEnd`.
    pub reject: Option<String>,
    pub multi_party: bool,
    /// A group call's conversation, when the push names one.
    pub thread: Option<String>,
    /// What answering it here takes, when the push carries it.
    pub answer: Option<Answering>,
}

/// A ringing call's offer and the links that answer it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answering {
    /// The `attach` link: registers this endpoint's callbacks on the call.
    pub attach: String,
    /// The caller's offer, in Teams' dialect; some rings leave it to the attach's answer.
    pub offer: Option<Offer>,
    /// This account's participant in the ringing call, which answering keeps.
    pub participant: Option<String>,
    /// The conversation's controller, which the attach joins.
    pub conversation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub sdp: String,
    pub sdp_type: Option<String>,
    pub media_leg: Option<String>,
}

/// A `mediaContent`'s offer.
pub fn offered(content: &Value) -> Option<Offer> {
    let text = |key: &str| content.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    Some(Offer { sdp: text("blob")?, sdp_type: crate::calling::sdp_type(Some(content)), media_leg: text("mediaLegId") })
}

const RING: i64 = 107;
const JOINED_ELSEWHERE: i64 = 115;
const CONVERSATION_OVER: i64 = 116;

pub fn call_push(envelope: &Value) -> Option<CallPush> {
    let body = pushed(envelope)?;
    let evt = body.get("evt").and_then(Value::as_i64)?;
    let text =
        |v: &Value, path: &str| v.pointer(path).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    match evt {
        RING => {
            let gp: Value = match body.get("gp") {
                Some(gp) => serde_json::from_slice(&unbase64(gp.as_str()?)?).ok()?,
                None => pushed_cp(&body)?,
            };
            let call = gp.get("callNotification")?;
            Some(CallPush::Ring(Box::new(Ring {
                call_id: text(&gp, "/debugContent/callId")?,
                caller_mri: text(call, "/from/id")?,
                caller_name: text(call, "/from/displayName"),
                reject: text(call, "/links/reject").filter(|u| u.starts_with("https://")),
                multi_party: gp
                    .pointer("/conversationInvitation/isMultiParty")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                thread: gp.get("groupContext").and_then(thread_in),
                answer: answering(&gp),
            })))
        }
        JOINED_ELSEWHERE | CONVERSATION_OVER => {
            let call_id = pushed_cp(&body).and_then(|cp| text(&cp, "/correlationId"));
            Some(CallPush::Moved { call_id, answered_elsewhere: evt == JOINED_ELSEWHERE })
        }
        _ => None,
    }
}

fn pushed_cp(body: &Value) -> Option<Value> {
    let zipped = unbase64(body.get("cp")?.as_str()?)?;
    serde_json::from_slice(&gunzip(&zipped)?).ok()
}

/// The `conversationController` of the conversation this push says is over.
pub fn conversation_over(envelope: &Value) -> Option<String> {
    let body = pushed(envelope)?;
    if body.get("evt")?.as_i64()? != CONVERSATION_OVER {
        return None;
    }
    pushed_cp(&body)?.get("conversationController")?.as_str().map(str::to_owned)
}

/// What answering an invitation takes, a ring's or the one replacing a running call.
pub fn answering(gp: &Value) -> Option<Answering> {
    let text = |path: &str| gp.pointer(path).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    Some(Answering {
        attach: text("/callNotification/links/attach").filter(|u| u.starts_with("https://"))?,
        offer: gp.pointer("/callNotification/mediaContent").and_then(offered),
        participant: text("/callNotification/to/participantId").or_else(|| text("/debugContent/participantId")),
        conversation: text("/conversationInvitation/conversationController").filter(|u| u.starts_with("https://"))?,
    })
}

/// The `callEnd` a decline sends to the ring's `reject` link (Teams' web
/// client: `CALL_END_CODE.REJECT`, `LOCAL_USER_INITIATED`).
pub fn decline_body() -> Value {
    json!({"callEnd": {"code": 603, "subCode": 0, "phrase": "CallEndReasonLocalUserInitiated", "resultCategories": ["Success"]}})
}

fn unbase64(raw: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose};
    let lenient = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    lenient.decode(raw.trim()).ok().or_else(|| general_purpose::URL_SAFE_NO_PAD.decode(raw.trim()).ok())
}

fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes).take(1 << 20).read_to_end(&mut out).ok()?;
    Some(out)
}

/// The first `19:…@thread…` conversation id anywhere in a value.
fn thread_in(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if s.starts_with("19:") && s.contains("@thread") => Some(s.clone()),
        Value::Array(items) => items.iter().find_map(thread_in),
        Value::Object(map) => map.values().find_map(thread_in),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_loss_is_acknowledged_with_its_own_arguments() {
        let event = r#"5:2::{"name":"trouter.message_loss","args":[{"droppedIndicators":[{"tag":"messaging","etag":"2026-11-14T09:39:38Z"}]}]}"#;
        let reply = processed_message_loss(event).unwrap();
        let body: Value = serde_json::from_str(reply.strip_prefix("5:::").unwrap()).unwrap();
        assert_eq!(body["name"], "trouter.processed_message_loss");
        assert_eq!(body["args"][0]["droppedIndicators"][0]["etag"], "2026-11-14T09:39:38Z");
        assert_eq!(processed_message_loss("5:2::not json"), None);
    }

    #[test]
    fn a_presence_push_is_read_from_its_path_only() {
        let body = r#"{"presence":[{"mri":"8:orgid:a","etag":"A1","presence":{"availability":"Available","activity":"Available"}}]}"#;
        let push = json!({"id": 1, "method": "POST", "url": "/v4/f/abc/unifiedPresenceService", "body": body});
        let read = presence_push(&push).unwrap();
        assert_eq!(read["presence"][0]["presence"]["availability"], "Available");
        assert!(presence_push(&json!({"id": 1, "url": "/v4/f/abc/messaging", "body": body})).is_none());
        assert!(presence_push(&json!({"id": 1, "url": "/v4/f/abc/unifiedPresenceService", "body": "{}"})).is_none());
    }

    #[test]
    fn frames_by_type() {
        assert_eq!(parse("1::"), Frame::Connect);
        assert_eq!(parse("2::"), Frame::Heartbeat);
        assert_eq!(
            parse(r#"5:::{"name":"trouter.connected","args":[{}]}"#),
            Frame::Event { name: "trouter.connected".into(), ack: None }
        );
        assert_eq!(
            parse(r#"5:12+::{"name":"trouter.message_loss","args":[]}"#),
            Frame::Event { name: "trouter.message_loss".into(), ack: Some("12".into()) }
        );
        assert_eq!(parse("8::"), Frame::Other);
        assert_eq!(parse("3:7+::not json"), Frame::Other);
        let Frame::Request { envelope, ack } = parse(r#"3:7+::{"id":42,"method":"POST","body":"{}"}"#) else {
            panic!("a request")
        };
        assert_eq!((envelope["id"].as_i64(), ack.as_deref()), (Some(42), Some("7")));
        assert!(reply(&envelope).unwrap().starts_with(r#"3:::{"#));
        assert!(reply(&envelope).unwrap().contains(r#""status":200"#));
    }

    #[test]
    fn only_a_direct_acceptance_without_an_http_ack_is_answered_inline() {
        let mut push = json!({"id": 42, "url": "https://t/me/callAgent/e/r/call/acceptance/?v=1",
            "headers": {"x-microsoft-skype-message-id": "msg"}, "body": {"callAcceptance": {}}});
        let respond = |request: &Value| -> Value {
            serde_json::from_str(reply(request).unwrap().strip_prefix("3:::").unwrap()).unwrap()
        };
        let response = respond(&push);
        assert_eq!(response["headers"]["X-Microsoft-Skype-Message-ID"], "msg");
        assert_eq!(response["headers"]["Content-Type"], "application/json");
        let body: Value = serde_json::from_str(response["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body["callAcceptanceAcknowledgement"]["links"]["mediaRenegotiation"],
            "https://t/me/callAgent/e/r/call/mediaRenegotiation/"
        );
        for name in ["acknowledgement", "mediaAcknowledgement"] {
            push["body"]["callAcceptance"]["links"] = json!({(name): "https://cc/ack"});
            assert_eq!(respond(&push)["body"], "");
        }
        push["body"] = json!({"mediaAnswer": {}});
        assert_eq!(respond(&push)["body"], "");
        push["url"] = json!("https://t/me/callAgent/e/r/another/call/acceptance/");
        push["body"] = json!({"callAcceptance": {}});
        assert_eq!(respond(&push)["body"], "");
    }

    #[test]
    fn a_reply_carries_the_request_s_own_names_back() {
        let sent = reply(&json!({"id": 7, "headers": {
            "Trouter-Request": "{\"id\":\"abc\",\"src\":\"ic3\"}", "MS-CV": "cv1", "x-microsoft-skype-chain-id": "chain",
        }}))
        .unwrap();
        let answer: Value = serde_json::from_str(sent.strip_prefix("3:::").unwrap()).unwrap();
        assert_eq!(answer["headers"]["trouter-request"], r#"{"id":"abc","src":"ic3"}"#);
        assert_eq!(answer["headers"]["MS-CV"], "cv1.0");
        assert_eq!(answer["headers"]["X-Microsoft-Skype-Chain-ID"], "chain");
        assert!(answer["headers"].get("trouter-is-broadcast").is_none());
    }

    #[test]
    fn a_zipped_push_is_read_with_or_without_its_header() {
        use base64::Engine;
        use std::io::Write;
        let zipped = |body: Value| {
            let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            zip.write_all(body.to_string().as_bytes()).unwrap();
            base64::engine::general_purpose::STANDARD.encode(zip.finish().unwrap())
        };
        let acceptance = json!({"id": 42, "url": "https://t/me/callAgent/e/r/call/acceptance/",
            "body": zipped(json!({"callAcceptance": {"mediaContent": {"blob": "v=0"}}}))});
        assert!(matches!(crate::calling::call_event(&acceptance),
            crate::calling::CallEvent::Accepted { sdp: Some(sdp), .. } if sdp == "v=0"));
        assert!(reply(&acceptance).unwrap().contains("callAcceptanceAcknowledgement"));
        let message = json!({"resourceType": "NewMessage", "resource": {"id": "5"}});
        assert_eq!(chat_event(&json!({"id": 1, "body": zipped(message.clone())})).unwrap().0, "NewMessage");
        let headers = json!({"X-Microsoft-Skype-Content-Encoding": "gzip"});
        assert!(chat_event(&json!({"id": 1, "headers": headers, "body": zipped(message.clone())})).is_some());
        assert!(chat_event(&json!({"id": 1, "headers": headers, "body": message.to_string()})).is_some());
        let presence = zipped(json!({"presence": []}));
        assert!(presence_push(&json!({"id": 1, "url": "/x/unifiedPresenceService", "body": presence})).is_some());
        assert_eq!(
            call_push(&json!({"id": 1, "body": zipped(json!({"evt": 116}))})),
            Some(CallPush::Moved { call_id: None, answered_elsewhere: false })
        );
    }

    #[test]
    fn activity_is_reported_as_the_web_app_does() {
        assert_eq!(
            user_activity(true, "cv1"),
            r#"5:::{"args":[{"cv":"cv1","state":"active"}],"name":"user.activity"}"#
        );
        assert!(user_activity(false, "cv1").contains(r#""state":"inactive""#));
    }

    #[test]
    fn a_push_names_its_resource_and_conversation() {
        let body = json!({
            "resourceType": "NewMessage",
            "resourceLink": "https://x/v1/users/ME/conversations/19:c@thread.v2/messages/5",
            "resource": {"id": "5", "content": "<p>hi</p>"},
        });
        let (kind, resource) = chat_event(&json!({"id": 1, "body": body.to_string()})).unwrap();
        assert_eq!(kind, "NewMessage");
        assert_eq!(resource["conversationLink"], "https://x/v1/users/ME/conversations/19:c@thread.v2");
        assert_eq!(super::super::translate::conversation_of(&resource).as_deref(), Some("19:c@thread.v2"));
        assert!(chat_event(&json!({"id": 1, "body": "{\"resourceType\":\"X\"}"})).is_none());
    }

    fn push(body: Value) -> Value {
        json!({"id": 1, "method": "POST", "url": "/v4/f/abc/", "body": body.to_string()})
    }

    #[test]
    fn a_ring_names_its_caller_and_decline_link() {
        use base64::Engine;
        let gp = json!({
            "callNotification": {
                "from": {"id": "8:orgid:caller", "displayName": "Ada Lovelace"},
                "to": {"id": "8:orgid:me", "participantId": "rung"},
                "links": {"reject": "https://api.flightproxy.teams.microsoft.com/api/v2/ep/cc/forked/x/reject?i=1", "attach": "https://x/attach"},
            },
            "conversationInvitation": {"conversationController": "https://x/conv/1", "isMultiParty": false, "isBroadcast": false},
            "debugContent": {"callId": "589ac9cc-0000-4000-8000-000000000000"},
            "groupContext": null,
        });
        let encoded = base64::engine::general_purpose::STANDARD_NO_PAD.encode(gp.to_string());
        let Some(CallPush::Ring(ring)) = call_push(&push(json!({"evt": 107, "gp": encoded}))) else { panic!("a ring") };
        assert_eq!(ring.call_id, "589ac9cc-0000-4000-8000-000000000000");
        assert_eq!((ring.caller_mri.as_str(), ring.caller_name.as_deref()), ("8:orgid:caller", Some("Ada Lovelace")));
        assert!(ring.reject.unwrap().ends_with("/reject?i=1"));
        assert!(!ring.multi_party);
        assert_eq!(ring.thread, None);
        let answer = ring.answer.expect("answerable without the offer");
        assert_eq!((answer.offer, answer.participant.as_deref()), (None, Some("rung")));
        let mut offered = gp.clone();
        offered["callNotification"]["mediaContent"] =
            json!({"blob": "v=0", "mediaLegId": "LEG", "contentType": "application/sdp-ngc-0.5"});
        let encoded = base64::engine::general_purpose::STANDARD_NO_PAD.encode(offered.to_string());
        let Some(CallPush::Ring(ring)) = call_push(&push(json!({"evt": 107, "gp": encoded}))) else { panic!("a ring") };
        let answer = ring.answer.expect("answerable");
        assert_eq!((answer.attach.as_str(), answer.conversation.as_str()), ("https://x/attach", "https://x/conv/1"));
        assert_eq!(
            answer.offer,
            Some(Offer {
                sdp: "v=0".into(),
                sdp_type: Some("application/sdp-ngc-0.5".into()),
                media_leg: Some("LEG".into())
            })
        );
    }

    #[test]
    fn a_group_ring_keeps_its_conversation() {
        use base64::Engine;
        let gp = json!({
            "callNotification": {"from": {"id": "8:orgid:caller"}, "links": {}},
            "conversationInvitation": {"isMultiParty": true},
            "debugContent": {"callId": "c"},
            "groupContext": {"threadId": "19:abc@thread.v2", "messageId": "0"},
        });
        let encoded = base64::engine::general_purpose::STANDARD.encode(gp.to_string());
        let Some(CallPush::Ring(ring)) = call_push(&push(json!({"evt": 107, "gp": encoded}))) else { panic!("a ring") };
        assert!(ring.multi_party);
        assert_eq!(ring.thread.as_deref(), Some("19:abc@thread.v2"));
        assert_eq!(ring.reject, None);
    }

    #[test]
    fn the_call_answered_elsewhere_or_over_ends_its_ring() {
        use base64::Engine;
        use std::io::Write;
        let cp = json!({"correlationId": "589ac9cc", "conversationController": "https://x/conv/1", "participants": ["8:orgid:a", "8:orgid:b"]});
        let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        zip.write_all(cp.to_string().as_bytes()).unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(zip.finish().unwrap());
        for evt in [115, 116] {
            assert_eq!(
                call_push(&push(json!({"evt": evt, "cp": encoded}))),
                Some(CallPush::Moved { call_id: Some("589ac9cc".into()), answered_elsewhere: evt == 115 })
            );
        }
        assert_eq!(
            call_push(&push(json!({"evt": 116, "cp": "not gzip"}))),
            Some(CallPush::Moved { call_id: None, answered_elsewhere: false })
        );
        assert_eq!(conversation_over(&push(json!({"evt": 116, "cp": encoded}))).as_deref(), Some("https://x/conv/1"));
        assert_eq!(conversation_over(&push(json!({"evt": 115, "cp": encoded}))), None);
        assert_eq!(call_push(&push(json!({"evt": 1}))), None);
        assert_eq!(call_push(&push(json!({"resourceType": "NewMessage"}))), None);
        assert_eq!(decline_body()["callEnd"]["code"], 603);
    }
}
