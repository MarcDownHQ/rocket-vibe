//! The message kinds beside text: recordings, contacts, locations, polls, Loop
//! components, Skype's media. One the apps cannot draw says what it is, as an
//! event after its author's name, instead of leaving no trace.

use serde_json::{Value, json};

use crate::entities::decode;
use crate::html::{Tag, attribute, tags};
use crate::media;
use crate::translate::{html_to_markdown, is_graph_share, one_on_one, str_of};

pub const UNSUPPORTED: &str = "rv-unsupported";
pub(crate) const UNSUPPORTED_CARD: &str = "rv-unsupported-card";

/// What a message shows.
#[derive(Debug, PartialEq)]
pub(crate) enum Content {
    /// Its text and what its properties carry.
    Body,
    /// This text and these attachments.
    Read(String, Vec<Value>),
    /// A sentence after its author's name, with its parameter.
    Event(&'static str, Option<String>),
    /// Nothing, as in Teams.
    Hidden,
}

impl Content {
    /// The row's text, or its event's parameter, its attachments and its event.
    pub(crate) fn parts(self) -> Option<(Option<String>, Vec<Value>, Option<&'static str>)> {
        match self {
            Content::Read(text, attachments) => Some((Some(text), attachments, None)),
            Content::Event(kind, param) => Some((param, Vec::new(), Some(kind))),
            Content::Body | Content::Hidden => None,
        }
    }
}

/// The kind of a message, `RichText/` aside and in lower case; None for one
/// that is no message (a thread event, a control or an unknown family).
fn family(kind: &str) -> Option<String> {
    let kind = kind.to_ascii_lowercase();
    match kind.strip_prefix("richtext") {
        Some(rest) => Some(rest.trim_start_matches('/').to_owned()),
        None if matches!(kind.as_str(), "text" | "collaborate" | "embed" | "poll" | "smartcard") => Some(kind),
        None => None,
    }
}

/// The kinds Teams keeps in a conversation and draws nowhere: a meeting's ids
/// and the call history's own rows.
fn undrawn(family: &str) -> bool {
    family == "media_meetingobjects" || family.starts_with("media_calllog")
}

/// Whether a kind never makes a row, so that it cannot be read past either.
pub(crate) fn never_shown(kind: &str) -> bool {
    kind.starts_with("ThreadActivity/") || kind.starts_with("Control/") || family(kind).is_some_and(|f| undrawn(&f))
}

pub(crate) fn read(conversation: &str, raw: &Value) -> Content {
    let kind = str_of(raw, "messagetype").unwrap_or_default();
    let content = str_of(raw, "content").unwrap_or_default();
    let Some(family) = family(kind) else {
        let files = crate::translate::file_attachments(raw).is_some();
        return if files { Content::Body } else { Content::Hidden };
    };
    match family.as_str() {
        "" | "html" | "text" | "collaborate" | "embed" | "files" => Content::Body,
        "sms" if content.trim_start().starts_with('<') => Content::Read(html_to_markdown(content), Vec::new()),
        "sms" => Content::Read(content.trim().to_owned(), Vec::new()),
        "media_card" => match crate::cards::activity(content) {
            Some((text, cards)) if !text.is_empty() || !cards.is_empty() => Content::Read(text, cards),
            _ => Content::Event(UNSUPPORTED_CARD, None),
        },
        "media_callrecording" | "media_localrecording" => recording(conversation, content, &family),
        "media_calltranscript" if one_on_one(conversation) => Content::Event("rv-transcript", None),
        "media_calltranscript" => Content::Hidden,
        "contacts" => Content::Event("rv-shared-contact", contacts(content)),
        "location" => Content::Event("rv-shared-location", location(content)),
        "poll" => Content::Event("rv-unsupported-poll", None),
        "scheduledcallinvite" => Content::Event("rv-unsupported-call", None),
        family if undrawn(family) => Content::Hidden,
        _ => match media::uri_object(content) {
            Some(shown) => Content::Read(String::new(), vec![shown]),
            None if crate::translate::file_attachments(raw).is_some() => Content::Body,
            None => {
                let name = kind.rsplit('/').next().unwrap_or(kind);
                Content::Event(UNSUPPORTED, Some(name.strip_prefix("Media_").unwrap_or(name).to_owned()))
            }
        },
    }
}

fn element<'a>(content: &'a str, name: &str) -> Option<Tag<'a>> {
    tags(content).find(|tag| !tag.closing && tag.name == name)
}

