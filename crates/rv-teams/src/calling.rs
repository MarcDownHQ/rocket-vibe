//! Teams' calling stack (brain/architecture/native-calls.md), the parts with no
//! network: what its pushes carry and what its requests take; its SDP dialect is
//! in [`crate::sdp`].

use std::collections::HashSet;
use std::io::Read;

use base64::Engine;
use serde_json::{Value, json};

pub use crate::datachannel::Source;

/// Microsoft's Test Call bot: it plays back what it hears, and rings no one.
pub const ECHO_BOT: &str = "cf28171e-fcfd-47e4-a1d6-79460b0b3ca0";

/// Where a call is placed.
pub const EPCONV: &str = "https://api.flightproxy.teams.microsoft.com/api/v2/epconv";

/// How this client presents itself to the calling stack.
pub const CLIENT: &str = "SkypeSpaces/1415/26100212018/os=linux; osVer=undefined; deviceType=computer; browser=chrome";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Renewal {
    #[default]
    Change,
    Restart,
    Fresh,
}

pub fn answer_negotiation(
    answer: &str,
    media_leg: Option<&str>,
    modalities: &[&str],
    fresh: bool,
    escalation: bool,
) -> Value {
    json!({"mediaAnswer": {
        "callModalities": modalities,
        "mediaContent": {
            "blob": answer,
            "contentType": "application/sdp-ngc-1.0",
            "mediaLegId": media_leg,
            "escalationOccurring": escalation,
            "newOffer": fresh,
        },
    }})
}

/// Where this side's own new offers go: the link a pushed acceptance names, or
/// the one the acceptance of a call answered here comes back with.
pub fn renegotiation_link(answer: &Value) -> Option<String> {
    ["/links/mediaRenegotiation", "/callAcceptanceAcknowledgement/links/mediaRenegotiation"]
        .iter()
        .find_map(|path| answer.pointer(path).and_then(Value::as_str))
        .filter(|u| u.starts_with("https://"))
        .map(str::to_owned)
}

/// `renegotiate`'s body: this side's new offer, as Teams' web client sends one
/// when its camera or its shared screen starts or stops (`screen`), or to
/// restart the connection (`renewal`). Teams' answer comes to the `mediaAnswer`
/// callback.
pub fn renegotiate(
    caller: &Caller,
    offer: &str,
    media_leg: Option<&str>,
    modalities: &[&str],
    screen: bool,
    renewal: Renewal,
) -> Value {
    let cb = |path: &str| caller.callback(path);
    let mut body = json!({"mediaNegotiation": {
        "callModalities": modalities,
        "sender": caller.from(),
        "links": {"mediaAnswer": cb("call/mediaAnswer/"), "rejection": cb("call/rejection/")},
        "mediaContent": {
            "blob": offer,
            "contentType": "application/sdp-ngc-1.0",
            "requiredFeatures": "nonByPass",
            "negotiationTag": format!("{};{}_1", caller.participant, if screen { "ss" } else { "v" }),
            "mediaLegId": media_leg,
        },
    }});
    if renewal != Renewal::Change {
        body["mediaNegotiation"]["mediaContent"]["newOffer"] = json!(renewal == Renewal::Fresh);
    }
    body
}

pub fn describe_media(body: &mut Value, descriptions: Value) {
    let content = ["/callInvitation/mediaContent", "/mediaNegotiation/mediaContent"]
        .into_iter()
        .find(|path| body.pointer(path).is_some_and(Value::is_object));
    if let Some(content) = content.and_then(|path| body.pointer_mut(path)).and_then(Value::as_object_mut) {
        content.insert("mediaDescriptions".into(), json!({"descriptions": descriptions, "requestId": 1}));
    }
}

/// `updateMediaDescriptions`' body: what each section of a group call does now,
/// once this side's camera or its screen (`screen`) started or stopped. Teams
/// answers `Success.` and the roster then shows this side's stream so.
pub fn update_media_descriptions(caller: &Caller, descriptions: Value, screen: bool, request: u32) -> Value {
    json!({"UpdateMediaDescriptions": {"mediaDescriptions": {
        "descriptions": descriptions,
        "negotiationTag": format!("{};{}_1", caller.participant, if screen { "ss" } else { "v" }),
        "requestId": request,
    }}})
}

/// `applyChannelParameters`' body, as Teams' web client posts it before its
/// camera first goes out: what the camera's section (`mid`) can send.
pub fn camera_capabilities(mid: &str, sequence: u32) -> Value {
    let caps = json!({"maxVideoSendCapabilities": {"caps": {"max-width": 1280, "max-height": 1280, "max-fps": 30,
        "max-streams": 1, "max-layers": 1, "sequence-number": sequence}}});
    json!({"applyChannelParameters": {"multiChannelParameter": {"mids": [mid], "mediaParameter": caps.to_string()}}})
}

/// A video source request ([`crate::datachannel::Channel::request`]) as the call
/// leg's `controlVideoStreaming` link takes it, for a media server that does not
/// read the data channel.
pub fn control_video(request: Value) -> Value {
    json!({"controlVideoStreaming": request})
}

pub fn request_video(mid: &str, request: Value) -> Value {
    let parameter = json!({"controlVideoStreaming": request}).to_string();
    json!({"applyChannelParameters": {"multiChannelParameter": {"mids": [mid], "mediaParameter": parameter}}})
}

/// How often a call leg is told this side is still in the call: 0.9 of Teams'
/// `callKeepAliveInterval`, and at least once a minute. Without it a call ends
/// at the interval (45 minutes).
pub fn keep_alive_every(interval_seconds: Option<u64>) -> std::time::Duration {
    let minute = std::time::Duration::from_secs(60);
    interval_seconds
        .map_or(minute, |s| std::time::Duration::from_secs(s * 9 / 10).clamp(std::time::Duration::from_secs(5), minute))
}

pub fn keep_alive_retry(failures: u32) -> Option<std::time::Duration> {
    let seconds = [2, 5, 15, 30];
    let at = usize::try_from(failures.checked_sub(1)?).ok()?;
    seconds.get(at).map(|s| std::time::Duration::from_secs(*s))
}

pub fn keep_alive() -> Value {
    json!({"callParticipantUpdate": {}})
}

pub fn notification_links(caller: &Caller) -> Value {
    json!({
        "participants": {"from": caller.from()},
        "roster": {"type": "Delta", "rosterUpdate": caller.callback("conversation/rosterUpdate/")},
        "links": caller.conversation_request(None, false)["links"].clone(),
    })
}

/// `updateParticipantProperties`' body, as Teams' web client posts it when
/// its screen share starts: this side's account named the sharer.
pub fn screen_sharer(caller: &Caller, sequence: u32) -> Value {
    json!({
        "from": {"id": caller.mri, "endpointId": caller.endpoint, "participantId": caller.participant},
        "to": [{"id": caller.mri, "propertyBag": {"screenSharerAttributes": {"sequenceNumber": sequence, "value": {"source": 1}}}}],
        "links": {"updateParticipantPropertiesStatus": caller.callback("conversation/updateParticipantPropertiesStatus/")},
        "operationId": random_id(),
    })
}

/// What a push to a call's callback means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallEvent {
    /// The other side took the call: its SDP, and the link acknowledging it.
    Accepted {
        sdp: String,
        acknowledge: Option<String>,
        call_leg: Option<String>,
        /// Where this side's own new offers go (`renegotiate`).
        renegotiation: Option<String>,
        /// Where a group call tells what this side sends ([`update_media_descriptions`]).
        media_descriptions: Option<String>,
        /// Where a group call tells what its camera can send ([`camera_capabilities`]).
        channel_parameters: Option<String>,
        /// Where a group call asks for a video source ([`control_video`]), besides the data channel.
        video_control: Option<String>,
        keep_alive_seconds: Option<u64>,
        lobby: bool,
    },
    /// The call is over, with Teams' own wording when it gives one.
    Ended {
        phrase: Option<String>,
    },
    /// Teams offers anew on the running call (the other side held or resumed it, or
    /// it moved): answer on `answer_link`, or the media stops. A `fresh` offer
    /// (`newOffer`) is answered on a new peer connection, the running one kept
    /// until the new one carries the call; `escalation` when a 1:1 call moves to
    /// the media server (`escalationOccurring`).
    Negotiation {
        sdp: String,
        answer_link: String,
        media_leg: Option<String>,
        fresh: bool,
        escalation: bool,
    },
    Roster(RosterUpdate),
    /// Teams refused this side's last offer (`call/rejection`,
    /// `mediaNegotiationFailure`): the call goes on as negotiated before. `reason`
    /// is what Teams said, for the log.
    Rejected {
        reason: String,
    },
    Relinked(LegLinks),
    Retargeted {
        ok: bool,
    },
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LegLinks {
    pub call_leg: Option<String>,
    pub renegotiation: Option<String>,
    pub media_descriptions: Option<String>,
    pub channel_parameters: Option<String>,
    pub video_control: Option<String>,
}