fn value(tag: &Tag, name: &str) -> Option<String> {
    attribute(tag.text, name).map(decode).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Who a recording's row is about: the one who stopped it, else who started it.
pub(crate) fn recorder(raw: &Value) -> Option<String> {
    let kind = str_of(raw, "messagetype").and_then(family)?;
    if !matches!(kind.as_str(), "media_callrecording" | "media_localrecording") {
        return None;
    }
    let content = str_of(raw, "content")?;
    let person = |name| element(content, name).and_then(|tag| value(&tag, "value")).filter(|mri| mri.contains(':'));
    let stopped = element(content, "recordingstatus").and_then(|tag| value(&tag, "code")).as_deref() == Some("202");
    stopped.then(|| person("recordingterminatorid")).flatten().or_else(|| person("recordinginitiatorid"))
}

/// A recording's message: its file once it is saved where Graph reads it, else
/// the state it tells (`RecordingStatus`: 0 started, 202 stopped, 200 saved,
/// anything else failed). One of a transcript alone shows in a one-to-one chat
/// only, and one without `contentTypes` nowhere, as in Teams.
fn recording(conversation: &str, content: &str, family: &str) -> Content {
    let items: Vec<(String, String)> = tags(content)
        .filter(|tag| !tag.closing && tag.name == "item")
        .filter_map(|tag| Some((value(&tag, "type")?, value(&tag, "uri")?)))
        .collect();
    let item = |kind: &str| items.iter().find(|(known, _)| known.eq_ignore_ascii_case(kind)).map(|(_, uri)| uri);
    if let Some(url) = item("onedriveForBusinessVideo").filter(|url| is_graph_share(url)) {
        return Content::Read(
            String::new(),
            vec![json!({ "title": title(content, url), "title_link": url, "type": "file" })],
        );
    }
    if let Some(url) = item("amsVideo").map(|uri| format!("{}/views/video", uri.trim_end_matches('/')))
        && media::object_view(&url).is_some()
    {
        return Content::Read(String::new(), vec![json!({ "video_url": url, "title": title(content, "") })]);
    }
    let holds = element(content, "recordingcontent").and_then(|tag| value(&tag, "contentTypes"));
    match holds.as_deref() {
        Some("Transcript") if !one_on_one(conversation) => return Content::Hidden,
        Some("Transcript") => return Content::Event("rv-transcript", None),
        None if family == "media_callrecording" => return Content::Hidden,
        _ => {}
    }
    let status = element(content, "recordingstatus");
    let read = |name| status.as_ref().and_then(|tag| value(tag, name)).unwrap_or_default();
    let (code, status) = (read("code"), read("status"));
    Content::Event(
        match (code.as_str(), status.as_str()) {
            (_, "Initial") => "rv-recording-started",
            (_, "ChunkFinished" | "ExportRetryStarted") => "rv-recording-stopped",
            (_, "Success") if family == "media_localrecording" => "rv-recording-stopped",
            (_, "Success" | "ExportRetrySuccess") => "rv-recording-saved",
            ("0", "") => "rv-recording-started",
            ("202", "") => "rv-recording-stopped",
            ("200", "") => "rv-recording-saved",
            _ => "rv-recording-failed",
        },
        None,
    )
}

/// A recording's name: its file's, else the meeting's title.
fn title(content: &str, url: &str) -> String {
    let file = url.split(['?', '#']).next().unwrap_or_default().rsplit('/').next().unwrap_or_default();
    let file =
        Some(crate::translate::percent_decoded(file)).filter(|name| name.contains('.') && !name.ends_with(".aspx"));
    element(content, "originalname")
        .and_then(|tag| value(&tag, "v"))
        .or(file)
        .or_else(|| {
            let tag = element(content, "title")?;
            let text = &content[tag.end..crate::html::element_end(content, &tag).0];
            Some(format!("{}.mp4", decode(text).trim())).filter(|name| name.len() > 4)
        })
        .unwrap_or_else(|| "recording.mp4".to_owned())
}

/// The people a contact card names: `<c s="<skype id>" f="<name>"/>` each.
fn contacts(content: &str) -> Option<String> {
    let names: Vec<String> = tags(content)
        .filter(|tag| !tag.closing && tag.name != "contacts")
        .filter_map(|tag| value(&tag, "f").or_else(|| value(&tag, "s")))
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// A location's address, else its coordinates, which Skype writes in degrees
/// or in millionths of a degree.
fn location(content: &str) -> Option<String> {
    let tag = element(content, "location")?;
    let degrees = |name: &str, most: f64| -> Option<String> {
        let read: f64 = value(&tag, name)?.parse().ok()?;
        let degrees = if read.abs() > most { read / 1e6 } else { read };
        (degrees.abs() <= most).then(|| format!("{degrees:.5}"))
    };
    value(&tag, "address").or_else(|| Some(format!("{}, {}", degrees("latitude", 90.0)?, degrees("longitude", 180.0)?)))
}