impl LegLinks {
    fn of(doc: &Value) -> Self {
        LegLinks {
            call_leg: https_link(doc, "/links/callLeg"),
            renegotiation: renegotiation_link(doc),
            media_descriptions: https_link(doc, "/links/updateMediaDescriptions"),
            channel_parameters: https_link(doc, "/links/applyChannelParameters"),
            video_control: https_link(doc, "/links/controlVideoStreaming"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RosterUpdate {
    pub changes: Vec<RosterChange>,
    pub sequence: Option<u64>,
    pub full: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterChange {
    pub mri: String,
    pub name: String,
    pub present: bool,
    /// The cameras and screens its endpoints have, sending or not (a group call's).
    pub sources: Vec<Source>,
    pub version: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Roster {
    sequence: Option<u64>,
    versions: std::collections::HashMap<String, u64>,
}

impl Roster {
    pub fn take(&mut self, update: RosterUpdate) -> Option<(Vec<RosterChange>, Option<HashSet<String>>)> {
        if let Some(sequence) = update.sequence {
            if self.sequence.is_some_and(|last| sequence <= last) {
                return None;
            }
            self.sequence = Some(sequence);
        }
        let members = update.full.then(|| update.changes.iter().map(|c| c.mri.to_ascii_lowercase()).collect());
        let changes = update
            .changes
            .into_iter()
            .filter(|change| {
                let Some(version) = change.version else { return true };
                let last = self.versions.entry(change.mri.to_ascii_lowercase()).or_default();
                let fresh = version >= *last;
                *last = (*last).max(version);
                fresh
            })
            .collect();
        Some((changes, members))
    }
}

/// An endpoint's videos, from its `call.mediaStreams`.
fn sources(endpoint: &Value) -> Vec<Source> {
    let streams = endpoint.pointer("/call/mediaStreams").and_then(Value::as_array);
    streams
        .into_iter()
        .flatten()
        .filter_map(|stream| {
            let screen = match stream.get("label").and_then(Value::as_str)? {
                "main-video" => false,
                "applicationsharing-video" => true,
                _ => return None,
            };
            let live = matches!(stream.get("direction").and_then(Value::as_str), Some("sendrecv" | "sendonly"));
            Some(Source { id: stream.get("sourceId")?.as_i64()?, screen, live })
        })
        .collect()
}

fn in_call(endpoint: &Value) -> bool {
    endpoint.get("call").is_some() || endpoint.get("lobby").is_none()
}

fn number(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn roster_update(body: &Value) -> Option<RosterUpdate> {
    let participants = body.get("participants")?.as_object()?;
    let changes = participants
        .iter()
        .map(|(mri, entry)| {
            let endpoints = entry.get("endpoints").and_then(Value::as_object);
            let gone = entry.get("state").is_some_and(|s| s.is_null() || s.as_str() == Some("inactive"));
            RosterChange {
                mri: mri.clone(),
                name: entry.pointer("/details/displayName").and_then(Value::as_str).unwrap_or_default().to_owned(),
                present: !gone && endpoints.is_some_and(|e| e.values().any(in_call)),
                sources: endpoints
                    .into_iter()
                    .flat_map(|e| e.values())
                    .filter(|e| in_call(e))
                    .flat_map(sources)
                    .collect(),
                version: number(entry.get("version")),
            }
        })
        .collect();
    Some(RosterUpdate {
        changes,
        sequence: number(body.get("sequenceNumber")),
        full: body.get("type").and_then(Value::as_str) == Some("MultiPartyEndpoint"),
    })
}

/// A pushed request's JSON body, unwrapped from its gzip when it has one.
pub fn pushed_body(envelope: &Value) -> Value {
    let raw = envelope.get("body").cloned().unwrap_or(Value::Null);
    let Value::String(text) = raw else { return raw };
    let gzip = envelope
        .get("headers")
        .and_then(Value::as_object)
        .and_then(|h| h.iter().find(|(k, _)| k.eq_ignore_ascii_case("X-Microsoft-Skype-Content-Encoding")))
        .and_then(|(_, v)| v.as_str())
        == Some("gzip");
    let text = if gzip { gunzip(&text).unwrap_or(text) } else { text };
    serde_json::from_str(&text).unwrap_or(Value::String(text))
}

/// A ring's `gp` (base64 JSON) or `cp` (base64 gzip JSON).
pub fn decode_push_part(encoded: &str) -> Option<Value> {
    if let Some(text) = gunzip(encoded) {
        return serde_json::from_str(&text).ok();
    }
    let engine = base64::engine::general_purpose::STANDARD;
    let plain =
        engine.decode(encoded).or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(encoded)).ok()?;
    serde_json::from_slice(&plain).ok()
}

fn gunzip(encoded: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    let mut out = String::new();
    flate2::read::GzDecoder::new(bytes.as_slice()).read_to_string(&mut out).ok()?;
    Some(out)
}

/// Whether a pushed request is for a call this endpoint placed.
pub fn is_call_callback(envelope: &Value, endpoint: &str) -> bool {
    envelope.get("url").and_then(Value::as_str).is_some_and(|u| u.contains(&format!("callAgent/{endpoint}/")))
}

pub fn call_event(envelope: &Value) -> CallEvent {
    let body = pushed_body(envelope);
    if let Some(accepted) = body.get("callAcceptance").or_else(|| body.get("mediaAnswer"))
        && let Some(sdp) = accepted.pointer("/mediaContent/blob").and_then(Value::as_str)
    {
        return CallEvent::Accepted {
            sdp: sdp.to_owned(),
            acknowledge: ["/links/acknowledgement", "/links/mediaAcknowledgement"]
                .iter()
                .find_map(|path| accepted.pointer(path).and_then(Value::as_str))
                .map(str::to_owned),
            call_leg: accepted.pointer("/links/callLeg").and_then(Value::as_str).map(str::to_owned),
            renegotiation: renegotiation_link(accepted),
            media_descriptions: https_link(accepted, "/links/updateMediaDescriptions"),
            channel_parameters: https_link(accepted, "/links/applyChannelParameters"),
            video_control: https_link(accepted, "/links/controlVideoStreaming"),
            keep_alive_seconds: accepted.get("callKeepAliveInterval").and_then(Value::as_u64),
            lobby: [accepted, &body]
                .iter()
                .any(|doc| doc.get("controllerName").and_then(Value::as_str) == Some("lobby")),
        };
    }
    if let Some(negotiation) = body.get("mediaNegotiation")
        && let (Some(sdp), Some(link)) = (
            negotiation.pointer("/mediaContent/blob").and_then(Value::as_str),
            negotiation.pointer("/links/mediaAnswer").and_then(Value::as_str),
        )
    {
        let flag = |key: &str| {
            [format!("/mediaContent/{key}"), format!("/{key}")]
                .iter()
                .any(|path| negotiation.pointer(path).and_then(Value::as_bool) == Some(true))
        };
        return CallEvent::Negotiation {
            sdp: sdp.to_owned(),
            answer_link: link.to_owned(),
            media_leg: negotiation.pointer("/mediaContent/mediaLegId").and_then(Value::as_str).map(str::to_owned),
            fresh: flag("newOffer"),
            escalation: flag("escalationOccurring"),
        };
    }
    if envelope.get("url").and_then(Value::as_str).is_some_and(|u| u.contains("/rosterUpdate"))
        && let Some(update) = roster_update(&body)
    {
        return CallEvent::Roster(update);
    }
    if let Some(acknowledged) = body.get("mediaAcknowledgement") {
        return CallEvent::Relinked(LegLinks::of(acknowledged));
    }
    let url = envelope.get("url").and_then(Value::as_str).unwrap_or("");
    if let Some(done) = body
        .get("retargetCompletion")
        .or_else(|| body.get("retargetCompleted"))
        .or_else(|| url.contains("/retargetCompletion").then_some(&body))
    {
        let code = ["/retargetCompleted/code", "/code"].iter().find_map(|p| done.pointer(p)).and_then(Value::as_i64);
        return CallEvent::Retargeted { ok: code.is_none_or(|c| c == 0) };
    }
    for key in ["callEnd", "conversationEnd", "sessionRejection"] {
        if let Some(end) = body.get(key) {
            return CallEvent::Ended { phrase: end.get("phrase").and_then(Value::as_str).map(str::to_owned) };
        }
    }
    if let Some(failure) = body.get("mediaNegotiationFailure") {
        let debug = body.get("debugContent").map(Value::to_string).unwrap_or_default();
        return CallEvent::Rejected { reason: format!("{} {}", clipped(&failure.to_string()), clipped(&debug)) };
    }
    // `conversation/conversationEnd/` carries the end itself, not under its name.
    if envelope.get("url").and_then(Value::as_str).is_some_and(|u| u.contains("/conversationEnd")) {
        return CallEvent::Ended { phrase: body.get("phrase").and_then(Value::as_str).map(str::to_owned) };
    }
    CallEvent::Other
}

fn clipped(text: &str) -> &str {
    text.char_indices().nth(600).map_or(text, |(at, _)| &text[..at])
}

/// Where the relays' credentials come from (`relayConfig.Service.tokenUrl` of
/// Teams' web client config), on the calling bearer.
pub const RELAY_TOKENS: &str = "https://teams.microsoft.com/trap/tokens";
/// The relays Teams' web client uses (`relayConfig.Relay.Turn.fqdns`).
const RELAY: &str = "default.relay.teams.microsoft.com";

/// A TURN relay the media can go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayServer {
    pub urls: Vec<String>,
    pub username: String,
    pub credential: String,
}

/// The relays of a `trap/tokens` answer (`{tokens: [{username, password}]}`), as
/// Teams' web client gives them to its peer connection: UDP 3478, TCP 443 and TLS
/// 443, so a network that lets no UDP out still carries the call.
pub fn relay_servers(tokens: &Value) -> Vec<RelayServer> {
    let urls = vec![
        format!("turn:{RELAY}:3478?transport=udp"),
        format!("turn:{RELAY}:443?transport=tcp"),
        format!("turns:{RELAY}:443"),
    ];
    tokens
        .get("tokens")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|token| {
            Some(RelayServer {
                urls: urls.clone(),
                username: token.get("username")?.as_str()?.to_owned(),
                credential: token.get("password")?.as_str()?.to_owned(),
            })
        })
        .collect()
}

/// A link of Teams' own calling stack, not one of this client's callbacks.
fn https_link(doc: &Value, path: &str) -> Option<String> {
    doc.pointer(path).and_then(Value::as_str).filter(|u| u.starts_with("https://")).map(str::to_owned)
}

/// Whether two links name the same conversation (`.../conv/<id>/...`), whichever
/// proxy or query they went through.
pub fn same_conversation(a: &str, b: &str) -> bool {
    let id = |url: &str| url.split("/conv/").nth(1).and_then(|t| t.split(['/', '?']).next().map(str::to_owned));
    id(a).is_some() && id(a) == id(b)
}

/// A version 4 UUID, as the calling stack's ids are.
pub fn random_id() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Who places a call and from where.
#[derive(Debug, Clone)]
pub struct Caller<'a> {
    pub mri: &'a str,
    pub name: &'a str,
    pub endpoint: &'a str,
    pub participant: &'a str,
    pub surl: &'a str,
    pub random: &'a str,
    pub client: &'a str,
}

impl Caller<'_> {
    fn callback(&self, path: &str) -> String {
        format!("{}callAgent/{}/{}/{path}", self.surl, self.endpoint, self.random)
    }

    fn from(&self) -> Value {
        json!({"id": self.mri, "displayName": self.name, "endpointId": self.endpoint,
            "participantId": self.participant, "languageId": "en-us"})
    }
}

impl Caller<'_> {
    /// The conversation's own callbacks, as a call's request names them.
    fn conversation_request(&self, conversation_type: Option<&str>, suppress_dialout: bool) -> Value {
        let cb = |path: &str| self.callback(path);
        json!({
            "conversationType": conversation_type, "subject": null, "suppressDialout": suppress_dialout,
            "roster": {"type": "Delta", "rosterUpdate": cb("conversation/rosterUpdate/")},
            "properties": {"allowConversationWithoutHost": true, "enableGroupCallEventMessages": true,
                "enableGroupCallUpgradeMessage": false, "enableGroupCallMeetupGeneration": false},
            "links": {
                "conversationEnd": cb("conversation/conversationEnd/"),
                "conversationUpdate": cb("conversation/conversationUpdate/"),
                "localParticipantUpdate": cb("conversation/localParticipantUpdate/"),
                "addParticipantSuccess": cb("conversation/addParticipantSuccess/"),
                "addParticipantFailure": cb("conversation/addParticipantFailure/"),
                "addModalitySuccess": cb("conversation/addModalitySuccess/"),
                "addModalityFailure": cb("conversation/addModalityFailure/"),
                "confirmUnmute": cb("conversation/confirmUnmute/"),
                "receiveMessage": cb("conversation/receiveMessage/"),
            },
        })
    }

    /// The audio call this offer invites, with this client's callbacks for it.
    fn call_invitation(&self, offer: &str) -> Value {
        let cb = |path: &str| self.callback(path);
        json!({
            "callModalities": ["Audio"], "replaces": null, "transferor": null,
            "links": {"progress": cb("call/progress/"), "mediaAnswer": cb("call/mediaAnswer/"),
                "acceptance": cb("call/acceptance/"), "redirection": cb("call/redirection/"), "end": cb("call/end/")},
            "clientContentForMediaController": {"controlVideoStreaming": cb("call/controlVideoStreaming/"),
                "csrcInfo": cb("call/csrcInfo/")},
            "pstnContent": {"emergencyCallCountry": "", "platformName": self.client, "publicApiCall": false},
            "mediaContent": {"blob": offer, "contentType": "application/sdp-ngc-1.0", "requiredFeatures": "nonByPass"},
        })
    }
}

fn endpoint_state(sequence: u32) -> Value {
    json!({"endpointStateSequenceNumber": sequence, "endpointProperties":
        {"additionalEndpointProperties": {"infoShownInReportMode": "FullInformation"}}})
}

/// `epconv`'s body placing a call with this offer: to `to`'s accounts, or, with
/// none, Microsoft's Test Call.
pub fn place_call(caller: &Caller, to: &[String], thread: Option<&str>, offer: &str, modality_id: &str) -> Value {
    let test = to.is_empty();
    let oid = caller.mri.strip_prefix("8:orgid:").unwrap_or(caller.mri);
    let group_chat = match thread {
        _ if test => json!({"threadId": format!("19:{oid}_{ECHO_BOT}@unq.gbl.spaces"), "messageId": null}),
        Some(thread) => json!({"threadId": thread, "messageId": null}),
        None => Value::Null,
    };
    let targets: Vec<Value> = to.iter().map(|mri| json!({"id": mri, "participantId": modality_id})).collect();
    let mut body = json!({
        "conversationRequest": caller.conversation_request(None, test),
        "groupContext": null,
        "groupChat": group_chat,
        "participants": {"from": caller.from(), "to": targets},
        "capabilities": null,
        "endpointCapabilities": 73463,
        "clientEndpointCapabilities": 114259690,
        "endpointMetadata": {"holographicCapabilities": 3},
        "meetingInfo": null,
        "endpointState": endpoint_state(1),
        "callInvitation": caller.call_invitation(offer),
    });
    if test {
        body["scenario"] = json!("UserInitiatedTestCall");
    }
    body
}

/// `epconv`'s body starting a channel's call, as Teams' Meet in a channel does:
/// a call of the channel's thread that rings no one, its people joining from
/// the channel.
pub fn start_channel_call(caller: &Caller, thread: &str, offer: &str) -> Value {
    json!({
        "conversationRequest": caller.conversation_request(Some("huddleGroupCall"), true),
        "groupContext": null,
        "groupChat": {"threadId": thread, "messageId": null},
        "participants": {"from": caller.from(), "to": []},
        "capabilities": null,
        "endpointCapabilities": 73463,
        "clientEndpointCapabilities": 114259690,
        "endpointMetadata": {"holographicCapabilities": 3},
        "meetingInfo": null,
        "endpointState": endpoint_state(1),
        "callInvitation": caller.call_invitation(offer),
    })
}

/// A meeting's call, or a channel's, as the conversation service finds it: the
/// thread, the message it hangs off (`0` for the thread's own) and its organizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingJoin {
    pub thread: String,
    pub message: String,
    pub organizer: String,
    pub tenant: String,
}

pub fn invitation(link: &str) -> Option<MeetingJoin> {
    let thread = crate::translate::meeting_thread(link)?;
    let url = url::Url::parse(link.trim()).ok()?;
    let (_, context) = url.query_pairs().find(|(key, _)| key == "context")?;
    let context: Value = serde_json::from_str(&context).ok()?;
    let id = |key: &str| context[key].as_str().filter(|value| crate::auth::guid(value)).map(str::to_owned);
    Some(MeetingJoin { thread, message: join_message(link.trim())?, organizer: id("Oid")?, tenant: id("Tid")? })
}

/// The call to join in a thread, from its threads document (`threadProperties=1`):
/// the one running (`awareness_conversationLiveState:*`, `Active`), else the
/// thread's meeting (`meeting`); `None` when it has neither.
pub fn meeting_join(doc: &Value, thread: &str, tenant: &str) -> Option<MeetingJoin> {
    let properties = thread_properties(doc)?;
    if live_state(properties).is_some() {
        return running_call(doc, thread, tenant);
    }
    let meeting = properties.get("meeting").and_then(parsed)?;
    Some(MeetingJoin {
        thread: thread.to_owned(),
        message: meeting
            .get("meetingJoinUrl")
            .and_then(Value::as_str)
            .and_then(join_message)
            .unwrap_or_else(|| "0".to_owned()),
        organizer: text(&meeting, "organizerId")?,
        tenant: text(&meeting, "tenantId").unwrap_or_else(|| tenant.to_owned()),
    })
}

/// The call running in a thread (`awareness_conversationLiveState:*`, `Active`),
/// from its threads document; `None` when none runs. A group chat's call names
/// no meeting: its initiator stands as organizer.
pub fn running_call(doc: &Value, thread: &str, tenant: &str) -> Option<MeetingJoin> {
    let (suffix, live) = live_state(thread_properties(doc)?)?;
    let info = live.get("meetingInfo").unwrap_or(&Value::Null);
    let initiator = || {
        live.get("groupCallInitiator")
            .and_then(Value::as_str)
            .and_then(|m| m.strip_prefix("8:orgid:"))
            .map(str::to_owned)
    };
    Some(MeetingJoin {
        thread: thread.to_owned(),
        message: text(&live, "messageId").or(suffix).unwrap_or_else(|| "0".to_owned()),
        organizer: text(info, "organizerId").or_else(initiator)?,
        tenant: text(info, "tenantId").unwrap_or_else(|| tenant.to_owned()),
    })
}

fn thread_properties(doc: &Value) -> Option<&serde_json::Map<String, Value>> {
    doc.get("properties").or_else(|| doc.get("threadProperties"))?.as_object()
}

fn live_state(properties: &serde_json::Map<String, Value>) -> Option<(Option<String>, Value)> {
    let now = chrono::Utc::now().timestamp_millis();
    properties
        .iter()
        .filter_map(|(key, v)| {
            let suffix = key.strip_prefix("awareness_conversationLiveState")?;
            let message = suffix.strip_prefix(':').filter(|m| !m.is_empty()).map(str::to_owned);
            Some((message, parsed(v)?))
        })
        .find(|(_, state)| {
            state.get("status").and_then(Value::as_str) == Some("Active")
                && state.get("expiration").and_then(epoch_ms).is_none_or(|at| at > now)
        })
}

fn epoch_ms(v: &Value) -> Option<i64> {
    let scaled = |n: i64| if n < 100_000_000_000 { n * 1000 } else { n };
    match v {
        Value::Number(n) => n.as_i64().map(scaled),
        Value::String(s) => s
            .parse::<i64>()
            .ok()
            .map(scaled)
            .or_else(|| chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp_millis())),
        _ => None,
    }
}

fn parsed(v: &Value) -> Option<Value> {
    match v {
        Value::String(s) => serde_json::from_str::<Value>(s).ok(),
        Value::Object(_) => Some(v.clone()),
        _ => None,
    }
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// The message a meeting link joins (`/l/meetup-join/<thread>/<message>`).
fn join_message(link: &str) -> Option<String> {
    let url = url::Url::parse(link).ok()?;
    let mut segments = url.path_segments()?;
    (segments.next()? == "l" && segments.next()? == "meetup-join").then_some(())?;
    segments.nth(1).filter(|m| !m.is_empty()).map(str::to_owned)
}

/// `epconv`'s body resolving a meeting's conversation, before its call is joined.
pub fn join_meeting(caller: &Caller, join: &MeetingJoin) -> Value {
    let mut request = caller.conversation_request(None, false);
    if let Some(request) = request.as_object_mut() {
        request.remove("conversationType");
        request.remove("suppressDialout");
    }
    json!({
        "conversationRequest": request,
        "groupContext": null,
        "groupChat": {"threadId": join.thread, "messageId": join.message},
        "participants": {"from": caller.from()},
        "capabilities": null,
        "endpointCapabilities": 73463,
        "clientEndpointCapabilities": 114259690,
        "endpointMetadata": {"holographicCapabilities": 3},
        "meetingInfo": {"tenantId": join.tenant, "organizerId": join.organizer},
        "endpointState": endpoint_state(0),
    })
}

/// The conversation controller's body joining the meeting's call with this offer.
pub fn join_meeting_call(caller: &Caller, join: &MeetingJoin, offer: &str) -> Value {
    json!({
        "conversationRequest": caller.conversation_request(None, true),
        "contentSharing": null,
        "participants": {"from": caller.from(), "to": []},
        "capabilities": null,
        "endpointCapabilities": 73463,
        "clientEndpointCapabilities": 114259690,
        "endpointMetadata": {"holographicCapabilities": 3},
        "groupContext": null,
        "groupChat": {"threadId": join.thread, "messageId": join.message},
        "meetingInfo": {"organizerId": join.organizer, "tenantId": join.tenant},
        "endpointState": endpoint_state(1),
        "callInvitation": caller.call_invitation(offer),
    })
}

/// The acknowledgement a `callAcceptance` waits for: without it the call
/// controller ends the call (430). Names this client's callbacks for the call leg.
pub fn acknowledge_acceptance(caller: &Caller) -> Value {
    let cb = |path: &str| caller.callback(path);
    json!({"callAcceptanceAcknowledgement": {
        "links": {
            "acknowledgement": cb("call/acknowledgement/"),
            "mediaRenegotiation": cb("call/mediaRenegotiation/"),
            "replacement": cb("call/replacement/"),
            "progress": cb("call/progress/"),
            "mediaAnswer": cb("call/mediaAnswer/"),
            "newMediaOffer": cb("call/newMediaOffer/"),
            "redirection": cb("call/redirection/"),
            "balanceUpdate": cb("call/balanceUpdate/"),
            "acceptance": cb("call/acceptance/"),
            "controlVideoStreaming": cb("call/controlVideoStreaming/"),
            "csrcInfo": cb("call/csrcInfo/"),
            "end": cb("call/end/"),
            "retargetCompletion": cb("call/retargetCompletion/"),
            "transfer": cb("call/transfer/"),
            "transferAcceptance": cb("call/transferAcceptance/"),
            "transferCompletion": cb("call/transferCompletion/"),
            "holdCompletion": cb("call/holdCompletion/"),
            "resumeCompletion": cb("call/resumeCompletion/"),
        },
    }})
}

/// `addParticipant`'s body inviting Microsoft's Test Call bot, the only one a Test
/// Call has: it is invited once the media is up, and rings no one.
pub fn invite_test_bot(caller: &Caller, participant: &str) -> Value {
    let oid = caller.mri.strip_prefix("8:orgid:").unwrap_or(caller.mri);
    json!({
        "disableUnmute": false,
        "participants": {
            "from": caller.from(),
            "to": [{"id": format!("28:{ECHO_BOT}"), "participantId": participant}],
        },
        "participantInvitationData": {},
        "replacementDetails": null,
        "groupContext": null,
        "groupChat": {"threadId": format!("19:{oid}_{ECHO_BOT}@unq.gbl.spaces"), "messageId": null},
        "links": {
            "addParticipantSuccess": caller.callback("conversation/addParticipantSuccess/"),
            "addParticipantFailure": caller.callback("conversation/addParticipantFailure/"),
        },
    })
}

/// The call leg's registration of this client's callbacks, where the call controller
/// sends what follows the acceptance.
pub fn register_on_leg(caller: &Caller) -> Value {
    let mut body = acknowledge_acceptance(caller);
    if let Some(links) = body.pointer_mut("/callAcceptanceAcknowledgement/links").and_then(Value::as_object_mut) {
        for path in ["mediaAcknowledgement", "rejection", "dominantSpeakerInfo"] {
            links.insert(path.into(), json!(caller.callback(&format!("call/{path}/"))));
        }
    }
    body["callParticipantUpdate"] = body["callAcceptanceAcknowledgement"].clone();
    body
}

/// `updateEndpointMetadata`'s body, as Teams' web client sends it once placed.
pub fn endpoint_metadata(caller: &Caller) -> Value {
    json!({"participants": {"from": caller.from()}, "endpointMetadata": {"holographicCapabilities": 3}})
}

/// The next long poll of the conversation's broker, from an answer: its lease is 30 s
/// (`expirationTimeInSec`), and a client that lets it lapse loses the call.
pub fn next_subscription(answer: &Value) -> Option<String> {
    answer.get("nextSubscribeUrl").and_then(Value::as_str).filter(|u| u.starts_with("https://")).map(str::to_owned)
}

/// `attach`'s body, answering a ring here: this endpoint's callbacks on the call,
/// and the join of its conversation (as Teams' web client sends them).
pub fn attach_call(caller: &Caller, conversation: &str) -> Value {
    let cb = |path: &str| caller.callback(path);
    json!({
        "attach": {"requireMediaContent": false, "links": {"end": cb("call/end/")},
            "locationContent": null, "networkContent": null, "areaContent": null},
        "capabilities": null,
        "endpointCapabilities": 73463,
        "additionalActions": [{
            "name": "join",
            "url": conversation,
            "waitForResponse": true,
            "input": {
                "capabilities": null,
                "endpointCapabilities": 73463,
                "conversationRequest": {
                    "roster": {"type": "Delta", "rosterUpdate": cb("conversation/rosterUpdate/")},
                    "links": {
                        "conversationEnd": cb("conversation/conversationEnd/"),
                        "conversationUpdate": cb("conversation/conversationUpdate/"),
                        "localParticipantUpdate": cb("conversation/localParticipantUpdate/"),
                        "addParticipantSuccess": cb("conversation/addParticipantSuccess/"),
                        "addParticipantFailure": cb("conversation/addParticipantFailure/"),
                        "receiveMessage": cb("conversation/receiveMessage/"),
                    },
                },
                "endpointMetadata": {},
                "participants": {"from": caller.from()},
            },
        }],
    })
}

/// What an `attach` answered: the call's links (`acceptance`, `subscribe`) and the
/// conversation's (`leave`, `updateEndpointMetadata`), as one `links` object the
/// call's run reads like a placed call's, with the conversation's controller.
pub fn attached(answer: &Value) -> Option<Value> {
    let invitation = answer.pointer("/callInvitation/links")?.as_object()?;
    let joined = answer.pointer("/additionalActionResponses/0/output")?;
    let mut links = joined.get("links").and_then(Value::as_object).cloned().unwrap_or_default();
    for (key, link) in invitation {
        links.entry(key.clone()).or_insert_with(|| link.clone());
    }
    Some(
        json!({"links": links, "conversationController": joined.get("conversationController").cloned().unwrap_or(Value::Null)}),
    )
}

/// `acceptance`'s body: the answer in Teams' dialect, under the offer's media leg.
pub fn accept_call(caller: &Caller, answer: &str, media_leg: Option<&str>, modalities: &[&str]) -> Value {
    let cb = |path: &str| caller.callback(path);
    json!({"callAcceptance": {
        "acceptedBy": caller.from(),
        "acceptedCallModalities": modalities,
        "capabilities": null,
        "endpointCapabilities": 73463,
        "clientEndpointCapabilities": 114259690,
        "links": {
            "mediaRenegotiation": cb("call/mediaRenegotiation/"),
            "transfer": cb("call/transfer/"),
            "replacement": cb("call/replacement/"),
            "balanceUpdate": cb("call/balanceUpdate/"),
            "retargetCompletion": cb("call/retargetCompletion/"),
            "controlVideoStreaming": cb("call/controlVideoStreaming/"),
            "updateMediaDescriptions": cb("call/updateMediaDescriptions"),
        },
        "clientContentForMediaController": {
            "controlVideoStreaming": cb("call/controlVideoStreaming/"),
            "csrcInfo": cb("call/csrcInfo/"),
        },
        "mediaContent": {"blob": answer, "contentType": "application/sdp-ngc-1.0", "mediaLegId": media_leg},
        "pstnContent": {"emergencyCallCountry": "", "platformName": caller.client, "publicApiCall": false},
        "callKeepAliveInterval": null,
    }})
}

/// `leave`'s body.
pub fn leave_call(caller: &Caller) -> Value {
    json!({
        "participants": {"from": caller.from()},
        "conversationTransactionEnd": {"reason": "noError", "code": 0, "phrase": "ConversationEndNoModalityConnected"},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answering_a_ring_attaches_then_accepts_under_its_media_leg() {
        let caller = Caller {
            mri: "8:orgid:me",
            name: "Me",
            endpoint: "ep",
            participant: "p",
            surl: "https://t/",
            random: "r",
            client: CLIENT,
        };
        let attach = attach_call(&caller, "https://conv/c1");
        assert_eq!(attach["additionalActions"][0]["url"], "https://conv/c1");
        assert_eq!(attach["attach"]["links"]["end"], "https://t/callAgent/ep/r/call/end/");
        let answer = json!({
            "callInvitation": {"links": {"acceptance": "https://cc/accept", "subscribe": "https://b/1", "leave": "not this"}},
            "additionalActionResponses": [{"output": {"conversationController": "https://conv/c1",
                "links": {"leave": "https://conv/leave", "updateEndpointMetadata": "https://conv/meta"}}}],
        });
        let links = attached(&answer).unwrap();
        assert_eq!(links["links"]["acceptance"], "https://cc/accept");
        assert_eq!(links["links"]["subscribe"], "https://b/1");
        assert_eq!(links["links"]["leave"], "https://conv/leave", "the conversation's own leave");
        assert_eq!(links["conversationController"], "https://conv/c1");
        assert_eq!(attached(&json!({})), None);
        let accept = accept_call(&caller, "v=0", Some("LEG"), &["Audio", "Video"]);
        let renegotiate = renegotiate(&caller, "v=1", Some("LEG"), &["Audio", "ScreenSharer"], true, Renewal::Change);
        assert_eq!(
            renegotiate["mediaNegotiation"]["links"]["mediaAnswer"],
            "https://t/callAgent/ep/r/call/mediaAnswer/"
        );
        assert_eq!(renegotiate["mediaNegotiation"]["mediaContent"]["blob"], "v=1");
        assert_eq!(renegotiate["mediaNegotiation"]["callModalities"], json!(["Audio", "ScreenSharer"]));
        assert_eq!(
            renegotiate["mediaNegotiation"]["mediaContent"]["negotiationTag"],
            format!("{};ss_1", caller.participant)
        );
        assert_eq!(accept["callAcceptance"]["acceptedCallModalities"], json!(["Audio", "Video"]));
        assert_eq!(accept["callAcceptance"]["mediaContent"]["mediaLegId"], "LEG");
        assert_eq!(accept["callAcceptance"]["acceptedBy"]["endpointId"], "ep");
    }

    #[test]
    fn a_group_call_tells_what_it_sends_on_the_links_its_acceptance_names() {
        let caller = Caller {
            mri: "8:orgid:me",
            name: "Me",
            endpoint: "ep",
            participant: "p",
            surl: "https://t/",
            random: "r",
            client: CLIENT,
        };
        let accepted = json!({"url": "https://x/callAgent/ep/r/call/acceptance/", "body": {"callAcceptance": {
            "links": {"updateMediaDescriptions": "https://fp/ep/cc/v1/active/1/updateMediaDescriptions?i=1",
                "applyChannelParameters": "https://fp/ep/cc/v1/mcProxy/1/applyChannelParameters?i=1"},
            "mediaContent": {"blob": "v=0"}}}});
        let CallEvent::Accepted { media_descriptions, channel_parameters, .. } = call_event(&accepted) else {
            panic!("not an answer")
        };
        assert_eq!(media_descriptions.as_deref(), Some("https://fp/ep/cc/v1/active/1/updateMediaDescriptions?i=1"));
        assert_eq!(channel_parameters.as_deref(), Some("https://fp/ep/cc/v1/mcProxy/1/applyChannelParameters?i=1"));
        let callback = json!({"body": {"callAcceptance": {"links": {"updateMediaDescriptions": "wss://t/x"},
            "mediaContent": {"blob": "v=0"}}}});
        assert!(matches!(call_event(&callback), CallEvent::Accepted { media_descriptions: None, .. }));

        let descriptions = json!([{"mid": "1", "direction": "sendrecv", "label": "main-video"}, {"mid": "2", "direction": "recvonly"}]);
        let update = update_media_descriptions(&caller, descriptions.clone(), false, 2);
        assert_eq!(
            update,
            json!({"UpdateMediaDescriptions": {"mediaDescriptions": {
                "descriptions": descriptions, "negotiationTag": "p;v_1", "requestId": 2}}})
        );
        let share = update_media_descriptions(&caller, json!([]), true, 3);
        assert_eq!(share["UpdateMediaDescriptions"]["mediaDescriptions"]["negotiationTag"], "p;ss_1");

        let mut invitation = start_channel_call(&caller, "19:t@thread.tacv2", "v=0");
        describe_media(&mut invitation, json!([{"mid": "1", "direction": "recvonly"}]));
        assert_eq!(
            invitation["callInvitation"]["mediaContent"]["mediaDescriptions"],
            json!({"descriptions": [{"mid": "1", "direction": "recvonly"}], "requestId": 1})
        );
        assert_eq!(invitation["callInvitation"]["mediaContent"]["blob"], "v=0");

        let caps = camera_capabilities("1", 1);
        assert_eq!(caps["applyChannelParameters"]["multiChannelParameter"]["mids"], json!(["1"]));
        let parameter = caps["applyChannelParameters"]["multiChannelParameter"]["mediaParameter"].as_str().unwrap();
        let parameter: Value = serde_json::from_str(parameter).unwrap();
        assert_eq!(parameter["maxVideoSendCapabilities"]["caps"]["max-streams"], 1);
        assert_eq!(parameter["maxVideoSendCapabilities"]["caps"]["sequence-number"], 1);

        let sharer = screen_sharer(&caller, 1);
        assert_eq!(sharer["to"][0]["id"], "8:orgid:me");
        assert_eq!(
            sharer["to"][0]["propertyBag"]["screenSharerAttributes"],
            json!({"sequenceNumber": 1, "value": {"source": 1}})
        );
        assert_eq!(
            sharer["links"]["updateParticipantPropertiesStatus"],
            "https://t/callAgent/ep/r/conversation/updateParticipantPropertiesStatus/"
        );
    }

    #[test]
    fn a_conversation_is_known_through_its_proxy_and_query() {
        let direct = "https://conv-euno-05-prod-aks.conv.skype.com/conv/h5HP/";
        let proxied = "https://api.flightproxy.teams.microsoft.com/api/v2/ep/conv.skype.com/conv/h5HP?i=10";
        assert!(same_conversation(direct, proxied));
        assert!(!same_conversation(direct, "https://conv.skype.com/conv/other/"));
        assert!(!same_conversation("https://x/", "https://x/"));
    }

    #[test]
    fn the_broker_says_where_to_poll_next() {
        let answer = json!({"message": "", "nextSubscribeUrl": "https://x/subscribe/1/0", "expirationTimeInSec": 30});
        assert_eq!(next_subscription(&answer).as_deref(), Some("https://x/subscribe/1/0"));
        assert_eq!(next_subscription(&json!({"nextSubscribeUrl": "http://x"})), None);
    }

    #[test]
    fn a_new_offer_on_the_call_is_read() {
        let push = json!({"body": {"mediaNegotiation": {
            "links": {"mediaAnswer": "https://cc/answer"},
            "mediaContent": {"blob": "v=0", "mediaLegId": "LEG"},
        }}});
        assert_eq!(
            call_event(&push),
            CallEvent::Negotiation {
                sdp: "v=0".into(),
                answer_link: "https://cc/answer".into(),
                media_leg: Some("LEG".into()),
                fresh: false,
                escalation: false,
            }
        );
    }

    #[test]
    fn an_answer_to_this_sides_offer_is_acknowledged_on_its_own_link() {
        let push = json!({"body": {"mediaAnswer": {
            "links": {"mediaAcknowledgement": "https://cc/mediaAnswers/1/acknowledge"},
            "mediaContent": {"blob": "v=0"},
        }}});
        let CallEvent::Accepted { acknowledge, .. } = call_event(&push) else { panic!("not an answer") };
        assert_eq!(acknowledge.as_deref(), Some("https://cc/mediaAnswers/1/acknowledge"));
    }

    #[test]
    fn pushes_say_what_happened() {
        let accepted = json!({"url": "https://x/callAgent/e/r/call/acceptance/", "body": json!({"callAcceptance": {
            "callKeepAliveInterval": 2700,
            "links": {"acknowledgement": "https://cc/ack", "mediaRenegotiation": "https://cc/active/1/renegotiate",
                "controlVideoStreaming": "https://cc/mcProxy/1/controlVideoStreaming"},
            "mediaContent": {"blob": "v=0"}}}).to_string()});
        assert_eq!(
            call_event(&accepted),
            CallEvent::Accepted {
                sdp: "v=0".into(),
                acknowledge: Some("https://cc/ack".into()),
                call_leg: None,
                renegotiation: Some("https://cc/active/1/renegotiate".into()),
                media_descriptions: None,
                channel_parameters: None,
                video_control: Some("https://cc/mcProxy/1/controlVideoStreaming".into()),
                keep_alive_seconds: Some(2700),
                lobby: false,
            }
        );
        let acknowledged = json!({"callAcceptanceAcknowledgement": {"links": {"mediaRenegotiation": "https://cc/r"}}});
        assert_eq!(renegotiation_link(&acknowledged).as_deref(), Some("https://cc/r"));
        assert_eq!(renegotiation_link(&json!({"links": {"mediaRenegotiation": "wss://x"}})), None);
        assert!(is_call_callback(&accepted, "e"));
        assert!(!is_call_callback(&accepted, "other"));
        let ended = json!({"body": {"callEnd": {"phrase": "Busy"}}});
        assert_eq!(call_event(&ended), CallEvent::Ended { phrase: Some("Busy".into()) });
        assert_eq!(call_event(&json!({"body": "{}"})), CallEvent::Other);
        let roster = json!({"url": "https://x/callAgent/e/r/conversation/rosterUpdate/", "body": {"participants": {
            "8:orgid:a": {"details": {"displayName": "Ana"}, "endpoints": {"x": {"call": {"mediaStreams": [
                {"type": "audio", "label": "main-audio", "sourceId": 414, "direction": "sendrecv"},
                {"type": "video", "label": "main-video", "sourceId": 415, "direction": "sendrecv"},
                {"type": "applicationsharing-video", "label": "applicationsharing-video", "sourceId": 425, "direction": "recvonly"},
                {"type": "data", "label": "data", "sourceId": 426, "direction": "sendrecv"},
            ]}}}},
            "8:orgid:b": {"details": {"displayName": "Bo"}, "endpoints": {}},
        }}});
        assert_eq!(
            call_event(&roster),
            CallEvent::Roster(RosterUpdate {
                sequence: None,
                full: false,
                changes: vec![
                    RosterChange {
                        mri: "8:orgid:a".into(),
                        name: "Ana".into(),
                        present: true,
                        sources: vec![
                            Source { id: 415, screen: false, live: true },
                            Source { id: 425, screen: true, live: false },
                        ],
                        version: None,
                    },
                    RosterChange {
                        mri: "8:orgid:b".into(),
                        name: "Bo".into(),
                        present: false,
                        sources: Vec::new(),
                        version: None,
                    },
                ]
            })
        );
    }

    #[test]
    fn a_gzip_push_opens() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(br#"{"callEnd":{"phrase":"x"}}"#).unwrap();
        let body = base64::engine::general_purpose::STANDARD.encode(gz.finish().unwrap());
        let envelope = json!({"headers": {"X-Microsoft-Skype-Content-Encoding": "gzip"}, "body": body});
        assert_eq!(call_event(&envelope), CallEvent::Ended { phrase: Some("x".into()) });
    }

    #[test]
    fn a_test_call_names_no_one() {
        let caller = Caller {
            mri: "8:orgid:me",
            name: "Me",
            endpoint: "e",
            participant: "p",
            surl: "https://t/",
            random: "r",
            client: "c",
        };
        let test = place_call(&caller, &[], None, "v=0", "m");
        assert_eq!(test["participants"]["to"], json!([]));
        assert_eq!(test["scenario"], "UserInitiatedTestCall");
        assert_eq!(test["callInvitation"]["links"]["acceptance"], "https://t/callAgent/e/r/call/acceptance/");
        let real = place_call(&caller, &["8:orgid:x".to_owned()], None, "v=0", "m");
        assert_eq!(real["groupChat"], Value::Null);
        let group = place_call(&caller, &["8:orgid:x".to_owned()], Some("19:t@thread.v2"), "v=0", "m");
        assert_eq!(group["groupChat"]["threadId"], "19:t@thread.v2");
        assert_eq!(real["participants"]["to"][0]["id"], "8:orgid:x");
        assert_eq!(real.get("scenario"), None);
    }

    #[test]
    fn a_thread_joins_its_running_call_else_its_meeting() {
        let live = json!({"status": "Active", "groupCallInitiator": "8:orgid:starter",
            "meetingInfo": {"organizerId": "org", "tenantId": "ten"}})
        .to_string();
        let meeting = json!({"organizerId": "planner", "tenantId": "ten2",
            "meetingJoinUrl": "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d"})
        .to_string();
        let running = json!({"properties": {"awareness_conversationLiveState:0": live, "meeting": meeting}});
        let join = meeting_join(&running, "19:t@thread.v2", "mine").unwrap();
        assert_eq!(
            join,
            MeetingJoin {
                thread: "19:t@thread.v2".into(),
                message: "0".into(),
                organizer: "org".into(),
                tenant: "ten".into()
            }
        );
        let planned = json!({"threadProperties": {"meeting": meeting,
            "awareness_conversationLiveState:0": json!({"status": "Ended"}).to_string()}});
        let join = meeting_join(&planned, "19:meeting_x@thread.v2", "mine").unwrap();
        assert_eq!((join.organizer.as_str(), join.tenant.as_str(), join.message.as_str()), ("planner", "ten2", "0"));
        let huddle = json!({"properties": {"awareness_conversationLiveState:0":
            json!({"status": "Active", "groupCallInitiator": "8:orgid:starter"}).to_string()}});
        let join = meeting_join(&huddle, "19:c@thread.tacv2", "mine").unwrap();
        assert_eq!((join.organizer.as_str(), join.tenant.as_str()), ("starter", "mine"));
        assert_eq!(meeting_join(&json!({"properties": {"topic": "x"}}), "19:c@thread.tacv2", "mine"), None);
    }

    #[test]
    fn a_group_chats_running_call_is_joined_with_its_initiator_as_organizer() {
        let live = json!({"properties": {"awareness_conversationLiveState:0":
            json!({"status": "Active", "groupCallInitiator": "8:orgid:starter"}).to_string()}});
        assert_eq!(
            running_call(&live, "19:g@thread.v2", "mine"),
            Some(MeetingJoin {
                thread: "19:g@thread.v2".into(),
                message: "0".into(),
                organizer: "starter".into(),
                tenant: "mine".into()
            })
        );
        let planned = json!({"properties": {"meeting": json!({"organizerId": "planner"}).to_string()}});
        assert_eq!(running_call(&planned, "19:g@thread.v2", "mine"), None);
        let ended = json!({"properties": {"awareness_conversationLiveState:0":
            json!({"status": "Ended", "groupCallInitiator": "8:orgid:starter"}).to_string()}});
        assert_eq!(running_call(&ended, "19:g@thread.v2", "mine"), None);
    }

    #[test]
    fn the_call_leg_is_kept_alive_at_most_a_minute_apart() {
        use std::time::Duration;
        assert_eq!(keep_alive_every(None), Duration::from_secs(60));
        assert_eq!(keep_alive_every(Some(2700)), Duration::from_secs(60));
        assert_eq!(keep_alive_every(Some(30)), Duration::from_secs(27));
        assert_eq!(keep_alive_every(Some(1)), Duration::from_secs(5));
    }

    #[test]
    fn a_video_request_goes_to_the_call_leg_as_the_data_channel_carries_it() {
        let mut channel = crate::datachannel::Channel::new(213);
        let request = channel.request(212, Some(425), true);
        assert_eq!(control_video(request.clone()), json!({"controlVideoStreaming": request}));
        assert_eq!(request["sequenceNumber"], 1);
        let framed = channel.sr(request.clone());
        assert_eq!(crate::datachannel::messages(&framed)[0]["controlVideoStreaming"], request);
    }

    #[test]
    fn a_meeting_link_names_its_message() {
        assert_eq!(
            join_message("https://teams.microsoft.com/l/meetup-join/19%3ab%40thread.tacv2/1700000000000?context=x")
                .as_deref(),
            Some("1700000000000")
        );
        assert_eq!(join_message("https://teams.microsoft.com/l/call/0/0?users=a"), None);
    }

    #[test]
    fn a_channel_call_and_a_meeting_join_speak_like_teams() {
        let caller = Caller {
            mri: "8:orgid:me",
            name: "Me",
            endpoint: "e",
            participant: "p",
            surl: "https://t/",
            random: "r",
            client: "c",
        };
        let start = start_channel_call(&caller, "19:c@thread.tacv2", "v=0");
        assert_eq!(start["conversationRequest"]["conversationType"], "huddleGroupCall");
        assert_eq!(start["groupChat"], json!({"threadId": "19:c@thread.tacv2", "messageId": null}));
        assert_eq!(start["participants"]["to"], json!([]));
        assert_eq!(start["callInvitation"]["mediaContent"]["blob"], "v=0");
        let join = MeetingJoin {
            thread: "19:m@thread.v2".into(),
            message: "0".into(),
            organizer: "org".into(),
            tenant: "ten".into(),
        };
        let resolve = join_meeting(&caller, &join);
        assert_eq!(resolve["meetingInfo"], json!({"tenantId": "ten", "organizerId": "org"}));
        assert_eq!(resolve["groupChat"]["messageId"], "0");
        assert!(resolve.get("callInvitation").is_none());
        assert!(resolve["conversationRequest"].get("conversationType").is_none());
        let call = join_meeting_call(&caller, &join, "v=0");
        assert_eq!(call["callInvitation"]["links"]["acceptance"], "https://t/callAgent/e/r/call/acceptance/");
        assert_eq!(call["meetingInfo"]["organizerId"], "org");
    }

    #[test]
    fn a_refused_offer_and_a_conversations_end_are_told_apart() {
        let refused = json!({"url": "https://x/callAgent/e/r/call/rejection/", "body": {
            "mediaNegotiationFailure": {"code": 488, "phrase": "NotAcceptableHere"},
            "debugContent": {"reason": "m-lines"}}});
        match call_event(&refused) {
            CallEvent::Rejected { reason } => assert!(reason.contains("488") && reason.contains("m-lines"), "{reason}"),
            other => panic!("{other:?}"),
        }
        let over = json!({"url": "https://x/callAgent/e/r/conversation/conversationEnd/", "body": {
            "code": 0, "phrase": "Call ended", "subCode": 0, "callControllerTransactionEnd": true}});
        assert_eq!(call_event(&over), CallEvent::Ended { phrase: Some("Call ended".into()) });
    }

    #[test]
    fn the_relays_go_by_udp_tcp_and_tls_as_teams_web_client_offers_them() {
        let tokens = json!({"tokens": [{"realm": "\"rtcmedia\"", "username": "u1", "password": "p1"}, {"realm": "x"}],
            "expires": 604800});
        assert_eq!(
            relay_servers(&tokens),
            vec![RelayServer {
                urls: vec![
                    "turn:default.relay.teams.microsoft.com:3478?transport=udp".into(),
                    "turn:default.relay.teams.microsoft.com:443?transport=tcp".into(),
                    "turns:default.relay.teams.microsoft.com:443".into(),
                ],
                username: "u1".into(),
                credential: "p1".into(),
            }]
        );
        assert!(relay_servers(&json!({})).is_empty());
    }

    #[test]
    fn a_meeting_lobby_a_left_participant_and_a_stale_roster_push_are_told_apart() {
        let accepted = json!({"body": {"callAcceptance": {"controllerName": "lobby", "mediaContent": {"blob": "v=0"}, "links": {}}}});
        assert!(matches!(call_event(&accepted), CallEvent::Accepted { lobby: true, .. }));
        let push = |sequence: u64, participants: Value, kind: &str| {
            call_event(&json!({"url": "https://x/callAgent/e/r/conversation/rosterUpdate/",
                "body": {"sequenceNumber": sequence, "type": kind, "participants": participants}}))
        };
        let waiting = push(1, json!({"8:orgid:a": {"version": 3, "endpoints": {"x": {"lobby": {}}}}}), "Delta");
        assert_eq!(
            waiting,
            CallEvent::Roster(RosterUpdate {
                changes: vec![RosterChange {
                    mri: "8:orgid:a".into(),
                    name: String::new(),
                    present: false,
                    sources: vec![],
                    version: Some(3)
                }],
                sequence: Some(1),
                full: false,
            })
        );
        let CallEvent::Roster(left) = push(
            2,
            json!({"8:orgid:b": {"state": "inactive", "endpoints": {"x": {"call": {}}}}}),
            "MultiPartyEndpoint",
        ) else {
            panic!("a roster push");
        };
        assert!(left.full && !left.changes[0].present);

        let mut roster = Roster::default();
        let change = |mri: &str, version: Option<u64>| RosterChange {
            mri: mri.into(),
            name: String::new(),
            present: true,
            sources: vec![],
            version,
        };
        let update = |changes, sequence| RosterUpdate { changes, sequence, full: false };
        assert_eq!(roster.take(update(vec![change("8:orgid:A", Some(5))], Some(2))).unwrap().0.len(), 1);
        assert_eq!(roster.take(update(vec![change("8:orgid:A", Some(6))], Some(2))), None, "no newer than the last");
        assert!(roster.take(update(vec![change("8:orgid:A", Some(4))], Some(3))).unwrap().0.is_empty());
        assert_eq!(roster.take(update(vec![change("8:orgid:a", Some(5))], None)).unwrap().0.len(), 1);
        assert_eq!(roster.take(update(vec![change("8:orgid:a", None)], None)).unwrap().0.len(), 1);
    }

    #[test]
    fn stale_participant_details_do_not_remove_a_member_named_by_the_full_roster() {
        let mut roster = Roster::default();
        let update = |version, full| RosterUpdate {
            changes: vec![RosterChange {
                mri: "8:orgid:A".into(),
                name: String::new(),
                present: true,
                sources: vec![],
                version: Some(version),
            }],
            sequence: None,
            full,
        };
        roster.take(update(5, false)).unwrap();
        let (changes, members) = roster.take(update(4, true)).unwrap();
        assert!(changes.is_empty());
        assert!(members.unwrap().contains("8:orgid:a"));
    }

    #[test]
    fn a_channels_running_call_names_its_own_message_an_expired_one_none() {
        let state = |extra: Value| {
            let mut live = json!({"status": "Active", "groupCallInitiator": "8:orgid:s"});
            live.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            live.to_string()
        };
        let running = |key: &str, extra: Value| {
            running_call(&json!({"properties": {key: state(extra)}}), "19:c@thread.tacv2", "t")
        };
        assert_eq!(
            running("awareness_conversationLiveState:1700000000001", json!({})).unwrap().message,
            "1700000000001"
        );
        assert_eq!(
            running("awareness_conversationLiveState:1", json!({"messageId": "1700000000002"})).unwrap().message,
            "1700000000002"
        );
        assert_eq!(running("awareness_conversationLiveState", json!({})).unwrap().message, "0");
        assert_eq!(running("awareness_conversationLiveState:1", json!({"expiration": 1_000_000})), None);
        assert_eq!(running("awareness_conversationLiveState:1", json!({"expiration": "2000-01-01T00:00:00Z"})), None);
        let later = chrono::Utc::now().timestamp_millis() + 60_000;
        assert!(running("awareness_conversationLiveState:1", json!({"expiration": later})).is_some());
        let meeting = json!({"organizerId": "planner", "tenantId": "ten2"}).to_string();
        assert_eq!(
            meeting_join(&json!({"properties": {"meeting": meeting}}), "19:meeting_y@thread.v2", "mine"),
            Some(MeetingJoin {
                thread: "19:meeting_y@thread.v2".into(),
                message: "0".into(),
                organizer: "planner".into(),
                tenant: "ten2".into()
            })
        );
    }

    #[test]
    fn the_leg_is_told_again_where_to_call_back_and_its_links_move_with_its_acknowledgement() {
        let caller = Caller {
            mri: "8:orgid:me",
            name: "Me",
            endpoint: "e",
            participant: "p",
            surl: "https://t/",
            random: "r",
            client: CLIENT,
        };
        let leg = register_on_leg(&caller).to_string();
        for name in ["mediaAcknowledgement", "rejection", "dominantSpeakerInfo"] {
            assert!(leg.contains(&format!("https://t/callAgent/e/r/call/{name}/")), "{name}");
        }
        let links = notification_links(&caller);
        assert_eq!(
            links["roster"],
            json!({"type": "Delta", "rosterUpdate": "https://t/callAgent/e/r/conversation/rosterUpdate/"})
        );
        assert_eq!(links["links"]["conversationEnd"], "https://t/callAgent/e/r/conversation/conversationEnd/");
        assert_eq!(keep_alive(), json!({"callParticipantUpdate": {}}));
        let moved = json!({"body": {"mediaAcknowledgement": {"links": {"callLeg": "https://cc/leg2",
            "mediaRenegotiation": "https://cc/r2", "applyChannelParameters": "https://cc/a2"}}}});
        assert_eq!(
            call_event(&moved),
            CallEvent::Relinked(LegLinks {
                call_leg: Some("https://cc/leg2".into()),
                renegotiation: Some("https://cc/r2".into()),
                channel_parameters: Some("https://cc/a2".into()),
                ..LegLinks::default()
            })
        );
        let done =
            |code: u64| call_event(&json!({"body": {"retargetCompletion": {"retargetCompleted": {"code": code}}}}));
        assert_eq!(done(0), CallEvent::Retargeted { ok: true });
        assert_eq!(done(500), CallEvent::Retargeted { ok: false });
    }

    #[test]
    fn a_lost_connection_restarts_a_new_one_is_offered_fresh_an_escalation_answered_in_kind() {
        let caller = Caller {
            mri: "8:orgid:me",
            name: "Me",
            endpoint: "e",
            participant: "p",
            surl: "https://t/",
            random: "r",
            client: CLIENT,
        };
        let content = |renewal| {
            renegotiate(&caller, "v=1", None, &["Audio"], false, renewal)["mediaNegotiation"]["mediaContent"].clone()
        };
        assert!(content(Renewal::Change).get("newOffer").is_none());
        assert_eq!(content(Renewal::Restart)["newOffer"], false);
        assert_eq!(content(Renewal::Fresh)["newOffer"], true);
        assert_eq!(content(Renewal::Restart)["requiredFeatures"], "nonByPass");
        let offered = json!({"body": {"mediaNegotiation": {"escalationOccurring": true,
            "links": {"mediaAnswer": "https://cc/a"}, "mediaContent": {"blob": "v=0", "newOffer": true}}}});
        assert_eq!(
            call_event(&offered),
            CallEvent::Negotiation {
                sdp: "v=0".into(),
                answer_link: "https://cc/a".into(),
                media_leg: None,
                fresh: true,
                escalation: true
            }
        );
        let answer = answer_negotiation("v=2", None, &["Audio"], true, true);
        assert_eq!(answer["mediaAnswer"]["mediaContent"]["newOffer"], true);
        assert_eq!(answer["mediaAnswer"]["mediaContent"]["escalationOccurring"], true);
        let mut fresh = renegotiate(&caller, "v=1", None, &["Audio"], false, Renewal::Fresh);
        describe_media(&mut fresh, json!([{"mid": "0"}]));
        assert_eq!(
            fresh["mediaNegotiation"]["mediaContent"]["mediaDescriptions"],
            json!({"descriptions": [{"mid": "0"}], "requestId": 1})
        );
    }

    #[test]
    fn a_video_is_asked_for_on_the_section_teams_numbers_and_a_missed_keep_alive_retried_in_steps() {
        let request = json!({"sequenceNumber": 1});
        assert_eq!(
            request_video("3", request),
            json!({"applyChannelParameters": {"multiChannelParameter": {"mids": ["3"],
                "mediaParameter": "{\"controlVideoStreaming\":{\"sequenceNumber\":1}}"}}})
        );
        let steps: Vec<_> = (0..=5).map(|n| keep_alive_retry(n).map(|d| d.as_secs())).collect();
        assert_eq!(steps, [None, Some(2), Some(5), Some(15), Some(30), None]);
    }
}
