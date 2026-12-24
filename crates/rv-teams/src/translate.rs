//! Teams into the store's rows: the aggregator's chats and channels as rooms
//! and read states, the chat service's messages (HTML) as the markdown the
//! renderer reads, emotions as reactions.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use rv_provider::normalize::{Message, Room, Subscription};

use crate::entities::{decode, decode_with};
use crate::html::{attribute, element_end, is_item, next_tag, tag_end, tag_name};
use crate::media::{self, image, object_view};
use crate::{kinds, marks};

pub use crate::media::is_teams_image;

/// A message id: the conversation and the server id, which is only unique within it.
pub fn message_id(conversation: &str, id: &str) -> String {
    format!("{conversation}/{id}")
}

/// The conversation and the server id of a message id.
pub fn split_id(id: &str) -> Option<(&str, &str)> {
    let (conversation, server) = id.rsplit_once('/')?;
    (!conversation.is_empty() && !server.is_empty() && server.bytes().all(|b| b.is_ascii_digit()))
        .then_some((conversation, server))
}

/// The message's link in Teams itself.
pub fn permalink(rid: &str, msg_id: &str) -> String {
    let server = split_id(msg_id).map_or(msg_id, |(_, id)| id);
    let mut url = url::Url::parse("https://teams.microsoft.com/l/message/").expect("Teams link base");
    url.path_segments_mut().expect("https base").pop_if_empty().extend([rid, server]);
    url.to_string()
}

pub fn quoted_message_id(rid: &str, link: &str) -> Option<String> {
    let id = link.rsplit('/').next().filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))?;
    (permalink(rid, id) == link).then(|| message_id(rid, id))
}

/// The message a reply quotes, from the `[ ](<Teams permalink>) text` the
/// composer sends for a reply: its server id and the reply's own text.
pub fn reply_target<'a>(rid: &str, text: &'a str) -> Option<(String, &'a str)> {
    let rest = text.trim_start().strip_prefix("[ ](")?;
    let end = rest.find(')')?;
    let link = &rest[..end];
    let id = quoted_message_id(rid, link)?;
    Some((split_id(&id)?.1.to_owned(), rest[end + 1..].trim_start()))
}

/// The quote a Teams reply starts with, as Teams' clients write it and as
/// `convert` reads it back: the quoted message's id, author, time and a
/// one-paragraph preview.
pub fn reply_quote(original: &Value, directory: &Directory) -> Option<String> {
    let id = int_of(original, "id")?;
    let mri = mri_of(str_of(original, "from").unwrap_or_default()).to_owned();
    let name = str_of(original, "imdisplayname").map(str::to_owned).unwrap_or_else(|| directory.shown(&mri));
    let preview: String =
        plain_text(str_of(original, "content").unwrap_or_default()).split_whitespace().collect::<Vec<_>>().join(" ");
    let html = |v: &str| v.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    Some(format!(
        r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="{id}"><strong itemprop="mri" itemid="{}">{}</strong><span itemprop="time" itemid="{id}"></span><p itemprop="preview">{}</p></blockquote>"#,
        html(&mri),
        html(&name),
        html(&preview)
    ))
}

/// The `properties.qtdMsgs` row of a reply to `original`, by which Teams'
/// clients go from the quote to the message.
pub fn quoted_row(original: &Value) -> Option<Value> {
    let id = int_of(original, "id")?;
    Some(json!({"messageId": id.to_string(), "sender": mri_of(str_of(original, "from")?), "time": id}))
}

/// A message's HTML as plain words, past the reply it may itself quote.
fn plain_text(html: &str) -> String {
    let own = html.rsplit_once("</blockquote>").map_or(html, |(_, after)| after);
    let mut out = String::with_capacity(own.len());
    let mut in_tag = false;
    for c in own.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode(&out)
}

pub fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// A number Teams sends as a string or a number.
pub fn int_of(v: &Value, key: &str) -> Option<i64> {
    match v.get(key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn instant(v: &Value, key: &str) -> Option<i64> {
    let raw = str_of(v, key)?;
    chrono::DateTime::parse_from_rfc3339(raw).ok().map(|t| t.timestamp_millis())
}

/// The MRI at the end of a `from` contact link, or the MRI itself.
pub fn mri_of(from: &str) -> &str {
    from.rsplit('/').next().unwrap_or(from)
}

/// The conversation a pushed or listed resource belongs to: the resource
/// itself when it is one, else its `/conversations/` or `/threads/` link.
pub fn conversation_of(resource: &Value) -> Option<String> {
    let own = str_of(resource, "id").filter(|id| id.starts_with("19:") || id.starts_with("48:"));
    let link = || str_of(resource, "conversationLink").or_else(|| str_of(resource, "conversationid"));
    let link = own.or_else(link)?;
    let tail = ["/conversations/", "/threads/"].iter().find_map(|part| link.rsplit_once(part)).map(|(_, tail)| tail);
    let conversation = match tail {
        Some(tail) => tail.split([';', '/', '?']).next().unwrap_or(tail),
        None if link.contains("://") => return None,
        None => link.split(';').next().unwrap_or(link),
    };
    let decoded = percent_decoded(conversation);
    if decoded.starts_with("19:teamsstream_notes_") {
        return Some(SELF_CHAT.to_owned());
    }
    (!decoded.is_empty()).then_some(decoded)
}

/// My chat with myself, Teams' "(You)" chat: a `streamofnotes` thread the chat
/// service lists as `48:notes` (its `originalThreadId` a
/// `19:teamsstream_notes_…@thread.v2`, probed 2026-12-19).
pub const SELF_CHAT: &str = "48:notes";

pub fn percent_decoded(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

/// The reply chain root of a channel message (`;messageid=`), when not itself.
fn root_of(resource: &Value, id: &str) -> Option<String> {
    let link = str_of(resource, "conversationLink")?;
    let root = link.split(";messageid=").nth(1)?;
    (root != id && root.bytes().all(|b| b.is_ascii_digit())).then(|| root.to_owned())
}

/// The emotions property, an array or the same array in a JSON string.
fn emotions(raw: &Value) -> Vec<Value> {
    match raw.pointer("/properties/emotions") {
        Some(Value::Array(list)) => list.clone(),
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Teams' reaction ids and their glyphs, named (`launch`) or carrying their
/// code points (`1f389_partypopper`), in the order of Microsoft's reference
/// table, a third column `t` on the ids it lists skin tones for; generated by
/// `scripts/generate-teams-emoticons.mjs`.
const EMOTICONS: &str = include_str!("../data/teams-emoticons.tsv");

/// Teams' classic reactions by the shortcodes the other servers give their glyphs.
const CLASSIC: [(&str, &str); 5] =
    [("like", "+1"), ("heart", "heart"), ("laugh", "laughing"), ("surprised", "open_mouth"), ("angry", "angry")];

fn emoticons() -> impl Iterator<Item = (&'static str, &'static str, bool)> {
    EMOTICONS.lines().filter_map(|line| {
        let mut fields = line.split('\t');
        Some((fields.next()?, fields.next()?, fields.next() == Some("t")))
    })
}

fn emoticon(id: &str) -> Option<String> {
    emoticons().find(|(name, _, _)| *name == id).map(|(_, points, _)| {
        points.split('-').filter_map(|p| u32::from_str_radix(p, 16).ok().and_then(char::from_u32)).collect()
    })
}

/// The glyph of a `<codepoints>_<name>` key's codepoints, `1f62d` or `1f44d-1f3fb`.
fn codepoints(key: &str) -> Option<String> {
    let (points, _) = key.split_once('_')?;
    points
        .split('-')
        .map(|hex| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32))
        .collect::<Option<String>>()
        .filter(|g| !g.is_empty())
}

/// The shortcode a reaction key shows as: a classic key (`like`), a key
/// carrying its codepoints (`1f62d_loudlycrying`) or a Teams emoticon id, by
/// its glyph's standard shortcode, else the glyph itself; else the key's name,
/// a tenant's own emoji (`<name>;0-frc-d4-<hash>`) by the name it was given.
pub fn reaction_code(key: &str) -> String {
    if let Some((name, _)) = key.split_once(';') {
        return name.to_owned();
    }
    if let Some((_, code)) = CLASSIC.iter().find(|(k, _)| *k == key) {
        return (*code).to_owned();
    }
    let (stem, tone) = match key.rsplit_once("-tone") {
        Some((stem, n)) if matches!(n, "1" | "2" | "3" | "4" | "5") => (stem, n.parse::<u32>().ok()),
        _ => (key, None),
    };
    let name = stem.split_once('_').map(|(_, name)| name).filter(|n| !n.is_empty()).unwrap_or(stem);
    let glyph = emoticon(stem).or_else(|| codepoints(stem)).or_else(|| emoticon(name)).map(|glyph| match tone {
        Some(n) => with_tone(&glyph, n),
        None => glyph,
    });
    match glyph {
        Some(glyph) => rv_provider::emoji::shortcode(&glyph).map_or(glyph, str::to_owned),
        None => name.to_owned(),
    }
}

/// A glyph in skin tone 1 to 5: the modifier follows the person, the first
/// emoji of a joined sequence (🧑🏽‍💻), not the sequence.
fn with_tone(glyph: &str, tone: u32) -> String {
    let mut rest = glyph.chars();
    let person = rest.next().into_iter();
    person.chain(char::from_u32(0x1F3FA + tone)).chain(rest.as_str().trim_start_matches('\u{FE0F}').chars()).collect()
}

/// The key a shortcode (or a glyph with none) is sent as: the first id
/// Microsoft's table gives its glyph (`like` before `yes`, `smile` before
/// `50th_smile`), and for a skin tone the first one listed with tones, with a
/// `-tone<n>` suffix (👍🏼 is `yes-tone2`). None for a glyph Teams has no
/// reaction for.
pub fn reaction_key(shortcode: &str) -> Option<String> {
    let code = shortcode.trim_matches(':');
    let glyph = rv_provider::emoji::unicode(code).or_else(|| (!code.is_empty() && !code.is_ascii()).then_some(code))?;
    let bare: Vec<u32> = glyph.chars().map(u32::from).filter(|&c| c != 0xFE0F).collect();
    let (tones, person): (Vec<u32>, Vec<u32>) = bare.iter().partition(|c| (0x1F3FB..=0x1F3FF).contains(*c));
    let (base, tone) = match tones[..] {
        [tone] if !person.is_empty() => (&person, Some(tone - 0x1F3FA)),
        _ => (&bare, None),
    };
    let key = glyph_key(base, tone.is_some())?;
    Some(match tone {
        Some(n) => format!("{key}-tone{n}"),
        None => key.to_owned(),
    })
}

fn glyph_key(points: &[u32], toned: bool) -> Option<&'static str> {
    emoticons().filter(|(_, _, tones)| !toned || *tones).find_map(|(id, hex, _)| {
        let row: Vec<u32> =
            hex.split('-').filter_map(|p| u32::from_str_radix(p, 16).ok()).filter(|&c| c != 0xFE0F).collect();
        (row == points).then_some(id)
    })
}

/// People named by MRI: display names from messages, members and profiles.
#[derive(Default)]
pub struct Directory {
    names: std::sync::Mutex<HashMap<String, String>>,
    calls: std::sync::Mutex<HashMap<String, Call>>,
}

/// A call as its two events tell it, by the `<callId>` both carry.
#[derive(Default, Clone)]
struct Call {
    /// The message that started it.
    start: Option<String>,
    /// Its length, once it is over.
    seconds: Option<String>,
}

impl Directory {
    pub fn remember(&self, mri: &str, name: &str) {
        let name = name.trim();
        let id = name.contains(':') && mri.to_ascii_lowercase().ends_with(&name.to_ascii_lowercase());
        if !mri.is_empty() && !name.is_empty() && !id {
            self.names.lock().unwrap().insert(mri.to_owned(), name.to_owned());
        }
    }

    pub fn name(&self, mri: &str) -> Option<String> {
        self.names.lock().unwrap().get(mri).cloned()
    }

    /// The MRI known under this display name, only when exactly one person
    /// carries it: the desktop opens a card by the shown name, not the MRI.
    pub fn mri_for(&self, name: &str) -> Option<String> {
        let names = self.names.lock().unwrap();
        let mut found = None;
        for (mri, who) in names.iter() {
            if who == name {
                if found.is_some() {
                    return None;
                }
                found = Some(mri.clone());
            }
        }
        found
    }

    /// The name of the person a mention token (`mention_token`) stands for.
    /// `text` as an edit shows it: each mention token spelled `@<name>`, when
    /// that name, sent back, names the same person and nobody else.
    pub fn editable(&self, text: &str) -> String {
        spell_mentions(text, |token| {
            let mri = self.mri_of_token(token)?;
            let name = self.name(&mri)?;
            let back = self.mention_at(&crate::compose::escape(&name)).map(|(found, _, _)| found);
            (back.as_deref() == Some(mri.as_str())).then_some(name)
        })
    }

    /// Learns the people a message mentions, by the names its spans give.
    pub fn learn_mentioned(&self, raw: &Value) {
        for (mri, name) in body(raw).people {
            if !self.known(&mri) {
                self.remember(&mri, &name);
            }
        }
    }

    pub fn by_token(&self, token: &str) -> Option<String> {
        let names = self.names.lock().unwrap();
        names.iter().find(|(mri, _)| mention_token(mri) == Some(token)).map(|(_, name)| name.clone())
    }

    /// The MRI a mention token stands for, among the people known.
    pub fn mri_of_token(&self, token: &str) -> Option<String> {
        let names = self.names.lock().unwrap();
        names.keys().find(|mri| mention_token(mri) == Some(token)).cloned()
    }

    pub(crate) fn mention_at(&self, words: &str) -> Option<(String, String, usize)> {
        let names = self.names.lock().unwrap();
        let mut best = None;
        let mut longest = 0;
        for (mri, name) in names.iter().filter(|(mri, _)| object_id(mri).is_some()) {
            for candidate in [crate::compose::escape(name), mention_token(mri).unwrap_or_default().to_owned()] {
                let Some(tail) = words.strip_prefix(&candidate) else { continue };
                if candidate.is_empty() || tail.starts_with(|c: char| c.is_alphanumeric() || "_-".contains(c)) {
                    continue;
                }
                if candidate.len() > longest {
                    longest = candidate.len();
                    best = Some((mri.clone(), name.clone(), longest));
                } else if candidate.len() == longest && best.as_ref().is_some_and(|(id, _, _)| id != mri) {
                    best = None;
                }
            }
        }
        best
    }

    pub fn known(&self, mri: &str) -> bool {
        self.names.lock().unwrap().contains_key(mri)
    }

    /// An MRI's name, or the MRI when nobody has said it.
    pub fn shown(&self, mri: &str) -> String {
        self.name(mri).unwrap_or_else(|| mri.to_owned())
    }

    /// Learns the calls a page of messages starts and ends: in a chat the end
    /// names its start by the call's id only.
    pub fn learn_calls(&self, raw: &[Value]) {
        for m in raw.iter().filter(|m| str_of(m, "messagetype") == Some("Event/Call") && !deleted(m)) {
            let Some(event) = CallEvent::read(m) else { continue };
            let Some(id) = str_of(m, "id").map(str::to_owned).or_else(|| int_of(m, "id").map(|n| n.to_string())) else {
                continue;
            };
            let Some(call_id) = event.call_id else { continue };
            let mut calls = self.calls.lock().unwrap();
            let call = calls.entry(call_id).or_default();
            match event.seconds {
                Some(seconds) => call.seconds = Some(seconds),
                None => call.start = Some(id),
            }
        }
    }

    /// The id of a call this message ends without telling which message
    /// started it, when none read so far did.
    pub fn startless_call(&self, raw: &Value) -> Option<String> {
        if str_of(raw, "messagetype") != Some("Event/Call") || deleted(raw) {
            return None;
        }
        let event = CallEvent::read(raw).filter(|event| event.seconds.is_some())?;
        let id = str_of(raw, "id").unwrap_or_default();
        let call_id = event.call_id.filter(|_| call_root(raw, id).is_none())?;
        self.call(&call_id).start.is_none().then_some(call_id)
    }

    pub fn call_started(&self, call_id: &str, start: &str) {
        self.calls.lock().unwrap().entry(call_id.to_owned()).or_default().start = Some(start.to_owned());
    }

    fn call(&self, call_id: &str) -> Call {
        self.calls.lock().unwrap().get(call_id).cloned().unwrap_or_default()
    }

    /// Learns the sender's display name from an entry's last message.
    pub fn learn_last(&self, entry: &Value) {
        if let Some(last) = entry.get("lastMessage")
            && let (Some(from), Some(name)) = (str_of(last, "from"), str_of(last, "imDisplayName"))
        {
            self.remember(mri_of(from), name);
        }
    }

    /// Learns the sender's display name from a message.
    pub fn learn(&self, raw: &Value) {
        if let (Some(from), Some(name)) = (str_of(raw, "from"), str_of(raw, "imdisplayname")) {
            self.remember(mri_of(from), name);
        }
    }
}

/// A person a message mentions, from its `properties.mentions`: Teams writes
/// one `<span itemtype=".../Mention" itemid=N>` per word of the name.
#[derive(Debug, Clone, PartialEq)]
pub struct Mentioned {
    pub item: String,
    pub mri: String,
    pub group: Option<Group>,
}

/// A mention of several people at once, which no person's card stands behind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Group {
    /// The whole chat, under the sender's own word ("Tout le monde").
    Everyone,
    /// A team, a channel or a tag, under its name.
    Named,
}

/// Around a group mention's name, `@<mark><name><mark>`: it can hold spaces, and
/// no directory names it back once the message is stored.
pub const GROUP_MARK: char = '\u{2060}';

/// `properties.mentions`, a JSON string or an array of `{itemid, mri, displayName}`.
pub fn mentions_of(raw: &Value) -> Vec<Mentioned> {
    let list = match raw.pointer("/properties/mentions") {
        Some(Value::Array(list)) => list.clone(),
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_default(),
        _ => Vec::new(),
    };
    list.iter()
        .filter_map(|m| {
            let item = str_of(m, "itemid").map(str::to_owned).or_else(|| int_of(m, "itemid").map(|n| n.to_string()))?;
            let group = match str_of(m, "mentionType") {
                Some("everyone") => Some(Group::Everyone),
                Some("team" | "channel" | "tag") => Some(Group::Named),
                _ => None,
            };
            Some(Mentioned { item, mri: str_of(m, "mri")?.to_owned(), group })
        })
        .collect()
}

/// The token a mention is written as, `@<object id>`: one word the renderer
/// reads whole, which `Directory::by_token` names back.
pub fn mention_token(mri: &str) -> Option<&str> {
    let token = mri.rsplit(':').next()?;
    (!token.is_empty() && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(token)
}

/// `text` with each `@<token>` a person stands behind spelled `@<name>`, and
/// each group mention without its marks.
pub fn spell_mentions(text: &str, name: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        if let Some((group, after)) = rest.strip_prefix(GROUP_MARK).and_then(|r| r.split_once(GROUP_MARK)) {
            out.push_str(group);
            rest = after;
            continue;
        }
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).unwrap_or(rest.len());
        match name(&rest[..end]) {
            Some(full) if end > 0 => out.push_str(&full),
            _ => out.push_str(&rest[..end]),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// A reply's quote, `<blockquote itemtype=".../Reply" itemid=<message id>>`
/// holding the author (`<strong itemprop="mri" itemid=<mri>>`), the time
/// (`<span itemprop="time" itemid=<ms>>`) and the text (`<p itemprop="preview">`);
/// or a forwarded message, `<blockquote itemtype=".../Forward">` holding its
/// HTML, the rest in `properties.originalMessageContext`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quoted {
    pub id: Option<String>,
    pub author: Option<String>,
    pub author_mri: Option<String>,
    pub ts: Option<i64>,
    pub text: String,
    /// The conversation a forwarded message comes from.
    pub room: Option<String>,
    pub deleted: bool,
    pub attachments: Vec<Value>,
}

/// What some clients write for an author they do not know.
const NO_NAME: &str = "Display Name";

fn quoted(open: &str, inner: &str) -> Quoted {
    let mut quote = Quoted { id: attribute(open, "itemid").map(str::to_owned), ..Default::default() };
    let mut rest = inner;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|e| start + e) else { break };
        let tag = &rest[start + 1..end];
        rest = &rest[end + 1..];
        let (name, prop) =
            (tag.split_whitespace().next().unwrap_or("").to_ascii_lowercase(), attribute(tag, "itemprop"));
        let close = format!("</{name}");
        let body = rest.to_ascii_lowercase().find(&close).map_or(rest, |c| &rest[..c]);
        match prop {
            Some("mri") => {
                quote.author_mri = attribute(tag, "itemid").map(str::to_owned);
                quote.author = Some(marks::unescape(&html_to_markdown(body))).filter(|n| !n.is_empty() && n != NO_NAME);
            }
            Some("time") => quote.ts = attribute(tag, "itemid").and_then(|t| t.parse().ok()),
            Some("preview") => quote.text = html_to_markdown(body),
            _ => continue,
        }
        rest = &rest[body.len()..];
    }
    quote.attachments = media::attachments(inner);
    quote
}

/// A message's forwarded ones completed by their contexts: `originalMessageContext`
/// for the first, `originalMessageContext1` and on for the next ones.
fn with_contexts(raw: &Value, quotes: &mut [Quoted]) {
    let forwarded = quotes.iter_mut().filter(|quote| quote.room.is_some());
    for (at, quote) in forwarded.enumerate() {
        let key = if at == 0 { "originalMessageContext".to_owned() } else { format!("originalMessageContext{at}") };
        let context = match raw.pointer(&format!("/properties/{key}")) {
            Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
            Some(context) => context.clone(),
            None => continue,
        };
        let id = str_of(&context, "messageId").map(str::to_owned);
        quote.id = id.or_else(|| int_of(&context, "messageId").map(|n| n.to_string()));
        quote.author_mri = str_of(&context, "originalSender").map(|from| mri_of(from).to_owned());
        quote.ts = int_of(&context, "originalSentTime").or_else(|| instant(&context, "originalSentTime"));
        quote.room = Some(str_of(&context, "originalThreadId").unwrap_or_default().to_owned());
        quote.deleted = context.get("isDeleted") == Some(&Value::Bool(true));
        if let Some(title) = str_of(&context, "subject").map(decode).filter(|title| !title.trim().is_empty()) {
            quote.text = format!("**{}**\n\n{}", title.trim(), quote.text).trim_end().to_owned();
        }
        quote.attachments.extend(shared_files(&json_rows(&context, "files")));
        let cards = crate::cards::listed(&json_rows(&context, "cards"), &quote.text);
        quote.attachments.extend(cards);
    }
}

/// The rows of a property Teams writes as a JSON string or as an array.
pub(crate) fn json_rows(properties: &Value, key: &str) -> Vec<Value> {
    match properties.get(key) {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_default(),
        Some(Value::Array(rows)) => rows.clone(),
        _ => Vec::new(),
    }
}

/// Teams' message HTML, as markdown with the replies it quotes set apart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Converted {
    pub text: String,
    pub quotes: Vec<Quoted>,
    /// The people mentioned by token, with the name their spans spelled.
    pub people: Vec<(String, String)>,
}

/// Teams' message HTML to markdown: paragraphs, breaks, emphasis, code, links,
/// lists, quotes, mentions (`@Name`) and emoji (`alt`). Scripts, styles and
/// remote images are dropped; a reply's quote is left out.
pub fn html_to_markdown(html: &str) -> String {
    convert(html, &[]).text
}

/// `html_to_markdown`, with the replies quoted apart and the mentions whose
/// person `mentions` names as `@<token>`; the words of one person's name,
/// one span each, make one mention.
pub fn convert(html: &str, mentions: &[Mentioned]) -> Converted {
    convert_with_replies(html, mentions, |_| {})
}

/// What `convert` has written and where it stands.
#[derive(Default)]
struct Writer {
    out: String,
    /// Where the current line's list or heading marker ends.
    line: usize,
    lists: Vec<Option<u32>>,
    link: Option<String>,
    link_start: usize,
    pre: bool,
    spans: Vec<Option<(usize, Option<Mentioned>)>>,
    last_mention: Option<Mark>,
    /// The paragraph holds a non-breaking space, which gives it a line's height.
    spaced: bool,
    table: Option<Table>,
    heading: usize,
}

impl Writer {
    fn fresh(&self) -> bool {
        self.out.is_empty() || marks::fresh_line(&self.out, self.line)
    }

    /// Ends the line, when something is written on it.
    fn new_line(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    /// Starts a block on a line of its own.
    fn block(&mut self) {
        if !self.fresh() {
            self.out.push('\n');
        }
    }

    fn mark(&mut self, kind: usize, closing: bool) {
        if !self.pre {
            self.out.push(marks::mark(kind, closing));
        }
    }

    fn fence(&mut self) {
        self.out.push_str(&format!("\n{}\n", marks::FENCE));
    }

    /// Drops what was written past `len`.
    fn cut(&mut self, len: usize) {
        self.out.truncate(len);
        self.link_start = self.link_start.min(len);
        self.line = self.line.min(len);
        for (at, _) in self.spans.iter_mut().flatten() {
            *at = (*at).min(len);
        }
        if self.last_mention.as_ref().is_some_and(|(_, end, _, _)| *end > len) {
            self.last_mention = None;
        }
    }

    /// Text between tags. Outside a code block, HTML whitespace collapses: the
    /// source's line breaks and indentation are layout, not text, and none
    /// starts a line but an indentation of non-breaking spaces.
    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.pre {
            self.out.push_str(&marks::verbatim(&decode(text)));
            return;
        }
        let decoded = decode_with(text, '\u{A0}');
        let words: Vec<&str> = decoded.split(char::is_whitespace).filter(|w| !w.is_empty()).collect();
        let line_start = self.fresh();
        if words.is_empty() {
            self.spaced |= decoded.contains('\u{A0}');
        }
        if line_start {
            let indent = decoded.chars().take_while(|c| c.is_whitespace()).filter(|c| *c == '\u{A0}').count();
            if indent > 1 && !words.is_empty() && self.table.is_none() {
                self.out.push_str(&"\u{A0}".repeat(indent));
            }
        } else if decoded.starts_with(char::is_whitespace) && !self.shows_space()
            || self.last_mention.as_ref().is_some_and(|(_, end, _, _)| *end == self.out.len())
                && decoded.starts_with(|c: char| c.is_alphanumeric() || "_-".contains(c))
        {
            self.out.push(' ');
        }
        self.out.push_str(&marks::guard(&words.join(" ")));
        if !words.is_empty() && decoded.ends_with(char::is_whitespace) {
            self.out.push(' ');
        }
    }

    fn shows_space(&self) -> bool {
        marks::last_shown(&self.out).is_none_or(char::is_whitespace)
    }

    /// The end of a paragraph: one of a non-breaking space alone is a blank line.
    fn end_paragraph(&mut self) {
        if std::mem::take(&mut self.spaced) && self.fresh() && self.table.is_none() {
            self.new_line();
            self.out.push(marks::BLANK);
        }
    }

    /// A table's tags; true when nothing else reads this one.
    fn table_tag(&mut self, name: &str, closing: bool) -> bool {
        let Some(table) = self.table.as_mut() else {
            if name == "table" && !closing {
                self.table = Some(Table { start: self.out.len(), ..Table::default() });
            }
            return false;
        };
        match (name, closing) {
            ("table", false) => table.depth += 1,
            ("table", true) if table.depth > 0 => table.depth -= 1,
            ("table", true) => {
                self.end_table();
                return true;
            }
            ("td" | "th" | "tr", _) if table.depth > 0 => self.out.push(' '),
            _ if table.depth > 0 => {}
            ("tr", _) => table.end_row(&self.out),
            ("td" | "th", false) => {
                table.end_cell(&self.out);
                table.cell = Some(self.out.len());
            }
            ("td" | "th", true) => table.end_cell(&self.out),
            _ => {}
        }
        false
    }

    fn end_table(&mut self) {
        if let Some(table) = self.table.take() {
            let start = table.start;
            let rendered = table.finish(&self.out);
            self.cut(start);
            self.out.push_str(&rendered);
        }
    }

    fn end_link(&mut self) {
        let Some(href) = self.link.take() else { return };
        let start = self.link_start;
        let label = self.out[start..].replace(['\n', marks::BLANK], " ");
        let words = marks::plain(&label);
        let words = words.trim();
        self.cut(start);
        if words.is_empty() || words == href {
            self.out.push_str(&link_target(&href));
        } else {
            let label = if balanced(words, '[', ']') { label } else { label.replace('[', "(").replace(']', ")") };
            self.out.push_str(&format!("[{}]({})", label.trim(), link_target(&href)));
        }
    }

    fn end_mention(&mut self, at: usize, who: Option<Mentioned>, people: &mut Vec<(String, String)>) {
        let word = marks::plain(&self.out[at..]).trim().to_owned();
        self.cut(at);
        let (mri, group) = who.map(|m| (m.mri, m.group)).unwrap_or_default();
        let token = mention_token(&mri).filter(|_| group.is_none());
        let joined = match self.last_mention.clone() {
            Some((from, end, who, name)) if who == mri && marks::plain(&self.out[end..]).trim().is_empty() => {
                self.cut(from);
                if token.is_some() {
                    people.pop();
                }
                format!("{name} {word}")
            }
            _ => word,
        };
        if marks::last_shown(&self.out).is_some_and(|c| c.is_alphanumeric() || "._-".contains(c)) {
            self.out.push(' ');
        }
        let from = self.out.len();
        match (token, group) {
            (Some(token), _) => {
                self.out.push_str(&format!("@{token}"));
                people.push((mri.clone(), joined.clone()));
            }
            (None, Some(group)) => {
                let name = if group == Group::Everyone { EVERYONE } else { &joined };
                self.out.push_str(&format!("@{GROUP_MARK}{}{GROUP_MARK}", marks::guard(name)));
            }
            (None, None) => self.out.push_str(&format!("@{}", marks::guard(&joined))),
        }
        self.last_mention = Some((from, self.out.len(), mri, joined));
    }
}

fn balanced(text: &str, open: char, close: char) -> bool {
    let mut depth = 0i32;
    text.chars().all(|c| {
        depth += i32::from(c == open) - i32::from(c == close);
        depth >= 0
    }) && depth == 0
}

/// A link's address as a markdown link holds it: no space, and parentheses in
/// pairs only.
fn link_target(href: &str) -> String {
    let href = href.split_whitespace().collect::<Vec<_>>().join("%20");
    if balanced(&href, '(', ')') { href } else { href.replace('(', "%28").replace(')', "%29") }
}

fn convert_with_replies<'a>(
    html: &'a str,
    mentions: &[Mentioned],
    mut reply: impl FnMut(Option<&'a str>),
) -> Converted {
    let mut w = Writer::default();
    let mut quotes = Vec::new();
    let mut people: Vec<(String, String)> = Vec::new();
    let mut rest = html;
    let mut drawn = true;
    while let Some(start) = rest.find('<') {
        w.text(&rest[..start]);
        rest = &rest[start..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        let Some(end) = tag_end(rest) else {
            rest = "";
            break;
        };
        let element = rest;
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let closing = tag.starts_with('/');
        let name = tag_name(tag);
        if w.table_tag(&name, closing) {
            continue;
        }
        match (name.as_str(), closing) {
            ("script" | "style" | "video" | "audio", false) => {
                let lower = rest.to_ascii_lowercase();
                rest = lower.find(&format!("</{name}")).map_or("", |close| &rest[close..]);
            }
            ("br", _) => w.out.push('\n'),
            ("hr", _) if w.table.is_none() => {
                w.block();
                w.out.push_str("---\n");
            }
            ("p" | "div", false) if !w.pre => {
                w.end_paragraph();
                w.block();
                w.spaced = false;
                drawn = !is_item(tag, "CodeBlockEditor");
            }
            ("p", true) => {
                if drawn {
                    w.end_paragraph();
                }
                (w.spaced, drawn) = (false, true);
                w.out.push('\n');
            }
            ("div", true) => {
                w.end_paragraph();
                if w.pre || !w.fresh() || w.out.ends_with(marks::BLANK) {
                    w.out.push('\n');
                }
            }
            ("b" | "strong", _) => w.mark(marks::BOLD, closing),
            ("i" | "em", _) => w.mark(marks::ITALIC, closing),
            ("s" | "strike" | "del", _) => w.mark(marks::STRIKE, closing),
            ("code", _) => w.mark(marks::CODE, closing),
            ("pre" | "codeblock", false) if !w.pre => {
                w.fence();
                w.pre = true;
                rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest);
            }
            ("pre" | "codeblock", true) if w.pre => {
                w.pre = false;
                let code = w.out.trim_end_matches(['\r', '\n']).len();
                if w.out[..code].ends_with(marks::FENCE) {
                    w.out.push(marks::FENCE);
                    w.out.push('\n');
                } else {
                    w.out.truncate(code);
                    w.fence();
                }
            }
            ("blockquote", false) if is_item(tag, "Reply") => {
                let close = rest.to_ascii_lowercase().find("</blockquote").unwrap_or(rest.len());
                quotes.push(quoted(tag, &rest[..close]));
                rest = &rest[close..];
                let end = rest.find('>');
                rest = end.map_or("", |end| &rest[end + 1..]);
                reply(end.map(|_| &element[..element.len() - rest.len()]));
            }
            ("blockquote", false) if is_item(tag, "Forward") => {
                let Some(open) = next_tag(element, 0) else { continue };
                let (inside, end) = element_end(element, &open);
                let inside = &element[open.end..inside];
                quotes.push(Quoted {
                    room: Some(String::new()),
                    text: html_to_markdown(inside),
                    attachments: media::attachments(inside),
                    ..Default::default()
                });
                rest = &element[end..];
            }
            ("blockquote", _) if w.table.is_some() => w.out.push(' '),
            ("blockquote", false) => {
                w.out.push('\n');
                w.out.push(marks::QUOTE_ON);
            }
            ("blockquote", true) => {
                w.new_line();
                w.out.push(marks::QUOTE_OFF);
                w.out.push('\n');
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", _) if w.table.is_some() => w.out.push(' '),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                w.new_line();
                w.heading = w.out.len();
                w.out.push_str(&"#".repeat(usize::from(name.as_bytes()[1] - b'0')));
                w.out.push(' ');
                w.line = w.out.len();
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                if w.out.get(w.line..).is_some_and(|line| marks::plain(line).trim().is_empty()) {
                    w.cut(w.heading);
                }
                w.out.push('\n');
            }
            ("ul" | "ol", false) => {
                if w.lists.is_empty() && !w.out.is_empty() {
                    w.out.push('\n');
                }
                let first = attribute(tag, "start").and_then(|n| n.trim().parse::<u32>().ok()).unwrap_or(1);
                w.lists.push((name == "ol").then_some(first));
            }
            ("ul" | "ol", true) => {
                w.lists.pop();
                w.out.push_str(if w.lists.is_empty() { "\n\n" } else { "\n" });
            }
            ("li", false) => {
                w.new_line();
                w.out.push_str(&"  ".repeat(w.lists.len().saturating_sub(1)));
                match w.lists.last_mut() {
                    Some(Some(n)) => {
                        w.out.push_str(&format!("{n}. "));
                        *n += 1;
                    }
                    _ => w.out.push_str("- "),
                }
                w.line = w.out.len();
            }
            ("a", false) => {
                let href = attribute(tag, "href").map(decode);
                if href.as_deref().is_some_and(|href| object_view(href).is_some())
                    && let Some(open) = next_tag(element, 0)
                {
                    rest = &element[element_end(element, &open).1..];
                    continue;
                }
                w.link = href.filter(|h| h.starts_with("https://") || h.starts_with("http://"));
                w.link_start = w.out.len();
            }
            ("a", true) => w.end_link(),
            ("span", false) => {
                let mention = is_item(tag, "Mention").then(|| {
                    let item = attribute(tag, "itemid");
                    (w.out.len(), mentions.iter().find(|m| Some(m.item.as_str()) == item).cloned())
                });
                w.spans.push(mention);
            }
            ("span", true) => {
                if let Some(Some((at, who))) = w.spans.pop() {
                    w.end_mention(at, who, &mut people);
                }
            }
            ("img" | "customemoji", false) => {
                let Some(alt) = attribute(tag, "alt").map(decode) else { continue };
                if name == "customemoji" || is_item(tag, "CustomEmoji") {
                    w.out.push_str(&format!(":{}:", alt.trim_matches(':')));
                } else if is_item(tag, "Emoji") || is_item(tag, "EmojiAsImage") {
                    w.out.push_str(&marks::guard(&alt));
                }
            }
            _ => {}
        }
    }
    w.text(rest);
    w.end_table();
    Converted { text: marks::settle(&w.out), quotes, people }
}

type Mark = (usize, usize, String, String);

/// An HTML table being read: its rows so far, the row and cell open, and the
/// tables nested in it, whose cells stay text of the enclosing cell.
#[derive(Default)]
struct Table {
    start: usize,
    rows: Vec<Vec<String>>,
    row: Option<Vec<String>>,
    cell: Option<usize>,
    depth: usize,
}

impl Table {
    fn end_cell(&mut self, out: &str) {
        if let Some(at) = self.cell.take() {
            let text = out[at..].replace(marks::FENCE, "").split_whitespace().collect::<Vec<_>>().join(" ");
            self.row.get_or_insert_with(Vec::new).push(text.replace('|', "\\|"));
        }
    }

    fn end_row(&mut self, out: &str) {
        self.end_cell(out);
        if let Some(row) = self.row.take().filter(|r| !r.is_empty()) {
            self.rows.push(row);
        }
    }

    /// The table as a GFM pipe table, its first row the header.
    fn finish(mut self, out: &str) -> String {
        self.end_row(out);
        let width = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return String::new();
        }
        let line = |cells: &[String]| {
            let padded = (0..width).map(|i| cells.get(i).map_or("", String::as_str));
            format!("| {} |\n", padded.collect::<Vec<_>>().join(" | "))
        };
        let mut md = String::from("\n\n");
        for (i, row) in self.rows.iter().enumerate() {
            md.push_str(&line(row));
            if i == 0 {
                md.push_str(&format!("|{}\n", " --- |".repeat(width)));
            }
        }
        md.push('\n');
        md
    }
}

/// A message's text: HTML for `RichText/Html`, plain otherwise, under the
/// post's subject in bold when it has one.
pub fn body_text(raw: &Value) -> String {
    body(raw).text
}

pub(crate) fn is_html(raw: &Value) -> bool {
    str_of(raw, "messagetype").is_some_and(|t| t.starts_with("RichText") || matches!(t, "Collaborate" | "Embed"))
        || str_of(raw, "contenttype").is_some_and(|t| t.eq_ignore_ascii_case("html"))
}

pub(crate) fn reply_html(raw: &Value) -> Option<String> {
    let content = raw.get("content")?.as_str().unwrap_or_default();
    let mut replies = Vec::new();
    if is_html(raw) && content.contains("/Reply") {
        convert_with_replies(content, &[], |block| replies.push(block));
    }
    replies.into_iter().collect()
}

/// `body_text` with the replies the message quotes and the people it mentions.
pub fn body(raw: &Value) -> Converted {
    let content = str_of(raw, "content").unwrap_or_default();
    let mut converted = if is_html(raw) {
        convert(content, &mentions_of(raw))
    } else {
        Converted { text: decode(content).trim().to_owned(), ..Default::default() }
    };
    with_contexts(raw, &mut converted.quotes);
    converted.text = match subject(raw) {
        Some(title) if converted.text.is_empty() => format!("**{title}**"),
        Some(title) => format!("**{title}**\n\n{}", converted.text),
        None => converted.text,
    };
    converted
}

/// A reply's quote, or a forwarded message, as the quote attachment the
/// timeline renders, with its link where this conversation holds it.
fn quote_attachment(conversation: &str, quote: &Quoted, directory: &Directory) -> Value {
    let author = quote.author_mri.as_deref().and_then(|mri| directory.name(mri)).or_else(|| quote.author.clone());
    let here = quote.room.as_deref().is_none_or(|room| room == conversation);
    let link = quote.id.as_deref().filter(|_| here).map_or_else(String::new, |id| permalink(conversation, id));
    let mut out = json!({"text": quote.text, "message_link": link});
    if quote.deleted && quote.text.is_empty() {
        out["native_unavailable"] = json!(true);
    }
    if !quote.attachments.is_empty() {
        out["attachments"] = json!(quote.attachments);
    }
    if let Some(author) = author {
        out["author_name"] = json!(author);
    }
    if let Some(ts) = quote.ts {
        out["ts"] = json!(ts);
    }
    out
}

pub fn post_draft(title: &str, body: &str) -> String {
    format!("\u{2063}**{}**\n\n{body}", title.trim().replace(['\r', '\n'], " "))
}

pub fn post_parts(text: &str) -> Option<(&str, &str)> {
    let line = text.strip_prefix('\u{2063}').unwrap_or(text).strip_prefix("**")?;
    let (title, body) = line.split_once("\n\n").unwrap_or((line, ""));
    let title = title.strip_suffix("**")?;
    (!title.contains(['\r', '\n'])).then_some((title, body))
}

pub fn outgoing_post<'a>(rid: &str, root: Option<&str>, text: &'a str) -> (Option<&'a str>, &'a str) {
    if root.is_none()
        && is_channel(rid)
        && text.starts_with('\u{2063}')
        && let Some((title, body)) = post_parts(text)
    {
        return (Some(title), body);
    }
    (None, text)
}

/// An edited text without the subject `body_text` put in front of it: the
/// subject stays the message's own property.
pub fn without_subject(raw: &Value, text: &str) -> String {
    let Some(title) = subject(raw) else { return text.to_owned() };
    text.strip_prefix(&format!("**{title}**")).map_or(text, |rest| rest.trim_start_matches('\n')).to_owned()
}

/// A channel post's subject, the title Teams shows above it: the chat
/// service's `properties.subject`, or `subject` where the aggregator or a
/// rebuilt entry carries it.
pub fn subject(raw: &Value) -> Option<String> {
    let title = raw.pointer("/properties/subject").and_then(Value::as_str).or_else(|| str_of(raw, "subject"))?;
    let title = decode(title).trim().to_owned();
    (!title.is_empty()).then_some(title)
}

pub fn deleted(raw: &Value) -> bool {
    int_of(raw.get("properties").unwrap_or(&Value::Null), "deletetime").is_some_and(|t| t > 0)
}

fn tag_value<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    let end = xml[start..].find(&format!("</{tag}>"))?;
    Some(&xml[start..start + end])
}

/// Who a message is from. A thread event (`ThreadActivity/*`) comes from the
/// conversation itself: its `<initiator>` is the person, and a conversation id
/// never stands for one.
fn actor(raw: &Value) -> String {
    let from = str_of(raw, "from").map(mri_of).unwrap_or_default();
    let event = str_of(raw, "messagetype").is_some_and(|k| k.starts_with("ThreadActivity/"));
    let content = str_of(raw, "content").unwrap_or_default();
    let initiator = match event.then(|| Joined::read(content)).flatten() {
        Some(joined) => Some(joined.initiator),
        None if event => tag_value(content, "initiator").map(|m| m.trim().to_owned()),
        None => kinds::recorder(raw),
    };
    match initiator.filter(|m| !m.is_empty()) {
        Some(person) => person,
        None if from.starts_with("19:") => String::new(),
        None => from.to_owned(),
    }
}

/// The name of a thread event's unknown actor.
const SOMEONE: &str = "Someone";

/// Whether a conversation is a team's channel, not a chat.
pub fn is_channel(rid: &str) -> bool {
    rid.ends_with("@thread.tacv2") || rid.ends_with("@thread.skype")
}

/// The word a mention of the whole chat is typed as. Teams sends such a
/// mention as `mentionType: "everyone"` with the chat's id as its MRI.
pub const EVERYONE: &str = "Everyone";

/// A chat between two people.
pub(crate) fn one_on_one(rid: &str) -> bool {
    rid.ends_with("@unq.gbl.spaces")
}

/// A chat of several people, where Teams offers to mention everyone.
pub fn everyone_room(rid: &str) -> bool {
    rid.starts_with("19:") && rid.ends_with("@thread.v2")
}

/// Every value of a tag repeated in a thread event (`<target>` once per person).
fn tag_values<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        out.push(after[..end].trim());
        rest = &after[end + close.len()..];
    }
    out
}

/// Someone joining or leaving a meeting's chat (`ThreadActivity/MemberJoined`
/// and `MemberLeft`), whose content is JSON: `{initiator, members: [{id, friendlyname}]}`.
struct Joined {
    initiator: String,
    members: Vec<(String, Option<String>)>,
}

impl Joined {
    fn read(content: &str) -> Option<Joined> {
        let event: Value = serde_json::from_str(content.trim()).ok()?;
        let members: Vec<_> = event
            .get("members")?
            .as_array()?
            .iter()
            .filter_map(|m| Some((mri_of(str_of(m, "id")?).to_owned(), str_of(m, "friendlyname").map(str::to_owned))))
            .collect();
        let initiator = str_of(&event, "initiator").map(mri_of).filter(|m| !m.is_empty()).map(str::to_owned);
        Some(Joined {
            initiator: initiator.unwrap_or_else(|| members.first().map_or(String::new(), |m| m.0.clone())),
            members,
        })
    }
}

fn joined(rid: &str, content: &str, added: bool, directory: &Directory) -> Option<(&'static str, Option<String>)> {
    let event = Joined::read(content)?;
    for (mri, name) in &event.members {
        if let Some(name) = name.as_deref().filter(|_| !directory.known(mri)) {
            directory.remember(mri, name);
        }
    }
    let targets: Vec<&str> = event.members.iter().map(|(mri, _)| mri.as_str()).collect();
    if !is_channel(rid) && !one_on_one(rid) && targets.iter().all(|t| t.eq_ignore_ascii_case(&event.initiator)) {
        return (!targets.is_empty()).then_some((if added { CHAT_JOINED } else { CHAT_LEFT }, None));
    }
    members_changed(rid, &event.initiator, targets, added, directory)
}

/// People invited who join once they accept; nobody named, nothing shown, as
/// in Teams.
fn invited(content: &str) -> Option<(&'static str, Option<String>)> {
    let names = tag_value(content, "friendlynames").map(decode).unwrap_or_default();
    let names: Vec<&str> = names.split(',').map(str::trim).filter(|name| !name.is_empty()).collect();
    (!names.is_empty()).then(|| (CHAT_INVITED, Some(names.join(", "))))
}

/// A membership event: a channel's wording, or a chat's. In a chat, people
/// adding themselves (a chat being created) and a one-to-one's members are
/// not shown, as in Teams.
fn membership(rid: &str, content: &str, added: bool, directory: &Directory) -> Option<(&'static str, Option<String>)> {
    let initiator = tag_value(content, "initiator").map(str::trim).unwrap_or_default();
    let mut targets = tag_values(content, "target");
    if targets.is_empty() {
        targets = tag_values(content, "id");
    }
    members_changed(rid, initiator, targets, added, directory)
}

fn members_changed(
    rid: &str,
    initiator: &str,
    mut targets: Vec<&str>,
    added: bool,
    directory: &Directory,
) -> Option<(&'static str, Option<String>)> {
    if !is_channel(rid) {
        targets.retain(|t| !t.eq_ignore_ascii_case(initiator));
        if one_on_one(rid) || targets.is_empty() {
            return None;
        }
    } else if !targets.is_empty() && targets.iter().all(|t| t.eq_ignore_ascii_case(initiator)) {
        return Some((if added { "uj" } else { "ul" }, None));
    }
    let names =
        (!targets.is_empty()).then(|| targets.iter().map(|m| directory.shown(m)).collect::<Vec<_>>().join(", "));
    let kind = match (is_channel(rid), added) {
        (true, true) => "au",
        (true, false) => "ru",
        (false, true) => CHAT_ADDED,
        (false, false) => CHAT_REMOVED,
    };
    Some((kind, names))
}

/// Someone added to, or removed from, a chat (not a channel).
pub const CHAT_ADDED: &str = "rv-chat-added";
pub const CHAT_REMOVED: &str = "rv-chat-removed";
/// Someone joining, or leaving, a meeting's chat by themselves.
const CHAT_JOINED: &str = "rv-chat-joined";
const CHAT_LEFT: &str = "rv-chat-left";
const CHAT_INVITED: &str = "rv-chat-invited";

/// The file types Teams blocks by default ("Weaponizable file protection in
/// Microsoft Teams", learn.microsoft.com, 2026-12-03). A tenant may turn it
/// off or keep its own list, which the chat service does not tell.
const BLOCKED_EXTENSIONS: [&str; 53] = [
    "ace", "ani", "apk", "app", "appx", "arj", "bat", "cab", "cmd", "com", "deb", "dex", "dll", "docm", "elf", "exe",
    "hta", "img", "iso", "jar", "jnlp", "kext", "lha", "lib", "library", "lnk", "lzh", "macho", "msc", "msi", "msix",
    "msp", "mst", "pif", "ppa", "ppam", "reg", "rev", "scf", "scr", "sct", "sys", "uif", "vb", "vbe", "vbs", "vxd",
    "wsc", "wsf", "wsh", "xll", "xz", "z",
];

/// The extension of a file name Teams would block, lower-cased.
pub fn blocked_extension(name: &str) -> Option<String> {
    let (_, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    BLOCKED_EXTENSIONS.contains(&extension.as_str()).then_some(extension)
}

/// A message Teams blocked carries `properties.policyViolation`: an object, or
/// its JSON as a string.
fn policy_violation(raw: &Value) -> Option<Value> {
    let found = raw.pointer("/properties/policyViolation")?;
    let violation = match found {
        Value::String(text) => serde_json::from_str(text).ok()?,
        other => other.clone(),
    };
    violation.is_object().then_some(violation)
}

/// A message Teams blocked, as the event that says so: `rv-blocked-file` for
/// a file of a type the tenant does not permit (`violationType` `wft`), its
/// content emptied and the file named only by `properties.atp`'s `URL`, else
/// `rv-blocked` for any other policy (probed 2026-12-19).
fn blocked(raw: &Value) -> Option<(&'static str, Option<String>)> {
    let violation = policy_violation(raw)?;
    let props = raw.get("properties").unwrap_or(&Value::Null);
    let mut names: Vec<String> = json_rows(props, "files")
        .iter()
        .filter_map(|f| str_of(f, "fileName").or_else(|| str_of(f, "title")).map(str::to_owned))
        .collect();
    if names.is_empty() {
        names = json_rows(props, "atp")
            .iter()
            .filter_map(|a| str_of(a, "URL"))
            .filter_map(|url| url.split(['?', '#']).next()?.rsplit('/').next().map(percent_decoded))
            .filter(|name| !name.is_empty())
            .collect();
    }
    let kind = if str_of(&violation, "violationType") == Some("wft") { "rv-blocked-file" } else { "rv-blocked" };
    Some((kind, (!names.is_empty()).then(|| names.join(", "))))
}

fn system(rid: &str, raw: &Value, directory: &Directory) -> Option<(&'static str, Option<String>)> {
    let kind = str_of(raw, "messagetype")?.strip_prefix("ThreadActivity/")?;
    let content = str_of(raw, "content").unwrap_or_default();
    match kind {
        "AddMember" => membership(rid, content, true, directory),
        "DeleteMember" => membership(rid, content, false, directory),
        "MemberJoined" => joined(rid, content, true, directory),
        "MemberLeft" => joined(rid, content, false, directory),
        "ConsentInvites" => invited(content),
        "PictureUpdate" => Some(("room_changed_avatar", None)),
        "TopicUpdate" => Some(("room_changed_topic", tag_value(content, "value").map(decode))),
        "FileAdd" if tag_value(content, "subtype").is_some_and(|s| s.eq_ignore_ascii_case("loopthread")) => {
            Some((crate::notes::CREATED, tag_value(content, "uri").map(decode)))
        }
        _ => None,
    }
}

/// A call event's card: the message it is drawn as, its kind (`videoconf`
/// running, `videoconf-ended` over), the length in seconds for one over, and
/// the call id a running card joins with.
struct CallCard {
    server: String,
    ts: Option<i64>,
    kind: &'static str,
    seconds: String,
    call_id: Option<String>,
}

/// What a call event (`Event/Call`) tells: the call, and its length in seconds
/// (empty when untold) once it is over.
struct CallEvent {
    call_id: Option<String>,
    seconds: Option<String>,
}

impl CallEvent {
    fn read(raw: &Value) -> Option<CallEvent> {
        let content = str_of(raw, "content").unwrap_or_default();
        let event = tag_value(content, "callEventType").unwrap_or_else(|| {
            let list = crate::html::tags(content).find(|tag| tag.name == "partlist" && !tag.closing);
            match list.and_then(|tag| attribute(tag.text, "type")).unwrap_or_default().to_ascii_lowercase().as_str() {
                "started" => "callStarted",
                "ended" | "missed" => "callEnded",
                _ => "",
            }
        });
        let ended = content.contains("<ended/>") || event.eq_ignore_ascii_case("callEnded");
        if !ended && !event.eq_ignore_ascii_case("callStarted") {
            return None;
        }
        let longest = content
            .split("<duration>")
            .skip(1)
            .filter_map(|rest| rest.split("</duration>").next()?.trim().parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map(|seconds| seconds as u64)
            .max();
        Some(CallEvent {
            call_id: tag_value(content, "callId").map(|id| id.trim().to_owned()).filter(|id| !id.is_empty()),
            seconds: ended.then(|| longest.map(|s| s.to_string()).unwrap_or_default()),
        })
    }
}

/// The message a channel call's end replies to: its start.
fn call_root(raw: &Value, id: &str) -> Option<String> {
    root_of(raw, id).or_else(|| {
        str_of(raw, "parentMessageId")
            .map(str::to_owned)
            .or_else(|| int_of(raw, "parentMessageId").map(|n| n.to_string()))
            .filter(|p| p != id && p.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// A Teams call (`Event/Call`) as the call message kChat's and Slack's calls
/// also become. Its start (`callStarted`) is a running call whose call id is
/// its own message id: Join opens it in Teams' web app, a channel's straight
/// in the call (`meetup_link`), a chat's on the conversation. Its end
/// is a separate event carrying each participant's `<duration>`, in a channel a
/// reply on the start, in a chat tied to it by the `<callId>` both carry: it is
/// drawn in the start's place (the start's
/// id and time, a Teams message id being its arrival time), and being newer it
/// replaces the running card whichever arrives first. Read from a live
/// channel call on 2026-10-23; the start's content is never rewritten.
fn call_card(conversation: &str, raw: &Value, id: &str, directory: &Directory) -> Option<CallCard> {
    let event = CallEvent::read(raw)?;
    let known = event.call_id.as_deref().map(|call| directory.call(call)).unwrap_or_default();
    let Some(seconds) = event.seconds else {
        let over = known.seconds.is_some();
        return Some(CallCard {
            server: id.to_owned(),
            ts: None,
            kind: if over { "videoconf-ended" } else { "videoconf" },
            seconds: known.seconds.unwrap_or_default(),
            call_id: (!over).then(|| message_id(conversation, id)),
        });
    };
    let start = call_root(raw, id).or(known.start);
    Some(CallCard {
        ts: start.as_deref().and_then(|s| s.parse().ok()),
        server: start.unwrap_or_else(|| id.to_owned()),
        kind: "videoconf-ended",
        seconds,
        call_id: None,
    })
}

fn call_message(conversation: &str, raw: &Value, id: &str, directory: &Directory) -> Option<Message> {
    directory.learn_calls(std::slice::from_ref(raw));
    let card = call_card(conversation, raw, id, directory)?;
    directory.learn(raw);
    let at = instant(raw, "originalarrivaltime").or_else(|| instant(raw, "composetime")).or_else(|| id.parse().ok())?;
    let author = str_of(raw, "from").map(mri_of).unwrap_or_default().to_owned();
    let thread_id = match card.kind {
        "videoconf" => root_of(raw, id).map(|root| message_id(conversation, &root)),
        _ => None,
    };
    Some(Message {
        id: message_id(conversation, &card.server),
        rid: conversation.to_owned(),
        text: Some(card.seconds),
        ts: card.ts.unwrap_or(at),
        author_name: Some(directory.shown(&author)),
        author_id: author,
        system_type: Some(card.kind.to_owned()),
        thread_id,
        call_id: card.call_id,
        updated_at: at.max(int_of(raw, "version").unwrap_or(0)),
        ..Default::default()
    })
}

/// A channel's page in Teams' web app, where its running call shows a Join.
pub fn channel_link(channel: &str, name: &str, group: &str, tenant: &str) -> String {
    let mut url = url::Url::parse("https://teams.microsoft.com/l/channel/").expect("Teams link base");
    url.path_segments_mut().expect("https base").pop_if_empty().extend([channel, name]);
    url.query_pairs_mut().append_pair("groupId", group).append_pair("tenantId", tenant);
    url.to_string()
}

/// A channel call's join page in Teams' web app: the thread, the call's start
/// message and its organizer, the starter (read from the web app's own call
/// metadata, 2026-10-23).
pub fn meetup_link(thread: &str, message: &str, tenant: &str, organizer: &str) -> String {
    let thread = thread.replace(':', "%3a").replace('@', "%40");
    let mut url = url::Url::parse(&format!("https://teams.microsoft.com/l/meetup-join/{thread}/{message}"))
        .expect("Teams link base");
    let context = format!("{{\"Tid\":{},\"Oid\":{}}}", Value::from(tenant), Value::from(organizer));
    url.query_pairs_mut().append_pair("context", &context);
    url.to_string()
}

/// The AAD object id of an `8:orgid:` MRI.
pub fn object_id(mri: &str) -> Option<&str> {
    mri.strip_prefix("8:orgid:").filter(|oid| !oid.is_empty())
}

/// The people a chat's call rings: its members but me and the bots.
pub fn call_people(me: &str, chat: &Value) -> Vec<String> {
    chat.get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| str_of(m, "mri"))
        .filter(|m| !m.eq_ignore_ascii_case(me) && object_id(m).is_some())
        .map(str::to_owned)
        .collect()
}

/// Whether a call link starts a call (`call_link`), rather than joins one.
pub fn is_call_start(link: &str) -> bool {
    link.starts_with("https://teams.microsoft.com/l/call/")
}

/// A chat Teams marks hidden, listed again: someone opened it here.
pub fn reveal(chat: &mut Value) {
    if let Some(chat) = chat.as_object_mut() {
        chat.remove("hidden");
        chat.remove("isConversationDeleted");
        HIDE_TIMES.iter().for_each(|key| _ = chat.remove(*key));
    }
}

/// The call window profile of a Teams account (its MRI), a folder name.
pub fn call_profile(account: &str) -> String {
    let id: String = account
        .rsplit(':')
        .next()
        .unwrap_or(account)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    format!("call-window-teams-{id}")
}

/// Teams' link that starts a call with these people (their sign-in names),
/// the Microsoft sign-in pre-filled with mine when the window has to pass it.
pub fn call_link(users: &[String], hint: Option<&str>) -> Option<String> {
    if users.is_empty() {
        return None;
    }
    let mut url = url::Url::parse("https://teams.microsoft.com/l/call/0/0").expect("Teams link base");
    url.query_pairs_mut().append_pair("users", &users.join(","));
    if let Some(hint) = hint.filter(|h| h.contains('@')) {
        url.query_pairs_mut().append_pair("login_hint", hint);
    }
    Some(url.to_string())
}

/// A chat's page in Teams' web app, where its running call shows a Join.
pub fn chat_link(chat: &str, tenant: &str) -> String {
    let mut url = url::Url::parse("https://teams.microsoft.com/l/chat/").expect("Teams link base");
    url.path_segments_mut().expect("https base").pop_if_empty().extend([chat, "conversations"]);
    url.query_pairs_mut().append_pair("tenantId", tenant);
    url.to_string()
}

/// Where a Teams call window may go: Microsoft's own `https` pages (Teams'
/// web app, its CDNs and the Microsoft sign-in it passes through) and the
/// page's blobs. A tenant signing in through its own identity provider leaves
/// this list, so that sign-in goes to the browser.
pub fn call_allowed(url: &str, _call_url: &str) -> bool {
    url == "about:blank"
        || url == "about:srcdoc"
        || url.strip_prefix("blob:").is_some_and(microsoft_web)
        || microsoft_web(url)
}

fn microsoft_web(link: &str) -> bool {
    const DOMAINS: [&str; 11] = [
        "microsoft.com",
        "cloud.microsoft",
        "microsoftonline.com",
        "live.com",
        "office.com",
        "office.net",
        "msauth.net",
        "msftauth.net",
        "skype.com",
        "teams.microsoft.us",
        "microsoft",
    ];
    url::Url::parse(link).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.host_str().is_some_and(|h| DOMAINS.iter().any(|d| h == *d || h.ends_with(&format!(".{d}"))))
    })
}

/// A url Graph can resolve through `/shares`: a SharePoint or OneDrive host.
/// Teams shared files live there; AMS media (call recordings) does not and is
/// left out, so it is never offered as a download that would fail.
pub fn is_graph_share(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| h.ends_with(".sharepoint.com") || h.ends_with(".sharepoint-df.com") || h == "1drv.ms")
}

/// The shared file's own address on SharePoint or OneDrive. Office documents
/// also carry their viewer page (`/_layouts/15/Doc.aspx?sourcedoc=...`), which
/// Graph `/shares` cannot resolve: the file's path (`objectUrl`) comes first.
fn shared_file_url(f: &Value) -> Option<&str> {
    let candidates = ["/objectUrl", "/fileInfo/fileUrl", "/fileUrl", "/fileInfo/shareUrl"]
        .into_iter()
        .filter_map(|at| f.pointer(at).and_then(Value::as_str))
        .filter(|u| is_graph_share(u));
    let mut fallback = None;
    for url in candidates {
        if !url.contains("/_layouts/") {
            return Some(url);
        }
        fallback.get_or_insert(url);
    }
    fallback
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// A file name an image preview can be read for, through Graph's thumbnails.
fn is_image_name(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "heif" | "tif" | "tiff"
    )
}

/// A document SharePoint renders a thumbnail of, as Teams' web app shows it.
fn is_document_name(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "txt" | "csv"
    )
}

/// The mark on a shared file's url asking for its thumbnail only, never the
/// file itself: a document's preview.
pub const THUMBNAIL_ONLY: &str = "#thumbnail";

/// A shared file's url without the thumbnail mark, and whether it carried it.
pub fn thumbnail_only(url: &str) -> (&str, bool) {
    match url.strip_suffix(THUMBNAIL_ONLY) {
        Some(share) => (share, true),
        None => (url, false),
    }
}

/// A message's attachments in the renderer's Rocket.Chat shape: the pictures,
/// clips and files its HTML holds, then its shared files.
pub fn file_attachments(raw: &Value) -> Option<String> {
    let out = own_attachments(raw);
    (!out.is_empty()).then(|| Value::Array(out).to_string())
}

fn own_attachments(raw: &Value) -> Vec<Value> {
    let mut out = media::attachments(str_of(raw, "content").unwrap_or_default());
    out.extend(shared_files(&json_rows(raw.get("properties").unwrap_or(&Value::Null), "files")));
    out
}

/// The files of a chat-service `properties.files`, each `{title, fileInfo.fileUrl}`,
/// with its preview image when Teams keeps one on its object store. One on
/// SharePoint or OneDrive is downloaded through Graph's `/shares`; of any other
/// the apps show the name, a link where it has one.
fn shared_files(files: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for f in files {
        let named =
            ["title", "filename", "fileName"].into_iter().find_map(|key| str_of(f, key).filter(|n| !n.is_empty()));
        let preview = f.pointer("/filePreview/previewUrl").and_then(Value::as_str).filter(|u| is_teams_image(u));
        let previewed = preview.is_some();
        if let Some(preview) = preview {
            let size = |key: &str| f.pointer(&format!("/filePreview/{key}")).and_then(Value::as_i64);
            out.push(image(preview, named, size("previewWidth"), size("previewHeight")));
        }
        let name = named.unwrap_or("file");
        let Some(url) = shared_file_url(f) else {
            if !previewed {
                out.extend(elsewhere(f, named));
            }
            continue;
        };
        if !previewed && is_image_name(name) {
            if name.starts_with("pasted-image-") || name.starts_with("image-collee-") {
                out.push(json!({ "image_url": url }));
            } else {
                out.push(json!({ "image_url": url, "title": name, "title_link": url }));
            }
            continue;
        }
        if !previewed && is_document_name(name) {
            out.push(json!({ "image_url": format!("{url}{THUMBNAIL_ONLY}"), "title": name, "title_link": url }));
        }
        let mut a = json!({ "title": name, "title_link": url, "type": "file" });
        if let Some(size) = f.pointer("/fileInfo/fileSize").and_then(Value::as_i64).or_else(|| int_of(f, "size")) {
            a["size"] = json!(size);
        }
        out.push(a);
    }
    out
}

/// A file kept outside SharePoint and OneDrive: its name, opened in the browser.
fn elsewhere(f: &Value, name: Option<&str>) -> Option<Value> {
    let url = ["/objectUrl", "/fileInfo/fileUrl", "/fileUrl", "/fileInfo/shareUrl"]
        .into_iter()
        .filter_map(|at| f.pointer(at).and_then(Value::as_str))
        .find(|url| url.starts_with("https://"));
    if let Some(url) = url.filter(|url| object_view(url).is_some()) {
        return Some(json!({ "title": name.unwrap_or("file"), "title_link": url, "type": "file" }));
    }
    let mut out = json!({ "title": name.or(url)? });
    if let Some(url) = url {
        out["title_link"] = json!(url);
    }
    Some(out)
}

/// A meeting a channel post announces (`properties.meeting`): its title and
/// its time, which joins it, struck through once it is cancelled.
fn meeting(raw: &Value) -> Option<Value> {
    let meeting = match raw.pointer("/properties/meeting")? {
        Value::String(text) => serde_json::from_str(text).ok()?,
        meeting => meeting.clone(),
    };
    let info = meeting.get("scheduledmeetinginfo").unwrap_or(&Value::Null);
    let cancelled = info.get("isCancelled") == Some(&Value::Bool(true))
        || str_of(&meeting, "@type").is_some_and(|kind| kind.ends_with("Cancelled"));
    let title = str_of(&meeting, "meetingtitle").map(decode).unwrap_or_default();
    let local = |key| {
        instant(info, key).and_then(chrono::DateTime::from_timestamp_millis).map(|at| at.with_timezone(&chrono::Local))
    };
    let when = match (local("startTime"), local("endTime")) {
        (Some(start), Some(end)) if start.date_naive() == end.date_naive() => {
            format!("{} - {}", start.format("%Y-%m-%d %H:%M"), end.format("%H:%M"))
        }
        (Some(start), Some(end)) => format!("{} - {}", start.format("%Y-%m-%d %H:%M"), end.format("%Y-%m-%d %H:%M")),
        (Some(start), None) => start.format("%Y-%m-%d %H:%M").to_string(),
        _ => String::new(),
    };
    if title.trim().is_empty() && when.is_empty() {
        return None;
    }
    let join = str_of(&meeting, "meetingJoinUrl").filter(|url| url.starts_with("https://") && !cancelled);
    let mut out = json!({ "title": format!("{} {}", if cancelled { "🚫" } else { "📅" }, title.trim()).trim() });
    let text = match join {
        _ if when.is_empty() => join.unwrap_or_default().to_owned(),
        _ if cancelled => format!("~~{when}~~"),
        Some(url) => format!("[{when}]({url})"),
        None => when,
    };
    if !text.is_empty() {
        out["text"] = json!(text);
    }
    Some(out)
}

/// An ordinary message: its text, the messages it quotes or forwards, then
/// its meeting, pictures, files and cards. One of nothing the apps can draw
/// says so.
fn shown(conversation: &str, raw: &Value, directory: &Directory) -> kinds::Content {
    let converted = body(raw);
    for (mri, name) in &converted.people {
        if !directory.known(mri) {
            directory.remember(mri, name);
        }
    }
    let forwarded: Vec<&Value> =
        converted.quotes.iter().filter(|q| q.room.is_some()).flat_map(|q| &q.attachments).collect();
    let own = own_attachments(raw).into_iter().filter(|file| !forwarded.contains(&file)).collect::<Vec<_>>();
    let cards = json_rows(raw.get("properties").unwrap_or(&Value::Null), "cards");
    let attachments: Vec<Value> = converted
        .quotes
        .iter()
        .map(|q| quote_attachment(conversation, q, directory))
        .chain(meeting(raw))
        .chain(own)
        .chain(crate::cards::listed(&cards, &converted.text))
        .collect();
    if converted.text.trim().is_empty() && attachments.is_empty() {
        return kinds::Content::Event(
            if cards.is_empty() { kinds::UNSUPPORTED } else { kinds::UNSUPPORTED_CARD },
            None,
        );
    }
    kinds::Content::Read(converted.text, attachments)
}

/// One chat service message, or None for a kind the app does not show.
pub fn message(conversation: &str, raw: &Value, directory: &Directory) -> Option<Message> {
    let id = str_of(raw, "id").map(str::to_owned).or_else(|| int_of(raw, "id").map(|n| n.to_string()))?;
    let kind = str_of(raw, "messagetype").unwrap_or_default();
    if kind == "Event/Call" {
        return if deleted(raw) { None } else { call_message(conversation, raw, &id, directory) };
    }
    if deleted(raw) {
        return None;
    }
    let activity = kind.starts_with("ThreadActivity/");
    directory.learn(raw);
    let (text, attachments, event) = match blocked(raw).or_else(|| system(conversation, raw, directory)) {
        Some((kind, param)) => (param, Vec::new(), Some(kind)),
        None if activity => return None,
        None => match kinds::read(conversation, raw) {
            kinds::Content::Body => shown(conversation, raw, directory),
            other => other,
        }
        .parts()?,
    };
    let author = actor(raw);
    let at = instant(raw, "originalarrivaltime").or_else(|| instant(raw, "composetime")).or_else(|| id.parse().ok())?;
    let props = raw.get("properties").cloned().unwrap_or(Value::Null);
    let edited_at = int_of(&props, "edittime").filter(|t| *t > 0 && event.is_none());
    let thread_id = root_of(raw, &id).map(|root| message_id(conversation, &root));
    Some(Message {
        id: message_id(conversation, &id),
        rid: conversation.to_owned(),
        text,
        ts: at,
        author_name: Some(if author.is_empty() { SOMEONE.to_owned() } else { directory.shown(&author) }),
        author_id: author,
        system_type: event.map(str::to_owned),
        thread_id,
        edited_at,
        attachments: (!attachments.is_empty()).then(|| Value::Array(attachments).to_string()),
        reactions: reactions(raw, directory),
        pinned: props.get("pinned").is_some_and(|v| !v.is_null()),
        updated_at: edited_at.or(int_of(&props, "edittime")).unwrap_or(at).max(int_of(raw, "version").unwrap_or(0)),
        ..Default::default()
    })
}

/// The people a page of messages names that the directory does not know
/// yet: reactors, authors, quoted ones too, and thread events' people, `me`
/// left out.
pub fn unknown_people(raw: &[Value], directory: &Directory, me: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |mri: &str| {
        let mri = mri.trim();
        if mri.starts_with("8:") && mri != me && !directory.known(mri) && !out.iter().any(|m| m == mri) {
            out.push(mri.to_owned());
        }
    };
    for m in raw {
        reaction_keys(m).iter().flat_map(|(_, users)| users).for_each(|mri| add(mri));
        add(&actor(m));
        let content = str_of(m, "content").unwrap_or_default();
        if str_of(m, "messagetype").is_some_and(|k| k.starts_with("ThreadActivity/")) {
            tag_values(content, "target").into_iter().for_each(&mut add);
        } else if content.contains("/Reply") || content.contains("/Forward") {
            body(m).quotes.iter().filter_map(|quote| quote.author_mri.as_deref()).for_each(&mut add);
        }
    }
    out
}

/// Emotions Teams keeps beside the reactions that are none: following a post
/// and acknowledging it.
const NOT_REACTIONS: [&str; 2] = ["follow", "acks"];

/// A message's reaction keys, each with the MRIs of its people, once each.
fn reaction_keys(raw: &Value) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for emotion in emotions(raw) {
        let Some(key) = str_of(&emotion, "key").filter(|key| !NOT_REACTIONS.contains(key)) else { continue };
        let mut users: Vec<String> = Vec::new();
        for user in emotion.get("users").and_then(Value::as_array).into_iter().flatten() {
            join(&mut users, str_of(user, "mri"));
        }
        if !users.is_empty() {
            out.push((key.to_owned(), users));
        }
    }
    out
}

fn join<'a>(users: &mut Vec<String>, more: impl IntoIterator<Item = &'a str>) {
    for mri in more {
        if !users.iter().any(|known| known.eq_ignore_ascii_case(mri)) {
            users.push(mri.to_owned());
        }
    }
}

/// Whether two reaction codes draw the same, a variation selector aside.
fn same_reaction(a: &str, b: &str) -> bool {
    a.chars().filter(|c| *c != '\u{FE0F}').eq(b.chars().filter(|c| *c != '\u{FE0F}'))
}

/// Teams has several keys for one glyph (`smilerobot`, `coolrobot` and
/// `sadrobot` are all 🤖): those that show the same are one reaction, of all
/// their people.
fn reactions(raw: &Value, directory: &Directory) -> Option<String> {
    let mut shown: Vec<(String, Vec<String>)> = Vec::new();
    for (key, users) in reaction_keys(raw) {
        let code = reaction_code(&key);
        match shown.iter_mut().find(|(known, _)| same_reaction(known, &code)) {
            Some((_, known)) => join(known, users.iter().map(String::as_str)),
            None => shown.push((code, users)),
        }
    }
    let grouped: Map<String, Value> = shown
        .into_iter()
        .map(|(code, users)| {
            let names: Vec<String> = users.iter().map(|mri| directory.shown(mri)).collect();
            (format!(":{code}:"), json!({ "usernames": names }))
        })
        .collect();
    (!grouped.is_empty()).then(|| Value::Object(grouped).to_string())
}

/// The keys to put on or take off a message for my reaction `code`, `key`
/// being the one it is sent as on a message without it (None when Teams has
/// none). Adding joins the key that already shows as this reaction, the one
/// with most people (the first on a tie), so that Teams counts them together,
/// and sends nothing when one of them is mine. Removing takes off every such
/// key of mine, and where none is listed as mine, all of them. None for a
/// reaction Teams has not and the message does not carry.
pub fn reaction_change(raw: &Value, code: &str, key: Option<&str>, me: &str, add: bool) -> Option<Vec<String>> {
    let wanted = key.map_or_else(|| code.trim_matches(':').to_owned(), reaction_code);
    let same: Vec<(String, Vec<String>)> =
        reaction_keys(raw).into_iter().filter(|(key, _)| same_reaction(&reaction_code(key), &wanted)).collect();
    let mine: Vec<String> = same
        .iter()
        .filter(|(_, users)| users.iter().any(|mri| mri.eq_ignore_ascii_case(me)))
        .map(|(key, _)| key.clone())
        .collect();
    if same.is_empty() {
        return key.map(|key| vec![key.to_owned()]);
    }
    if add {
        if !mine.is_empty() {
            return Some(Vec::new());
        }
        let most = same.iter().map(|(_, users)| users.len()).max();
        return same.into_iter().find(|(_, users)| Some(users.len()) == most).map(|(key, _)| vec![key]);
    }
    Some(if mine.is_empty() { same.into_iter().map(|(key, _)| key).collect() } else { mine })
}

/// The kinds a room's preview shows.
const PREVIEWED: [&str; 3] = ["Text", "RichText/Html", "RichText"];

/// The last message the aggregator carries for a chat or channel.
fn preview(last: &Value, directory: &Directory) -> Option<(String, Option<String>, i64)> {
    let kind = str_of(last, "messageType").unwrap_or_default();
    if !matches!(kind, "Text" | "RichText/Html" | "RichText") {
        return None;
    }
    let raw = json!({"content": last.get("content"), "messagetype": kind, "subject": subject(last)});
    let author = str_of(last, "from").map(mri_of);
    if let (Some(mri), Some(name)) = (author, str_of(last, "imDisplayName")) {
        directory.remember(mri, name);
    }
    let at = instant(last, "composeTime").or_else(|| int_of(last, "id"))?;
    let shown = body(&raw);
    let forwarded = shown.quotes.iter().find(|quote| quote.room.is_some()).filter(|_| shown.text.is_empty());
    let text = forwarded.map_or(shown.text.clone(), |quote| quote.text.clone());
    Some((text, author.map(|m| directory.shown(m)), at))
}

fn last_at(entry: &Value) -> Option<i64> {
    entry.get("lastMessage").and_then(|l| instant(l, "composeTime").or_else(|| int_of(l, "id")))
}

/// The server id of the last message the aggregator carries for a chat or channel.
pub fn last_id(entry: &Value) -> Option<i64> {
    entry.get("lastMessage").and_then(|l| int_of(l, "id"))
}

/// The time of the last message that makes a room unread: membership,
/// topic and control events are never stored, so they cannot be read past.
fn unread_at(entry: &Value) -> Option<i64> {
    let last = entry.get("lastMessage")?;
    let kind = str_of(last, "messageType").unwrap_or_default();
    if kinds::never_shown(kind) {
        return None;
    }
    instant(last, "composeTime").or_else(|| int_of(last, "id"))
}

/// The entry read up to message `id`, as a mark read leaves it.
pub fn read_up_to(entry: &mut Value, id: i64) {
    if let Some(doc) = entry.as_object_mut() {
        doc.remove(MARKED_UNREAD);
    }
    if horizon(entry).is_some_and(|seen| seen >= id) {
        return;
    }
    entry["consumptionHorizon"] =
        json!({"originalArrivalTime": id, "timeStamp": chrono::Utc::now().timestamp_millis()});
    for key in ["isRead", "isMessageRead"] {
        if entry.get(key).is_some() {
            entry[key] = Value::Bool(true);
        }
    }
}

pub fn meeting_thread(link: &str) -> Option<String> {
    let url = url::Url::parse(link.trim()).ok()?;
    if url.scheme() != "https" || url.host_str() != Some("teams.microsoft.com") {
        return None;
    }
    let path = url.path().strip_prefix("/l/meetup-join/")?;
    let (rid, message) = path.split_once('/')?;
    let rid = percent_decoded(rid);
    let id = rid.strip_prefix("19:meeting_")?.strip_suffix("@thread.v2")?;
    (!id.is_empty()
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b))
        && !message.is_empty()
        && message.bytes().all(|b| b.is_ascii_digit()))
    .then_some(rid)
}

/// A chat the chat service lists (`users/ME/conversations`) in the
/// aggregator's chat shape, for one the snapshot left out: its topic, kind,
/// last message and read horizon, and for a one-to-one chat (`19:<a>_<b>@unq.gbl.spaces`)
/// its two members; my chat with myself ([`SELF_CHAT`]) with none. None for a
/// channel (its team's snapshot files it), another `48:` system conversation
/// (call logs, activity) or a non-meeting chat with no message yet.
pub fn listed_chat(conversation: &Value) -> Option<Value> {
    let id = str_of(conversation, "id")?;
    let props = conversation.get("threadProperties").unwrap_or(&Value::Null);
    let kind = str_of(props, "threadType").unwrap_or_default();
    if !(id.starts_with("19:") || id == SELF_CHAT)
        || id.ends_with("@thread.tacv2")
        || id.ends_with("@thread.skype")
        || matches!(kind, "space" | "topic")
    {
        return None;
    }
    let last = conversation.get("lastMessage").filter(|l| int_of(l, "id").is_some());
    let meeting = kind == "meeting" || id.starts_with("19:meeting_");
    if last.is_none() && !meeting {
        return None;
    }
    let one_on_one = id.ends_with("@unq.gbl.spaces");
    let mut chat = json!({
        "id": id,
        "chatType": if meeting { "meeting" } else { "chat" },
        "isOneOnOne": one_on_one,
        "members": one_on_one_members(id).map(|pair| pair.map(|mri| json!({"mri": mri})).to_vec()).unwrap_or_default(),
    });
    if let Some(last) = last {
        chat["lastMessage"] = json!({
            "messageType": last.get("messagetype"), "content": last.get("content"),
            "from": last.get("from"), "imDisplayName": last.get("imdisplayname"),
            "composeTime": last.get("composetime").or(last.get("originalarrivaltime")),
            "id": last.get("id"),
        });
    }
    apply_state(&mut chat, conversation);
    Some(chat)
}

/// The entry's mark that I marked the chat unread in Teams.
const MARKED_UNREAD: &str = "markedUnread";
const HIDE_TIMES: [&str; 3] = ["hiddenTime", "unpinnedTime", "historyHiddenTime"];

/// What the chat service's copy of a conversation (listed, read or pushed)
/// says of a chat beside its messages, into its entry: its topic, its members,
/// how far I read it, whether I marked it unread, when I hid it. Only what the
/// copy names is touched. Answers whether anything changed.
pub fn apply_state(entry: &mut Value, conversation: &Value) -> bool {
    let before = entry.clone();
    if let Some(topic) = conversation.pointer("/threadProperties/topic").and_then(Value::as_str) {
        match decode(topic) {
            topic if topic.is_empty() => _ = entry.as_object_mut().map(|doc| doc.remove("title")),
            topic => entry["title"] = json!(topic),
        }
    }
    if let Some(members) = conversation.get("members").and_then(Value::as_array) {
        let members: Vec<Value> = members
            .iter()
            .filter_map(|m| str_of(m, "id").or_else(|| str_of(m, "mri")))
            .filter(|mri| mri.starts_with("8:") || mri.starts_with("28:"))
            .map(|mri| json!({"mri": mri}))
            .collect();
        if !members.is_empty() {
            entry["members"] = Value::Array(members);
        }
    }
    let props = conversation.get("properties").unwrap_or(&Value::Null);
    let first = |key: &str| props.get(key).and_then(Value::as_str).map(|v| v.split(';').next().unwrap_or(v));
    if let Some(seen) = first("consumptionhorizon").and_then(|v| v.parse::<i64>().ok()).filter(|seen| *seen > 0) {
        advance_horizon(entry, seen);
    }
    if let Some(mark) = first("consumptionHorizonBookmark") {
        if mark.parse::<i64>().is_ok_and(|id| id > 0) {
            entry[MARKED_UNREAD] = Value::Bool(true);
        } else if let Some(doc) = entry.as_object_mut() {
            doc.remove(MARKED_UNREAD);
        }
    }
    if let Some(at) = moment(props, "historyHiddenTime") {
        entry["historyHiddenTime"] = json!(at);
    }
    *entry != before
}

/// A read horizon only moves forward, and then speaks for the read flags.
fn advance_horizon(entry: &mut Value, seen: i64) {
    if horizon(entry).is_some_and(|before| before >= seen) {
        return;
    }
    entry["consumptionHorizon"] = json!({"originalArrivalTime": seen});
    drop_read_flags(entry);
}

fn drop_read_flags(entry: &mut Value) {
    if let Some(doc) = entry.as_object_mut() {
        for key in ["isRead", "isMessageRead", "isLastMessageFromMe"] {
            doc.remove(key);
        }
    }
}

/// Whether the chat was marked unread in Teams, or read less far than `id`
/// since: a read already sent must then be sent again.
pub fn unread_again(entry: &Value, id: i64) -> bool {
    marked_unread(entry) || horizon(entry).is_some_and(|seen| seen < id)
}

pub fn marked_unread(entry: &Value) -> bool {
    entry.get(MARKED_UNREAD) == Some(&Value::Bool(true))
}

/// An instant Teams writes as a date or in milliseconds.
fn moment(v: &Value, key: &str) -> Option<i64> {
    instant(v, key).or_else(|| int_of(v, key)).filter(|at| *at > 0)
}

/// A group nobody named whose people are not known: it has no name to show.
pub fn nameless(chat: &Value) -> bool {
    str_of(chat, "id").is_some_and(group_id)
        && str_of(chat, "title").is_none()
        && chat.get("members").and_then(Value::as_array).is_none_or(Vec::is_empty)
}

/// The snapshot's `entry` for a chat, caught up with the chat service's
/// `listed` copy of it (`listed_chat`): its newer last message, its later
/// read horizon, its unread mark and when it was hidden. The snapshot's read
/// flags are dropped once either moved, the read state then following the
/// horizon.
pub fn catch_up_listed(entry: &mut Value, listed: &Value) {
    if newer_last(listed, entry)
        && let Some(last) = listed.get("lastMessage")
    {
        entry["lastMessage"] = last.clone();
        drop_read_flags(entry);
    }
    if let Some(seen) = horizon(listed) {
        advance_horizon(entry, seen);
    }
    if marked_unread(listed) {
        entry[MARKED_UNREAD] = Value::Bool(true);
    }
    if let Some(at) = listed.get("historyHiddenTime") {
        entry["historyHiddenTime"] = at.clone();
    }
    if entry.get("members").and_then(Value::as_array).is_none_or(Vec::is_empty)
        && let Some(members) = listed.get("members")
    {
        entry["members"] = members.clone();
    }
}

/// An aggregator chat as a room; `names` are its other members' names when known.
/// The one-to-one chat of two people by their `8:orgid:` MRIs: Teams names
/// it after their two directory ids in ascending order.
pub fn one_on_one_id(me: &str, other: &str) -> Option<String> {
    // Teams names it in lower case; a directory id read in upper case (some
    // people searches) named another, never created, chat.
    let oid = |mri: &str| {
        mri.strip_prefix("8:orgid:").filter(|o| !o.is_empty() && !o.contains('_')).map(str::to_ascii_lowercase)
    };
    let (mut a, mut b) = (oid(me)?, oid(other)?);
    if a == b {
        return None;
    }
    if b < a {
        std::mem::swap(&mut a, &mut b);
    }
    Some(format!("19:{a}_{b}@unq.gbl.spaces"))
}

/// The two members a one-to-one chat id names, as MRIs.
pub fn one_on_one_members(rid: &str) -> Option<[String; 2]> {
    let (a, b) = rid.strip_prefix("19:")?.strip_suffix("@unq.gbl.spaces")?.split_once('_')?;
    (!a.is_empty() && !b.is_empty()).then(|| [format!("8:orgid:{a}"), format!("8:orgid:{b}")])
}

/// The chat service's request creating that one-to-one chat: Teams answers
/// 404 to a first message posted before it exists.
pub fn one_on_one_thread(rid: &str) -> Option<Value> {
    let members = one_on_one_members(rid)?;
    Some(json!({
        "members": members.iter().map(|id| json!({"id": id, "role": "Admin"})).collect::<Vec<_>>(),
        "properties": {"threadType": "chat", "fixedRoster": "true", "uniquerosterthread": "true"},
    }))
}

/// A one-to-one chat with no message yet, as an aggregator entry: created on
/// Teams' side when its first message is sent.
pub fn new_one_on_one(me: &str, other: &str, now: i64) -> Option<Value> {
    let id = one_on_one_id(me, other)?;
    let created = chrono::DateTime::from_timestamp_millis(now)?.to_rfc3339();
    Some(json!({
        "id": id,
        "chatType": "chat",
        "isOneOnOne": true,
        "isRead": true,
        "members": [{"mri": me}, {"mri": other}],
        "createdAt": created,
    }))
}

/// The chat service's request creating a group chat of me and these people,
/// as Teams' web app sends it: every member an admin, no topic.
pub fn group_thread(me: &str, others: &[String]) -> Value {
    let members: Vec<Value> = std::iter::once(me)
        .chain(others.iter().map(String::as_str))
        .map(|id| json!({"id": id, "role": "Admin"}))
        .collect();
    json!({"members": members, "properties": {"threadType": "chat"}})
}

fn group_id(rid: &str) -> bool {
    rid.strip_prefix("19:").and_then(|s| s.strip_suffix("@thread.v2")).is_some_and(|id| {
        !id.is_empty()
            && !id.starts_with("meeting_")
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b))
    })
}

pub fn group_members<'a>(ids: impl IntoIterator<Item = &'a str>) -> Option<Vec<String>> {
    let mut ids: Vec<_> = ids.into_iter().map(str::to_ascii_lowercase).collect();
    ids.sort_unstable();
    (ids.len() >= 3 && ids.iter().all(|id| id.starts_with("8:")) && !ids.windows(2).any(|p| p[0] == p[1]))
        .then_some(ids)
}

fn member_ids<'a>(members: &'a Value, field: &str) -> Option<Vec<&'a str>> {
    members.as_array()?.iter().map(|m| str_of(m, field)).collect()
}

pub fn suggested_groups(body: &Value, me: &str) -> HashMap<Vec<String>, String> {
    let mut matches = HashMap::new();
    for row in body["Groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| str_of(g, "Type") == Some("Chat"))
        .flat_map(|g| g["Suggestions"].as_array().into_iter().flatten())
    {
        if str_of(row, "ThreadType") != Some("Chat") || str_of(row, "Name").is_some() {
            continue;
        }
        let Some(id) = str_of(row, "ThreadId").filter(|id| group_id(id)) else { continue };
        let Some(mut members) = member_ids(&row["ChatMembers"], "MRI") else { continue };
        if !members.iter().any(|id| id.eq_ignore_ascii_case(me)) {
            members.push(me);
        }
        if int_of(row, "TotalChatMembersCount") == Some(members.len() as i64)
            && let Some(key) = group_members(members)
        {
            matches.entry(key).or_insert_with(|| id.to_owned());
        }
    }
    matches
}

pub fn same_group(chat: &Value, wanted: &[String]) -> bool {
    str_of(chat, "id").is_some_and(group_id)
        && str_of(chat, "chatType") == Some("chat")
        && str_of(chat, "title").is_none()
        && chat["isOneOnOne"] != true
        && member_ids(&chat["members"], "mri").and_then(group_members).as_deref() == Some(wanted)
}

pub fn roster_matches(roster: &Value, rid: &str, wanted: &[String]) -> bool {
    let props = roster.get("properties").unwrap_or(&roster["threadProperties"]);
    str_of(roster, "id").is_none_or(|id| id == rid)
        && str_of(props, "threadType").is_none_or(|kind| kind.eq_ignore_ascii_case("chat"))
        && str_of(props, "topic").is_none()
        && member_ids(&roster["members"], "id").and_then(group_members).as_deref() == Some(wanted)
}

pub fn created_group_id(body: &Value, location: Option<&str>) -> Option<String> {
    let ids = [body.pointer("/threadResource/id"), body.get("id"), body.get("threadId")];
    if let Some(id) = ids.into_iter().flatten().filter_map(Value::as_str).find(|id| group_id(id)) {
        return Some(id.to_owned());
    }
    let path = location?.split(['?', '#']).next()?.trim_end_matches('/');
    let (_, segment) = path.rsplit_once("/threads/")?;
    let rid = percent_decoded(segment);
    group_id(&rid).then_some(rid)
}

/// A group chat just created, as an aggregator entry, listed until Teams
/// lists it.
pub fn new_group_chat(id: &str, me: &str, others: &[String], now: i64) -> Option<Value> {
    let created = chrono::DateTime::from_timestamp_millis(now)?.to_rfc3339();
    let members: Vec<Value> =
        std::iter::once(me).chain(others.iter().map(String::as_str)).map(|mri| json!({"mri": mri})).collect();
    Some(json!({
        "id": id,
        "chatType": "chat",
        "isOneOnOne": false,
        "isRead": true,
        "members": members,
        "createdAt": created,
    }))
}

/// A bot or app member (`28:`): Teams leaves it out of a chat's name.
pub fn bot(mri: &str) -> bool {
    mri.starts_with("28:")
}

/// A chat named after its members: the people I talk with, not the bots
/// added to it, and none whose name is unknown while one is known.
pub fn chat_room(me: &str, chat: &Value, directory: &Directory) -> Option<Room> {
    let rid = str_of(chat, "id")?;
    let members: Vec<&str> = chat
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| str_of(m, "mri"))
        .filter(|m| *m != me && !bot(m))
        .collect();
    let members = if rid == SELF_CHAT { vec![me] } else { members };
    let meeting = str_of(chat, "chatType") == Some("meeting");
    let one_on_one = chat.get("isOneOnOne").and_then(Value::as_bool) == Some(true)
        || (!meeting && members.len() == 1 && str_of(chat, "title").is_none());
    let last = chat.get("lastMessage").and_then(|l| preview(l, directory));
    let named: Vec<String> = members.iter().filter_map(|m| directory.name(m)).collect();
    let others = if named.is_empty() { members.iter().map(|m| directory.shown(m)).collect() } else { named };
    let title = str_of(chat, "title").map(str::to_owned);
    let display = title.or_else(|| (!others.is_empty()).then(|| others.join(", ")));
    let at = last.as_ref().map(|(_, _, at)| *at).or_else(|| last_at(chat));
    Some(Room {
        rid: rid.to_owned(),
        kind: if meeting { "p" } else { "d" }.to_owned(),
        name: display.clone().or_else(|| Some(rid.to_owned())),
        display_name: display,
        dm_other_uid: one_on_one.then(|| members.first().map(|m| (*m).to_owned())).flatten(),
        last_message: last.as_ref().map(|(text, _, _)| text.clone()),
        last_message_author: last.as_ref().and_then(|(_, author, _)| author.clone()),
        last_message_ts: at,
        updated_at: at.or_else(|| instant(chat, "createdAt")).unwrap_or(0),
        keep_preview: last.is_none(),
        ..Default::default()
    })
}

/// A channel's own name, "General" for a team's default one.
pub fn channel_name(channel: &Value) -> String {
    str_of(channel, "displayName").map(str::to_owned).unwrap_or_else(|| "General".to_owned())
}

/// How a channel shows outside its team's section, where every team's
/// default channel would otherwise read "General"; a channel already named
/// after its team ("Tech - GED") keeps its own name.
pub fn qualified_name(team: &str, channel: &str) -> String {
    let named = !team.is_empty()
        && channel.get(..team.len()).is_some_and(|start| start.eq_ignore_ascii_case(team))
        && !channel[team.len()..].chars().next().is_some_and(char::is_alphanumeric);
    if named { channel.to_owned() } else { format!("{team} · {channel}") }
}

/// An aggregator channel as a room, filed under its team: named after the
/// team too, the team's own section showing the channel's name alone.
pub fn channel_room(channel: &Value, team: Option<&str>, directory: &Directory) -> Option<Room> {
    let rid = str_of(channel, "id")?;
    let own = channel_name(channel);
    let last = channel.get("lastMessage").and_then(|l| preview(l, directory));
    let at = last.as_ref().map(|(_, _, at)| *at).or_else(|| last_at(channel));
    Some(Room {
        rid: rid.to_owned(),
        kind: if str_of(channel, "channelType").is_some_and(|t| t != "Standard") { "p" } else { "c" }.to_owned(),
        display_name: Some(team.map_or_else(|| own.clone(), |team| qualified_name(team, &own))),
        name: Some(own),
        last_message: last.as_ref().map(|(text, _, _)| text.clone()),
        last_message_author: last.as_ref().and_then(|(_, author, _)| author.clone()),
        last_message_ts: at,
        updated_at: at.unwrap_or(0),
        keep_preview: last.is_none(),
        ..Default::default()
    })
}

/// The read horizon's message id (its arrival instant), when set.
pub fn horizon(entry: &Value) -> Option<i64> {
    entry.get("consumptionHorizon").and_then(|h| int_of(h, "originalArrivalTime")).filter(|t| *t > 0)
}

/// Whether I starred a chat or pinned a channel. A channel's `isFavorite` is
/// Teams' older "shown in the team list" (every team's General carries it),
/// not a favorite.
fn favorite(entry: &Value, channel: bool) -> bool {
    let flag = if channel { "isPinned" } else { "isFavorite" };
    entry.get(flag).and_then(Value::as_bool) == Some(true)
}

/// An aggregator chat's or channel's read state. Teams gives no count: one
/// unread room counts one, its mentions are not known. A channel with no read
/// horizon is one never opened or hidden, which Teams shows as read; a channel
/// hidden from its team's list (`isFavorite: false`) is never unread, and one
/// Teams flags unread with no message to read is read. A chat
/// Teams marks hidden is listed again once its last message is one it shows and
/// came after it was hidden, when Teams says when: Teams sets the flag on many
/// chats its own list still shows.
pub fn subscription(rid: &str, entry: &Value, me: &str, updated_at: i64, team: Option<(&str, &str)>) -> Subscription {
    let read_flag = entry.get("isRead").or_else(|| entry.get("isMessageRead")).and_then(Value::as_bool);
    let mine = entry.get("isLastMessageFromMe").and_then(Value::as_bool) == Some(true)
        || entry.pointer("/lastMessage/from").and_then(Value::as_str).is_some_and(|f| mri_of(f) == me);
    let newer = match (unread_at(entry), horizon(entry)) {
        (Some(last), Some(seen)) => last > seen,
        (Some(_), None) => team.is_none(),
        _ => false,
    };
    let channel = team.is_some();
    let hidden_channel = channel && entry.get("isFavorite").and_then(Value::as_bool) == Some(false);
    let flagged = |read: bool| !read && (!channel || unread_at(entry).is_some());
    let unread = !hidden_channel && (marked_unread(entry) || (!mine && read_flag.map_or(newer, flagged)));
    let spoken =
        entry.get("lastMessage").is_some_and(|l| str_of(l, "messageType").is_some_and(|k| PREVIEWED.contains(&k)));
    let hidden_at = HIDE_TIMES.iter().filter_map(|key| moment(entry, key)).max();
    let spoken_since = spoken && hidden_at.is_none_or(|at| last_at(entry).is_some_and(|last| last > at));
    let put_away =
        entry.get("hidden").and_then(Value::as_bool) == Some(true) || moment(entry, "historyHiddenTime").is_some();
    let hidden =
        (put_away && !spoken_since) || entry.get("isConversationDeleted").and_then(Value::as_bool) == Some(true);
    Subscription {
        rid: rid.to_owned(),
        sub_id: Some(rid.to_owned()),
        unread: i64::from(unread),
        alert: unread,
        open: !hidden,
        favorite: favorite(entry, team.is_some()),
        last_seen: horizon(entry),
        updated_at,
        group_id: team.map(|(id, _)| id.to_owned()),
        group_name: team.map(|(_, name)| name.to_owned()),
        ..Default::default()
    }
}

/// Whether `held`'s last message is newer than `listed`'s, the same room as a
/// lagging list sees it (the aggregator's snapshot trails live pushes by
/// minutes): its last message, read state and time then stay. Compared by the
/// message id, Teams' arrival time in ms, then by compose time.
pub fn newer_last(held: &Value, listed: &Value) -> bool {
    let (Some(held), Some(listed)) = (held.get("lastMessage"), listed.get("lastMessage")) else {
        return held.get("lastMessage").is_some_and(Value::is_object) && listed.get("lastMessage").is_none();
    };
    let id = |m: &Value| m.get("id").and_then(|v| v.as_str().and_then(|s| s.parse::<i64>().ok()).or(v.as_i64()));
    if let (Some(a), Some(b)) = (id(held), id(listed)) {
        return a > b;
    }
    let at = |m: &Value| {
        m.get("composeTime").and_then(Value::as_str).and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
    };
    matches!((at(held), at(listed)), (Some(a), Some(b)) if a > b)
}

/// `listed` keeping `held`'s newer last message and read state.
pub fn keep_newer_last(held: &Value, mut listed: Value) -> Value {
    if newer_last(held, &listed) {
        for key in ["lastMessage", "isRead", "isMessageRead", "isLastMessageFromMe"] {
            if let Some(value) = held.get(key) {
                listed[key] = value.clone();
            }
        }
    }
    listed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_closed_inside_a_mention_does_not_slice_past_the_text() {
        let html = r#"a<span itemtype="http://schema.skype.com/Mention" itemid="0"> X <a href="https://x"></span></a>"#;
        let converted = convert(html, &[]);
        assert!(converted.text.starts_with('a'), "{converted:?}");
    }

    #[test]
    fn a_mention_closed_inside_a_link_does_not_slice_past_the_text() {
        let html =
            r#"z<a href="https://x">https://x <span itemtype="http://schema.skype.com/Mention" itemid="0"></a></span>"#;
        let converted = convert(html, &[]);
        assert!(converted.text.starts_with('z'), "{converted:?}");
    }

    #[test]
    fn a_call_rings_the_chat_s_people_by_sign_in_name() {
        let chat = json!({"members": [{"mri": "8:orgid:me"}, {"mri": "8:orgid:ada"}, {"mri": "28:bot"}, {"mri": "8:orgid:bob"}]});
        assert_eq!(call_people("8:orgid:me", &chat), ["8:orgid:ada", "8:orgid:bob"]);
        let users = ["ada@contoso.com".to_owned(), "bob@contoso.com".to_owned()];
        assert_eq!(
            call_link(&users, Some("me@contoso.com")).as_deref(),
            Some(
                "https://teams.microsoft.com/l/call/0/0?users=ada%40contoso.com%2Cbob%40contoso.com&login_hint=me%40contoso.com"
            )
        );
        assert_eq!(
            call_link(&users[..1], Some("8:orgid:me")).as_deref(),
            Some("https://teams.microsoft.com/l/call/0/0?users=ada%40contoso.com")
        );
        assert!(call_link(&[], None).is_none());
        assert_eq!(call_profile("8:orgid:884c3588-78ab/../x"), "call-window-teams-884c3588-78abx");
        assert!(call_allowed(&call_link(&users, None).unwrap(), ""));
    }

    #[test]
    fn a_topic_change_is_named_after_its_initiator_not_the_conversation() {
        let directory = Directory::default();
        directory.remember("8:orgid:abc", "Ada Lovelace");
        let raw = |content: &str| {
            json!({
                "id": "1793576411256", "messagetype": "ThreadActivity/TopicUpdate",
                "from": "https://x/v1/users/ME/contacts/19:f1f2ff4f747c4c0da8a4a856c2abd7da@thread.v2",
                "content": content, "originalarrivaltime": "2026-11-01T23:40:11.348Z",
            })
        };
        let named = raw(
            "<topicupdate><eventtime>1</eventtime><initiator>8:orgid:abc</initiator><value>Axeo devs</value></topicupdate>",
        );
        let m = message("19:f1f2ff4f747c4c0da8a4a856c2abd7da@thread.v2", &named, &directory).unwrap();
        assert_eq!((m.author_id.as_str(), m.author_name.as_deref()), ("8:orgid:abc", Some("Ada Lovelace")));
        assert_eq!((m.system_type.as_deref(), m.text.as_deref()), (Some("room_changed_topic"), Some("Axeo devs")));
        let anonymous = raw("<topicupdate><value>Axeo devs</value></topicupdate>");
        let m = message("19:f1f2ff4f747c4c0da8a4a856c2abd7da@thread.v2", &anonymous, &directory).unwrap();
        assert_eq!((m.author_id.as_str(), m.author_name.as_deref()), ("", Some("Someone")));
    }

    #[test]
    fn a_bot_card_message_shows_its_card_under_the_bot_name() {
        use base64::Engine;
        let directory = Directory::default();
        let activity = json!({"attachments": [{"contentType": "application/vnd.microsoft.card.adaptive",
            "content": {"body": [{"type": "TextBlock", "text": "**[GIT] is back online**", "weight": "bolder"}]}}]});
        let b64 = base64::engine::general_purpose::STANDARD.encode(activity.to_string());
        let raw = |content: String| {
            json!({
                "id": "1796803808615", "messagetype": "RichText/Media_Card", "contenttype": "text",
                "from": "https://x/v1/users/ME/contacts/28:358f0194-6b0e-4dd3-af35-c24fe8a9ec87",
                "imdisplayname": "Workflows", "originalarrivaltime": "2026-12-09T08:10:08.615Z",
                "content": content,
            })
        };
        let card =
            raw(format!("<URIObject type=\"SWIFT.1\">Card - access it on x. <Swift b64=\"{b64}\" /></URIObject>"));
        let m = message("19:c@thread.tacv2", &card, &directory).unwrap();
        assert_eq!((m.author_name.as_deref(), m.text.as_deref()), (Some("Workflows"), Some("")));
        assert_eq!(m.attachments.as_deref(), Some(r#"[{"title":"[GIT] is back online"}]"#));
        let unread = message("19:c@thread.tacv2", &raw("<URIObject>Card</URIObject>".into()), &directory).unwrap();
        assert_eq!((unread.system_type.as_deref(), unread.text), (Some("rv-unsupported-card"), None));
    }

    #[test]
    fn the_notes_created_event_keeps_its_page_address() {
        let directory = Directory::default();
        let uri = "https://t.sharepoint.com/contentstorage/CSP_g/Document%20Library/19_c_thread_v2/loop_loopThread.loop?nav=cz0x&amp;x=1";
        let raw = |subtype: &str| {
            json!({
                "id": "1793576966428", "messagetype": "ThreadActivity/FileAdd",
                "from": "https://x/v1/users/ME/contacts/19:c@thread.v2", "originalarrivaltime": "2026-11-02T00:49:26.428Z",
                "content": format!("<fileadd><initiator>8:orgid:abc</initiator><target><uri>{uri}</uri><type>loop</type><subtype>{subtype}</subtype></target></fileadd>"),
            })
        };
        let m = message("19:c@thread.v2", &raw("loopthread"), &directory).unwrap();
        assert_eq!(m.system_type.as_deref(), Some(crate::notes::CREATED));
        assert_eq!(m.text.as_deref(), Some(uri.replace("&amp;", "&").as_str()));
        assert!(message("19:c@thread.v2", &raw("other"), &directory).is_none());
    }

    #[test]
    fn a_one_on_one_thread_names_both_members_on_a_fixed_roster() {
        let id = "19:aa_bb@unq.gbl.spaces";
        let thread = one_on_one_thread(id).unwrap();
        assert_eq!(thread["members"][0]["id"], "8:orgid:aa");
        assert_eq!(thread["members"][1]["id"], "8:orgid:bb");
        assert_eq!(thread["properties"]["uniquerosterthread"], "true");
        assert!(one_on_one_thread("19:abc@thread.v2").is_none());
        assert!(one_on_one_thread("19:_bb@unq.gbl.spaces").is_none());
    }

    #[test]
    fn a_one_on_one_is_named_after_both_ids_in_order() {
        let me = "8:orgid:f1c9871e-4fe6-43b1-aa6f-5151f41cb073";
        let her = "8:orgid:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc";
        let id = "19:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc_f1c9871e-4fe6-43b1-aa6f-5151f41cb073@unq.gbl.spaces";
        assert_eq!(one_on_one_id(me, her).as_deref(), Some(id));
        assert_eq!(one_on_one_id(her, me).as_deref(), Some(id));
        assert_eq!(one_on_one_id(me, me), None);
        assert_eq!(one_on_one_id(me, "28:bot"), None);
        let chat = new_one_on_one(me, her, 1_700_000_000_000).unwrap();
        let room = chat_room(me, &chat, &Directory::default()).unwrap();
        assert_eq!(room.rid, id);
        assert_eq!(room.kind, "d");
        assert_eq!(room.dm_other_uid.as_deref(), Some(her));
        assert_eq!(room.updated_at, 1_700_000_000_000);
    }

    #[test]
    fn graph_shares_are_sharepoint_or_onedrive_hosts() {
        assert!(is_graph_share("https://contoso.sharepoint.com/sites/x/Shared%20Documents/a.pdf"));
        assert!(is_graph_share("https://contoso-my.sharepoint.com/personal/u/Documents/a.pdf"));
        assert!(is_graph_share("https://1drv.ms/x/s!abc"));
        // AMS call-recording media is not a driveItem: left out.
        assert!(!is_graph_share("https://as-api.asyncgw.teams.microsoft.com/v1/objects/0-weu-x/views/original"));
        assert!(!is_graph_share("not a url"));
    }

    #[test]
    fn images_on_the_object_store_show_inline() {
        let preview = "https://fr-prod.asyncgw.teams.microsoft.com/v1/objects/0-frc-d2-ab/views/imgo";
        let files = serde_json::to_string(&json!([{
            "title": "photo.png",
            "fileInfo": {"fileUrl": "https://contoso.sharepoint.com/sites/x/Shared Documents/photo.png"},
            "filePreview": {"previewUrl": preview, "previewWidth": 512, "previewHeight": 256},
        }]))
        .unwrap();
        let raw = json!({
            "content": concat!(
                "<p><img itemtype=\"http://schema.skype.com/AMSImage\" width=\"300\" height=\"200\" ",
                "src=\"https://fr-prod.asyncgw.teams.microsoft.com/v1/objects/0-frc-d1-cd/views/imgo\"></p>",
                "<img itemtype=\"http://schema.skype.com/Emoji\" alt=\"x\" src=\"https://fr-prod.asyncgw.teams.microsoft.com/v1/objects/e/views/imgo\">",
                "<img src=\"https://tracker.example/p.gif\">"
            ),
            "properties": {"files": files},
        });
        let found: Vec<Value> = serde_json::from_str(&file_attachments(&raw).unwrap()).unwrap();
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(found[0]["image_dimensions"], json!({"width": 300, "height": 200}));
        assert_eq!(
            found[1],
            json!({"image_url": preview, "title": "photo.png", "image_dimensions": {"width": 512, "height": 256}})
        );
        assert_eq!(found[2]["type"], "file");
        for no in [
            "http://fr-prod.asyncgw.teams.microsoft.com/v1/objects/a/views/imgo",
            "https://evil.example/v1/objects/a/views/imgo",
            "https://asyncgw.teams.microsoft.com.evil.example/v1/objects/a/views/imgo",
            "https://u@fr-prod.asyncgw.teams.microsoft.com/v1/objects/a/views/imgo",
            "https://fr-prod.asyncgw.teams.microsoft.com/urlp/v1/url/other?url=x",
        ] {
            assert!(!is_teams_image(no), "{no}");
        }
        assert!(is_teams_image(
            "https://fr-prod.asyncgw.teams.microsoft.com/urlp/v1/url/content?url=https%3a%2f%2fx%2fi.png"
        ));
    }

    #[test]
    fn a_shared_document_is_fetched_by_its_path_and_an_image_previewed() {
        let base = "https://contoso-my.sharepoint.com/personal/someone_contoso_com";
        let raw = json!({
            "properties": { "files": serde_json::to_string(&json!([
                {
                    "title": "1 - Plan-v8.docx",
                    "objectUrl": format!("{base}/Documents/Microsoft Teams Chat Files/1 - Plan-v8.docx"),
                    "fileInfo": { "fileUrl": format!("{base}/_layouts/15/Doc.aspx?sourcedoc=%7BC3%7D&file=1%20-%20Plan-v8.docx&action=default") }
                },
                { "title": "Emblem.png", "fileInfo": { "fileUrl": format!("{base}/Documents/Microsoft%20Teams%20Chat%20Files/Emblem.png") } },
                { "title": "Viewer only.xlsx", "fileInfo": { "fileUrl": format!("{base}/_layouts/15/Doc.aspx?sourcedoc=%7BD4%7D") } }
            ])).unwrap() }
        });
        let found: Vec<Value> = serde_json::from_str(&file_attachments(&raw).unwrap()).unwrap();
        assert_eq!(found.len(), 5, "{found:?}");
        let docx = format!("{base}/Documents/Microsoft Teams Chat Files/1 - Plan-v8.docx");
        assert_eq!(found[0]["image_url"], json!(format!("{docx}{THUMBNAIL_ONLY}")), "a document's preview");
        assert_eq!(found[1]["title_link"], json!(docx));
        assert_eq!(found[1]["type"], "file");
        let png = format!("{base}/Documents/Microsoft%20Teams%20Chat%20Files/Emblem.png");
        assert_eq!(found[2], json!({"image_url": png, "title": "Emblem.png", "title_link": png}));
        assert!(
            found[4]["title_link"].as_str().unwrap().contains("/_layouts/"),
            "the viewer link, when it is all there is"
        );
    }

    #[test]
    fn file_attachments_keep_sharepoint_files_in_the_rc_shape() {
        let raw = json!({
            "messagetype": "RichText/Media_GenericFile",
            "properties": { "files": serde_json::to_string(&json!([
                { "title": "report.pdf", "fileInfo": { "fileUrl": "https://contoso.sharepoint.com/sites/x/report.pdf", "fileSize": 1234 } },
                { "title": "clip.mp4", "fileInfo": { "fileUrl": "https://as-api.asyncgw.teams.microsoft.com/v1/objects/0/views/original" } }
            ])).unwrap() }
        });
        let json = file_attachments(&raw).expect("one sharepoint file");
        let parsed: Value = serde_json::from_str(&json).unwrap();
        let files = parsed.as_array().unwrap();
        assert_eq!(files.len(), 3, "a preview, its file and the one on Teams' store");
        assert_eq!(files[2]["title"], json!("clip.mp4"));
        assert_eq!(files[0]["image_url"], json!("https://contoso.sharepoint.com/sites/x/report.pdf#thumbnail"));
        assert_eq!(files[1]["title"], json!("report.pdf"));
        assert_eq!(files[1]["title_link"], json!("https://contoso.sharepoint.com/sites/x/report.pdf"));
        assert_eq!(files[1]["type"], json!("file"));
        assert_eq!(files[1]["size"], json!(1234));
        assert_eq!(
            thumbnail_only("https://a.sharepoint.com/x.pdf#thumbnail"),
            ("https://a.sharepoint.com/x.pdf", true)
        );
        assert_eq!(thumbnail_only("https://a.sharepoint.com/x.png"), ("https://a.sharepoint.com/x.png", false));
    }

    #[test]
    fn a_file_only_message_is_shown_through_its_attachment() {
        let directory = Directory::default();
        let raw = json!({
            "id": "1792540504421",
            "messagetype": "RichText/Media_GenericFile",
            "from": "8:orgid:aaa",
            "originalarrivaltime": "2026-10-20T23:55:04.4210000Z",
            "content": "",
            "properties": { "files": serde_json::to_string(&json!([
                { "title": "report.pdf", "fileInfo": { "fileUrl": "https://contoso.sharepoint.com/sites/x/report.pdf" } }
            ])).unwrap() }
        });
        let m = message("19:abc@thread.v2", &raw, &directory).expect("file message is shown");
        assert!(m.attachments.is_some());
    }

    #[test]
    fn teams_times_carry_seven_fractional_digits() {
        let raw = json!({"originalarrivaltime": "2026-10-20T23:55:04.4210000Z"});
        assert_eq!(instant(&raw, "originalarrivaltime"), Some(1792540504421));
    }

    #[test]
    fn ids_split_on_the_last_slash() {
        let id = message_id("19:abc@thread.v2", "1792540504421");
        assert_eq!(split_id(&id), Some(("19:abc@thread.v2", "1792540504421")));
        assert_eq!(split_id("19:abc@thread.v2"), None);
        assert_eq!(split_id("19:abc/12x"), None);
        assert_eq!(
            permalink("19:abc@thread.v2", &id),
            "https://teams.microsoft.com/l/message/19:abc@thread.v2/1792540504421"
        );
    }

    #[test]
    fn html_becomes_markdown() {
        let html = concat!(
            "<p>Hi <span itemtype=\"http://schema.skype.com/Mention\" itemscope itemid=\"0\">Ada</span>,</p>",
            "<p><b>bold</b> <i>it</i> <s>gone</s> <code>x()</code> &amp; ",
            "<a href=\"https://example.com/a?b=1&amp;c=2\">a link</a></p>",
            "<ul><li>one</li><li>two</li></ul><ol><li>first</li></ol>",
            "<img itemtype=\"http://schema.skype.com/Emoji\" alt=\"😀\" src=\"https://x\">",
            "<img src=\"https://tracker.example/p.gif\">",
            "<script>alert(1)</script><style>p{}</style>",
        );
        let md = html_to_markdown(html);
        assert!(md.starts_with("Hi @Ada,"), "{md}");
        assert!(md.contains("**bold** _it_ ~~gone~~ `x()` & [a link](https://example.com/a?b=1&c=2)"), "{md}");
        assert!(md.contains("- one\n- two") && md.contains("1. first"), "{md}");
        assert!(md.contains('😀'), "{md}");
        assert!(!md.contains("alert") && !md.contains("tracker") && !md.contains("p{}"), "{md}");
        assert_eq!(html_to_markdown("<a href=\"javascript:x\">click</a>"), "click");
        assert_eq!(html_to_markdown("<pre>a\n  b</pre>"), "```\na\n  b\n```");
    }

    fn raw(id: &str, extra: Value) -> Value {
        let mut m = json!({
            "id": id, "messagetype": "RichText/Html", "contenttype": "text", "content": "<p>hello</p>",
            "from": "https://teams.microsoft.com/api/chatsvc/fr/v1/users/ME/contacts/8:orgid:aaa",
            "imdisplayname": "Ada", "originalarrivaltime": "2026-10-20T23:55:21.726Z", "version": id,
            "conversationLink": "https://teams.microsoft.com/api/chatsvc/fr/v1/users/ME/conversations/19:c@thread.v2",
        });
        if let (Value::Object(m), Value::Object(e)) = (&mut m, extra) {
            m.extend(e);
        }
        m
    }

    #[test]
    fn messages_edits_reactions_and_deletions() {
        let d = Directory::default();
        let m = message("19:c@thread.v2", &raw("1792540521726", json!({})), &d).unwrap();
        assert_eq!(m.id, "19:c@thread.v2/1792540521726");
        assert_eq!(m.text.as_deref(), Some("hello"));
        assert_eq!((m.author_id.as_str(), m.author_name.as_deref()), ("8:orgid:aaa", Some("Ada")));
        assert_eq!(m.ts, 1792540521726);
        assert!(!m.pinned);
        let pinned =
            raw("1792540521726", json!({"properties": {"pinned": "{\"creatorId\":\"8:orgid:aaa\",\"pinnedTime\":1}"}}));
        assert!(message("19:c@thread.v2", &pinned, &d).unwrap().pinned);
        let edited = raw(
            "1792540521726",
            json!({"properties": {"edittime": "1792540590172", "emotions": [
                {"key": "like", "users": [{"mri": "8:orgid:aaa", "time": 1, "value": "1"}]},
                {"key": "heart", "users": []},
                {"key": "1f525_fire", "users": [{"mri": "8:orgid:bbb"}]}
            ]}}),
        );
        let m = message("19:c@thread.v2", &edited, &d).unwrap();
        assert_eq!(m.edited_at, Some(1792540590172));
        let reactions: Value = serde_json::from_str(m.reactions.as_deref().unwrap()).unwrap();
        assert_eq!(reactions[":+1:"]["usernames"], json!(["Ada"]));
        assert_eq!(reactions[":fire:"]["usernames"], json!(["8:orgid:bbb"]));
        assert!(reactions.get(":heart:").is_none());
        let gone = raw("1792540521726", json!({"content": "", "properties": {"deletetime": "1792540597454"}}));
        assert!(deleted(&gone) && message("19:c@thread.v2", &gone, &d).is_none());
        let as_string =
            raw("5", json!({"properties": {"emotions": "[{\"key\":\"laugh\",\"users\":[{\"mri\":\"m\"}]}]"}}));
        assert!(message("c", &as_string, &d).unwrap().reactions.unwrap().contains(":laughing:"));
    }

    #[test]
    fn replies_activities_and_skipped_kinds() {
        let d = Directory::default();
        d.remember("8:orgid:bbb", "Bob");
        let reply = raw(
            "20",
            json!({"conversationLink": "https://t/v1/users/ME/conversations/19:ch@thread.tacv2;messageid=10"}),
        );
        assert_eq!(conversation_of(&reply).as_deref(), Some("19:ch@thread.tacv2"));
        assert_eq!(
            conversation_of(&json!({"conversationLink": "https://t/conversations/19%3Ax%40thread.v2"})).as_deref(),
            Some("19:x@thread.v2")
        );
        assert_eq!(
            message("19:ch@thread.tacv2", &reply, &d).unwrap().thread_id.as_deref(),
            Some("19:ch@thread.tacv2/10")
        );
        let root = raw("10", json!({"conversationLink": "https://t/conversations/19:ch@thread.tacv2;messageid=10"}));
        assert_eq!(message("19:ch@thread.tacv2", &root, &d).unwrap().thread_id, None);
        let added = raw(
            "30",
            json!({"messagetype": "ThreadActivity/AddMember", "content": "<addmember><eventtime>1</eventtime><target>8:orgid:bbb</target></addmember>"}),
        );
        let m = message("19:ch@thread.tacv2", &added, &d).unwrap();
        assert_eq!((m.system_type.as_deref(), m.text.as_deref()), (Some("au"), Some("Bob")));
        let group = raw(
            "31",
            json!({"messagetype": "ThreadActivity/AddMember", "content": "<addmember><initiator>8:orgid:aaa</initiator><target>8:orgid:aaa</target><target>8:orgid:bbb</target><target>8:orgid:ccc</target></addmember>"}),
        );
        let m = message("19:g@thread.v2", &group, &d).unwrap();
        assert_eq!((m.system_type.as_deref(), m.text.as_deref()), (Some(CHAT_ADDED), Some("Bob, 8:orgid:ccc")));
        let created = raw(
            "32",
            json!({"messagetype": "ThreadActivity/AddMember", "content": "<addmember><initiator>8:orgid:aaa</initiator><target>8:orgid:aaa</target></addmember>"}),
        );
        assert!(message("19:g@thread.v2", &created, &d).is_none());
        let joined = message("19:ch@thread.tacv2", &created, &d).unwrap();
        assert_eq!((joined.system_type.as_deref(), joined.text.as_deref()), (Some("uj"), None));
        assert!(message("19:aaa_bbb@unq.gbl.spaces", &group, &d).is_none());
        for kind in ["Event/Call", "ThreadActivity/MemberJoined", "Control/Typing"] {
            assert!(message("c", &raw("40", json!({"messagetype": kind})), &d).is_none(), "{kind}");
        }
    }

    #[test]
    fn the_people_a_page_names_that_the_directory_does_not_know() {
        let d = Directory::default();
        d.remember("8:orgid:aaa", "Ada");
        let page = [
            json!({"id": "1", "from": "https://x/contacts/8:orgid:me", "properties": {"emotions": [
                {"key": "like", "users": [{"mri": "8:orgid:bbb"}, {"mri": "8:orgid:aaa"}, {"mri": "8:orgid:me"}]}]}}),
            json!({"id": "2", "messagetype": "ThreadActivity/AddMember", "from": "https://x/contacts/19:c@thread.v2",
                "content": "<addmember><initiator>8:orgid:ccc</initiator><target>8:orgid:ddd</target></addmember>"}),
        ];
        assert_eq!(unknown_people(&page, &d, "8:orgid:me"), ["8:orgid:bbb", "8:orgid:ccc", "8:orgid:ddd"]);
    }

    #[test]
    fn a_call_starts_as_a_join_card_and_its_end_replaces_it() {
        let d = Directory::default();
        let channel = "19:ch@thread.tacv2";
        let start = raw(
            "1792713340033",
            json!({"messagetype": "Event/Call",
                "content": "<partlist alt =\"\"></partlist><callEventType>callStarted</callEventType><callId>c1</callId>",
                "conversationLink": format!("https://t/conversations/{channel};messageid=1792713340033")}),
        );
        let running = message(channel, &start, &d).unwrap();
        assert_eq!(running.id, format!("{channel}/1792713340033"));
        assert_eq!(running.system_type.as_deref(), Some("videoconf"));
        assert_eq!(running.call_id.as_deref(), Some(running.id.as_str()));
        assert_eq!(running.thread_id, None);
        let end = raw(
            "1792713355826",
            json!({"messagetype": "Event/Call",
                "content": "<ended/><partlist count=\"2\"><part><duration>76</duration></part><part><duration>40</duration></part></partlist><callEventType>callEnded</callEventType>",
                "conversationLink": format!("https://t/conversations/{channel};messageid=1792713340033")}),
        );
        let over = message(channel, &end, &d).unwrap();
        assert_eq!(over.id, running.id);
        assert_eq!(over.ts, 1792713340033);
        assert_eq!((over.system_type.as_deref(), over.text.as_deref()), (Some("videoconf-ended"), Some("76")));
        assert_eq!((over.thread_id.clone(), over.call_id.clone()), (None, None));
        assert!(over.updated_at > running.updated_at);
        let csa = json!({"messagetype": "Event/Call", "id": "9", "parentMessageId": "5",
            "originalarrivaltime": "2026-10-22T23:55:55.826Z", "content": "<ended/><callEventType>callEnded</callEventType>"});
        assert_eq!(message(channel, &csa, &d).unwrap().id, format!("{channel}/5"));
    }

    #[test]
    fn call_links_open_the_conversation_and_stay_on_microsoft() {
        let link = channel_link("19:ch@thread.tacv2", "Général", "g-1", "t-1");
        assert_eq!(
            link,
            "https://teams.microsoft.com/l/channel/19:ch@thread.tacv2/G%C3%A9n%C3%A9ral?groupId=g-1&tenantId=t-1"
        );
        assert_eq!(
            chat_link("19:a_b@unq.gbl.spaces", "t-1"),
            "https://teams.microsoft.com/l/chat/19:a_b@unq.gbl.spaces/conversations?tenantId=t-1"
        );
        assert_eq!(
            meetup_link("19:ch@thread.tacv2", "1792769688903", "t-1", "o-1"),
            "https://teams.microsoft.com/l/meetup-join/19%3ach%40thread.tacv2/1792769688903?context=%7B%22Tid%22%3A%22t-1%22%2C%22Oid%22%3A%22o-1%22%7D"
        );
        assert_eq!(object_id("8:orgid:o-1"), Some("o-1"));
        assert_eq!(object_id("8:live:bob"), None);
        for ok in [
            link.as_str(),
            "https://teams.cloud.microsoft/v2/",
            "https://login.microsoftonline.com/common/oauth2/authorize",
            "https://statics.teams.cdn.office.net/x.js",
            "about:blank",
        ] {
            assert!(call_allowed(ok, ""), "{ok}");
        }
        for no in [
            "http://teams.microsoft.com/",
            "https://evil.example/",
            "https://microsoft.com.evil.example/",
            "https://user@teams.microsoft.com/",
            "https://idp.contoso.com/saml",
        ] {
            assert!(!call_allowed(no, ""), "{no}");
        }
    }

    #[test]
    fn reaction_keys_both_ways() {
        assert_eq!(reaction_code("like"), "+1");
        assert_eq!(reaction_code("1f525_fire"), "fire");
        assert_eq!(reaction_key(":thumbsup:").as_deref(), Some("like"));
        assert_eq!(reaction_key("laughing").as_deref(), Some("laugh"));
        assert_eq!(reaction_key("joy").as_deref(), Some("cwl"));
        assert_eq!(reaction_key("cry").as_deref(), Some("cry"));
        assert_eq!(reaction_key("sob").as_deref(), Some("loudlycrying"));
        assert_eq!(reaction_key("slightly_frowning_face").as_deref(), Some("sad"));
        assert_eq!(reaction_code("sad"), "slight_frown");
    }

    #[test]
    fn a_glyph_goes_as_the_first_id_listed_for_it() {
        assert_eq!(reaction_key("slightly_smiling_face").as_deref(), Some("smile"));
        assert_eq!(reaction_key("military_medal").as_deref(), Some("1f396_militarymedal"));
        assert_eq!(reaction_key("thumbsup_tone2").as_deref(), Some("yes-tone2"), "like has no tones, yes has");
        assert_eq!(reaction_code("yes-tone2"), "thumbsup_tone2");
    }

    #[test]
    fn any_emoji_is_sent_as_the_key_teams_lists_for_its_glyph() {
        assert_eq!(reaction_key(":tada:").as_deref(), Some("1f389_partypopper"));
        assert_eq!(reaction_key("rocket").as_deref(), Some("launch"));
        assert_eq!(reaction_key("heavy_check_mark").as_deref(), Some("2714_heavycheckmark"));
        assert_eq!(reaction_code(&reaction_key("tada").unwrap()), "tada");
        assert_eq!(reaction_key("not_an_emoji"), None);
    }

    #[test]
    fn chats_channels_and_read_state() {
        let d = Directory::default();
        let me = "8:orgid:me";
        let chat = json!({
            "id": "19:x@thread.v2", "chatType": "chat", "isOneOnOne": true, "isRead": false,
            "members": [{"mri": me}, {"mri": "8:orgid:bbb"}],
            "consumptionHorizon": {"originalArrivalTime": 100, "timeStamp": 101, "clientMessageId": "1"},
            "lastMessage": {"messageType": "RichText/Html", "content": "<p>yo</p>", "from": "8:orgid:bbb",
                "imDisplayName": "Bob", "composeTime": "2026-10-20T23:55:21.726Z", "id": "1792540521726"},
        });
        let room = chat_room(me, &chat, &d).unwrap();
        assert_eq!((room.kind.as_str(), room.display_name.as_deref()), ("d", Some("Bob")));
        assert_eq!((room.last_message.as_deref(), room.last_message_author.as_deref()), (Some("yo"), Some("Bob")));
        assert_eq!(room.dm_other_uid.as_deref(), Some("8:orgid:bbb"));
        let sub = subscription("19:x@thread.v2", &chat, me, 5, None);
        assert!(sub.alert && sub.unread == 1 && sub.open && sub.last_seen == Some(100));
        let mut mine = chat.clone();
        mine["isLastMessageFromMe"] = json!(true);
        assert!(!subscription("r", &mine, me, 5, None).alert);
        let meeting =
            json!({"id": "19:m@thread.v2", "chatType": "meeting", "title": "Standup", "isRead": true, "hidden": true});
        let room = chat_room(me, &meeting, &d).unwrap();
        assert_eq!((room.kind.as_str(), room.name.as_deref()), ("p", Some("Standup")));
        assert!(!subscription("r", &meeting, me, 5, None).open);
        let channel = json!({"id": "19:g@thread.tacv2", "displayName": "General", "isMessageRead": true, "channelType": "Standard"});
        assert_eq!(channel_room(&channel, None, &d).unwrap().kind, "c");
        let sub = subscription("19:g@thread.tacv2", &channel, me, 5, Some(("team", "Ops")));
        assert_eq!((sub.group_name.as_deref(), sub.alert), (Some("Ops"), false));
    }

    #[test]
    fn chats_only_the_chat_service_lists_take_the_aggregator_shape() {
        let d = Directory::default();
        let last = json!({"id": "1792540521726", "messagetype": "RichText/Html", "content": "<p>yo</p>",
            "from": "https://t/v1/users/ME/contacts/8:orgid:bbb", "imdisplayname": "Bob",
            "composetime": "2026-10-20T23:55:21.726Z"});
        let one = json!({"id": "19:aaa_bbb@unq.gbl.spaces", "threadProperties": {}, "lastMessage": last,
            "properties": {"consumptionhorizon": "1792540500000;1792540500001;42"}});
        let chat = listed_chat(&one).unwrap();
        assert_eq!(chat["members"], json!([{"mri": "8:orgid:aaa"}, {"mri": "8:orgid:bbb"}]));
        assert_eq!(horizon(&chat), Some(1792540500000));
        let room = chat_room("8:orgid:aaa", &chat, &d).unwrap();
        assert_eq!((room.kind.as_str(), room.display_name.as_deref()), ("d", Some("Bob")));
        assert_eq!(room.dm_other_uid.as_deref(), Some("8:orgid:bbb"));
        assert!(subscription("19:aaa_bbb@unq.gbl.spaces", &chat, "8:orgid:aaa", 5, None).alert);
        let group = json!({"id": "19:g@thread.v2", "threadProperties": {"topic": "Point infra", "threadType": "chat"}, "lastMessage": last});
        assert_eq!(listed_chat(&group).unwrap()["title"], "Point infra");
        let meeting =
            json!({"id": "19:meeting_x@thread.v2", "threadProperties": {"threadType": "meeting"}, "lastMessage": last});
        assert_eq!(listed_chat(&meeting).unwrap()["chatType"], "meeting");
        for skipped in [
            json!({"id": "19:c@thread.tacv2", "lastMessage": last}),
            json!({"id": "19:s@thread.v2", "threadProperties": {"threadType": "space"}, "lastMessage": last}),
            json!({"id": "48:calllogs", "lastMessage": last}),
            json!({"id": "19:empty@thread.v2", "threadProperties": {}}),
        ] {
            assert!(listed_chat(&skipped).is_none(), "{skipped}");
        }
    }

    #[test]
    fn my_chat_with_myself_is_listed_under_my_name() {
        let d = Directory::default();
        d.remember("8:orgid:me", "Me Myself");
        let last = json!({"messagetype": "RichText/Html", "content": "<p>todo</p>", "id": "1797000000000",
            "from": "https://x/v1/users/ME/contacts/8:orgid:me", "imdisplayname": "Me Myself"});
        let listed = json!({"id": "48:notes", "type": "Conversation", "lastMessage": last,
            "threadProperties": {"threadType": "streamofnotes", "productThreadType": "StreamOfNotes",
                "originalThreadId": "19:teamsstream_notes_x@thread.v2"}});
        let chat = listed_chat(&listed).unwrap();
        let room = chat_room("8:orgid:me", &chat, &d).unwrap();
        assert_eq!((room.rid.as_str(), room.kind.as_str()), ("48:notes", "d"));
        assert_eq!(room.display_name.as_deref(), Some("Me Myself"));
        assert_eq!(room.dm_other_uid.as_deref(), Some("8:orgid:me"));
        let pushed =
            json!({"conversationLink": "https://x/v1/users/ME/conversations/19:teamsstream_notes_x@thread.v2"});
        assert_eq!(conversation_of(&pushed).as_deref(), Some("48:notes"));
    }

    #[test]
    fn a_hidden_chat_shows_again_once_it_has_a_message() {
        let last = json!({"messageType": "RichText/Html", "content": "<p>yo</p>", "id": "1"});
        let hidden = json!({"id": "19:x@thread.v2", "hidden": true, "lastMessage": last});
        assert!(subscription("19:x@thread.v2", &hidden, "me", 5, None).open);
        let silent = json!({"id": "19:x@thread.v2", "hidden": true});
        assert!(!subscription("19:x@thread.v2", &silent, "me", 5, None).open);
        let gone = json!({"id": "19:x@thread.v2", "isConversationDeleted": true, "lastMessage": last});
        assert!(!subscription("19:x@thread.v2", &gone, "me", 5, None).open);
    }

    #[test]
    fn a_post_shows_its_subject_as_a_title_an_edit_leaves_out() {
        let d = Directory::default();
        let post = raw(
            "10",
            json!({"properties": {"subject": "Des failles php &amp; co"}, "content": "<p>https://x.example</p>"}),
        );
        let m = message("19:ch@thread.tacv2", &post, &d).unwrap();
        assert_eq!(m.text.as_deref(), Some("**Des failles php & co**\n\nhttps://x.example"));
        assert_eq!(without_subject(&post, "**Des failles php & co**\n\nfixed"), "fixed");
        assert_eq!(without_subject(&raw("11", json!({})), "**bold** start"), "**bold** start");
        let blank = raw("12", json!({"properties": {"subject": "  "}}));
        assert_eq!(message("c", &blank, &d).unwrap().text.as_deref(), Some("hello"));
        let channel = json!({"id": "19:ch@thread.tacv2", "lastMessage": {"messageType": "RichText/Html",
            "content": "<p>link</p>", "subject": "Faille Gitlab", "composeTime": "2026-10-20T23:55:21.726Z", "id": "1"}});
        assert_eq!(
            channel_room(&channel, None, &d).unwrap().last_message.as_deref(),
            Some("**Faille Gitlab**\n\nlink")
        );
    }

    #[test]
    fn channels_carry_their_team_and_are_favorites_only_when_pinned() {
        let d = Directory::default();
        let general = json!({"id": "19:g@thread.tacv2", "isFavorite": true});
        let room = channel_room(&general, Some("Tech"), &d).unwrap();
        assert_eq!((room.name.as_deref(), room.display_name.as_deref()), (Some("General"), Some("Tech · General")));
        let team = Some(("team", "Tech"));
        assert!(!subscription("19:g@thread.tacv2", &general, "me", 5, team).favorite, "shown, not starred");
        let pinned = json!({"id": "19:p@thread.tacv2", "displayName": "Ops", "isPinned": true});
        assert!(subscription("19:p@thread.tacv2", &pinned, "me", 5, team).favorite);
        let starred_chat = json!({"id": "19:x@thread.v2", "isFavorite": true});
        assert!(subscription("19:x@thread.v2", &starred_chat, "me", 5, None).favorite);
    }

    #[test]
    fn channels_never_opened_or_ending_on_an_event_are_read() {
        let me = "8:orgid:me";
        let team = Some(("team", "Ops"));
        let text = json!({"messageType": "RichText/Html", "content": "<p>yo</p>", "from": "8:orgid:bbb",
            "composeTime": "2026-10-20T23:55:21.726Z", "id": "1792540521726"});
        let never_opened = json!({"id": "19:g@thread.tacv2", "lastMessage": text});
        assert!(!subscription("19:g@thread.tacv2", &never_opened, me, 5, team).alert);
        assert!(
            subscription("19:x@thread.v2", &never_opened, me, 5, None).alert,
            "a chat with no horizon stays unread"
        );
        let seen_before = json!({"id": "19:g@thread.tacv2", "lastMessage": text,
            "consumptionHorizon": {"originalArrivalTime": 1792540500000_i64}});
        assert!(subscription("19:g@thread.tacv2", &seen_before, me, 5, team).alert);
        let mut event = seen_before.clone();
        event["lastMessage"]["messageType"] = json!("ThreadActivity/MemberJoined");
        assert!(!subscription("19:g@thread.tacv2", &event, me, 5, team).alert);
        let mut read = seen_before.clone();
        assert_eq!(last_id(&read), Some(1792540521726));
        read_up_to(&mut read, 1792540521726);
        assert!(!subscription("19:g@thread.tacv2", &read, me, 5, team).alert);
        assert_eq!(horizon(&read), Some(1792540521726));
        read_up_to(&mut read, 1);
        assert_eq!(horizon(&read), Some(1792540521726), "never marked backwards");
    }

    #[test]
    fn a_push_names_its_conversation_in_every_form_teams_gives() {
        for resource in [
            json!({"id": "19:a@thread.v2"}),
            json!({"id": "1", "conversationLink": "https://x/v1/users/ME/conversations/19:a@thread.v2;messageid=5"}),
            json!({"id": "1", "conversationLink": "https://x/v1/threads/19%3Aa%40thread.v2/x"}),
            json!({"id": "1", "conversationid": "19:a@thread.v2;messageid=5"}),
        ] {
            assert_eq!(conversation_of(&resource).as_deref(), Some("19:a@thread.v2"), "{resource}");
        }
        assert_eq!(conversation_of(&json!({"id": "1", "conversationLink": "https://x/v1/users/ME"})), None);
        assert_eq!(conversation_of(&json!({"id": "1"})), None);
    }

    #[test]
    fn the_state_a_push_carries_moves_only_what_it_names() {
        let mut entry = json!({"id": "19:g@thread.v2", "title": "Before", "isRead": false,
            "consumptionHorizon": {"originalArrivalTime": 100}, "members": [{"mri": "8:orgid:a"}]});
        let nothing = json!({"id": "19:g@thread.v2", "properties": {"consumptionhorizon": "50;1;50"}});
        assert!(!apply_state(&mut entry, &nothing), "a horizon never moves back");
        let change = json!({"threadProperties": {"topic": "R &amp; D"}, "properties": {
            "consumptionhorizon": "300;1;300", "consumptionHorizonBookmark": "299;5;299"}});
        assert!(apply_state(&mut entry, &change));
        assert_eq!((entry["title"].as_str(), horizon(&entry)), (Some("R & D"), Some(300)));
        assert!(entry.get("isRead").is_none() && marked_unread(&entry));
        assert_eq!(entry["members"][0]["mri"], "8:orgid:a");
        assert!(unread_again(&entry, 300));
        read_up_to(&mut entry, 300);
        assert!(!unread_again(&entry, 300));
        apply_state(&mut entry, &json!({"properties": {"consumptionHorizonBookmark": "299;5;299"}}));
        apply_state(&mut entry, &json!({"properties": {"consumptionHorizonBookmark": "0;6;0"}}));
        assert!(!marked_unread(&entry));
    }

    #[test]
    fn a_chat_hidden_by_its_dates_comes_back_with_a_newer_message() {
        let shown = |hidden: &str, last: &str| {
            let entry = json!({"id": "19:g@thread.v2", "hidden": true, "hiddenTime": hidden, "isRead": true,
                "lastMessage": {"messageType": "Text", "content": "x", "composeTime": last, "id": "1"}});
            subscription("19:g@thread.v2", &entry, "8:me", 0, None).open
        };
        assert!(!shown("2026-10-21T10:00:00Z", "2026-10-20T10:00:00Z"));
        assert!(shown("2026-10-20T10:00:00Z", "2026-10-21T10:00:00Z"));
        assert!(shown("1970-01-01T00:00:00Z", "2026-10-21T10:00:00Z"));
    }

    #[test]
    fn a_message_without_text_can_be_given_one() {
        assert_eq!(reply_html(&json!({"messagetype": "RichText/Html", "content": ""})).as_deref(), Some(""));
        assert_eq!(reply_html(&json!({"messagetype": "RichText/Html"})), None);
    }

    #[test]
    fn hidden_channels_and_flags_with_nothing_to_read_are_read() {
        let me = "8:orgid:me";
        let team = Some(("team", "ID Capture"));
        // Probe of the stuck channels (2026-10-28): Teams' own flag says
        // unread, but there is no last message and no horizon.
        let flagged = json!({"id": "19:alerts@thread.tacv2", "isMessageRead": false, "isFavorite": true});
        assert!(!subscription("19:alerts@thread.tacv2", &flagged, me, 5, team).alert);
        let text = json!({"messageType": "RichText/Html", "content": "<p>yo</p>", "from": "8:orgid:bbb",
            "composeTime": "2026-10-20T23:55:21.726Z", "id": "1792540521726"});
        let shown = json!({"id": "19:hello@thread.tacv2", "isMessageRead": false, "isFavorite": true,
            "lastMessage": text, "consumptionHorizon": {"originalArrivalTime": 1792540500000_i64}});
        assert!(subscription("19:hello@thread.tacv2", &shown, me, 5, team).alert);
        let mut hidden = shown.clone();
        hidden["isFavorite"] = json!(false);
        assert!(!subscription("19:hello@thread.tacv2", &hidden, me, 5, team).alert, "hidden from the team list");
        let chat = json!({"id": "19:x@thread.v2", "isRead": false, "isFavorite": false, "lastMessage": text});
        assert!(subscription("19:x@thread.v2", &chat, me, 5, None).alert, "a chat's isFavorite is a star");
    }

    #[test]
    fn a_channel_named_after_its_team_is_not_prefixed_twice() {
        assert_eq!(qualified_name("Tech", "Tech - GED"), "Tech - GED");
        assert_eq!(qualified_name("Tech", "tech · ops"), "tech · ops");
        assert_eq!(qualified_name("Tech", "Technology"), "Tech · Technology");
        assert_eq!(qualified_name("Tech", "General"), "Tech · General");
    }

    #[test]
    fn a_chat_is_named_after_its_people_not_its_bots() {
        let me = "8:orgid:me";
        let d = Directory::default();
        d.remember("8:orgid:micael", "Micael GONZALEZ");
        let chat = json!({"id": "19:c@thread.v2", "isOneOnOne": false, "chatType": "chat", "members": [
            {"mri": me}, {"mri": "8:orgid:micael"}, {"mri": "28:512b84d2-5840-45d6-8d01-5f073836d039"}]});
        let room = chat_room(me, &chat, &d).unwrap();
        assert_eq!(room.display_name.as_deref(), Some("Micael GONZALEZ"));
        assert_eq!(room.kind, "d");
        assert_eq!(room.dm_other_uid.as_deref(), Some("8:orgid:micael"), "me and one person");
        let group = json!({"id": "19:g@thread.v2", "chatType": "chat", "members": [
            {"mri": me}, {"mri": "8:orgid:micael"}, {"mri": "8:orgid:unknown"}]});
        let room = chat_room(me, &group, &d).unwrap();
        assert_eq!(room.display_name.as_deref(), Some("Micael GONZALEZ"), "an unknown name is left out");
        assert!(room.dm_other_uid.is_none());
    }

    #[test]
    fn reaction_keys_show_as_standard_shortcodes() {
        assert_eq!(reaction_code("like"), "+1");
        assert_eq!(reaction_code("loudlycrying"), "sob");
        assert_eq!(reaction_code("smilerobot"), "robot");
        assert_eq!(reaction_code("1f62d_loudlycrying"), "sob");
        assert_eq!(reaction_code("1f44d-1f3fb_thumbsuplight"), rv_provider::emoji::shortcode("👍🏻").unwrap());
        assert_eq!(reaction_code("launch"), "rocket");
        assert_eq!(reaction_code("1f44b_wavinghand-tone1"), rv_provider::emoji::shortcode("👋🏻").unwrap());
        assert_eq!(reaction_code("yes-tone3"), rv_provider::emoji::shortcode("👍🏽").unwrap());
        assert_eq!(reaction_code("zzzunknown"), "zzzunknown");
    }

    #[test]
    fn every_listed_emoticon_shows_as_a_standard_shortcode() {
        assert_eq!(reaction_code("1f396_militarymedal"), "military_medal");
        assert_eq!(reaction_code("1f385_fatherchristmas"), "santa");
        assert_eq!(reaction_code("2620_skullandcrossbones"), rv_provider::emoji::shortcode("\u{2620}").unwrap());
        let unresolved: Vec<&str> = EMOTICONS
            .lines()
            .filter_map(|line| line.split('\t').next())
            .filter(|id| {
                let code = reaction_code(id);
                rv_provider::emoji::unicode(&code).is_none() && code.is_ascii()
            })
            .collect();
        assert!(unresolved.is_empty(), "{unresolved:?}");
        let fistbump = reaction_code("fistbump");
        assert_eq!(fistbump, "\u{1F91C}\u{1F91B}", "a glyph with no shortcode shows as itself");
        assert_eq!(reaction_key(&fistbump).as_deref(), Some("fistbump"));
    }

    #[test]
    fn a_message_teams_blocked_for_its_file_type_names_the_file() {
        let d = Directory::default();
        let url = "https://tenant-my.sharepoint.com/personal/someone/Documents/Microsoft%20Teams%20Chat%20Files/Plugin%20Installer.exe";
        let raw = json!({
            "id": "1797428596596", "messagetype": "RichText/Html", "contenttype": "Text", "content": "",
            "from": "https://x/v1/users/ME/contacts/8:orgid:me", "imdisplayname": "Me",
            "originalarrivaltime": "2026-12-18T13:43:16.596Z", "version": "1797428598592",
            "properties": {
                "edittime": 1797428597619_i64,
                "atp": json!([{"URL": url, "Sdata": "x", "Xsdata": "y"}]).to_string(),
                "policyViolation": {"dlpAction": 2, "state": 1, "verdictDetails": 0, "violationType": "wft",
                    "justificationText": "LinkScannerViolationHandler", "genericStreamItemId": 1797428597332_i64},
            },
        });
        let m = message("19:c@thread.v2", &raw, &d).unwrap();
        assert_eq!(m.system_type.as_deref(), Some("rv-blocked-file"));
        assert_eq!(m.text.as_deref(), Some("Plugin Installer.exe"));
        assert_eq!(m.edited_at, None, "shown as the notice, not as an empty edited message");
        assert_eq!(m.updated_at, 1797428598592);
        let mut other = raw.clone();
        other["properties"]["policyViolation"] = json!(json!({"dlpAction": 2, "violationType": "dlp"}).to_string());
        other["properties"]["atp"] = Value::Null;
        let m = message("19:c@thread.v2", &other, &d).unwrap();
        assert_eq!((m.system_type.as_deref(), m.text), (Some("rv-blocked"), None));
    }

    #[test]
    fn the_file_types_teams_blocks_by_default_are_known_before_sending() {
        assert_eq!(blocked_extension("Plugin Installer.EXE").as_deref(), Some("exe"));
        assert_eq!(blocked_extension("setup.msi").as_deref(), Some("msi"));
        assert_eq!(blocked_extension("notes.txt"), None);
        assert_eq!(blocked_extension("exe"), None);
    }

    #[test]
    fn a_tenant_emoji_shows_by_its_name() {
        assert_eq!(reaction_code("ah;0-frc-d4-e1a59bfdaa5fe385ceb4970dad4a5a1e"), "ah");
        assert_eq!(reaction_code("likeWithFaceMSER"), "likeWithFaceMSER");
    }

    #[test]
    fn a_reply_is_sent_as_the_quote_teams_reads_back() {
        let rid = "19:c@thread.v2";
        let link = permalink(rid, "1792500000000");
        let text = format!("[ ]({link}) bien vu");
        assert_eq!(reply_target(rid, &text), Some(("1792500000000".to_owned(), "bien vu")));
        assert_eq!(reply_target("19:other@thread.v2", &text), None);
        assert_eq!(reply_target(rid, "[ ](https://example.org/1) hi"), None);
        assert_eq!(reply_target(rid, "plain"), None);
        let original = json!({"id": "1792500000000", "from": "https://x/v1/users/ME/contacts/8:orgid:marc",
            "imdisplayname": "Marc <B>", "content": "<p>Je suis <b>outré</b></p>"});
        let quote = reply_quote(&original, &Directory::default()).unwrap();
        let row = json!({"messageId": "1792500000000", "sender": "8:orgid:marc", "time": 1792500000000_i64});
        assert_eq!(quoted_row(&original), Some(row));
        let converted = convert(&format!("{quote}<p>bien vu</p>"), &[]);
        assert_eq!(converted.text, "bien vu");
        assert_eq!(converted.quotes.len(), 1);
        assert_eq!(converted.quotes[0].id.as_deref(), Some("1792500000000"));
        assert_eq!(converted.quotes[0].author.as_deref(), Some("Marc <B>"));
        assert_eq!(converted.quotes[0].author_mri.as_deref(), Some("8:orgid:marc"));
        assert_eq!(converted.quotes[0].text, "Je suis outré");
    }

    #[test]
    fn a_reply_quote_is_set_apart_and_the_text_after_it_trimmed() {
        let html = concat!(
            r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="1792500000000">"#,
            r#"<strong itemprop="mri" itemid="8:orgid:marc">Marc-Etienne BARRUT</strong>"#,
            r#"<span itemprop="time" itemid="1792500000000"></span>"#,
            r#"<p itemprop="preview">Je suis outré</p></blockquote>"#,
            r#"<p>&nbsp; Je m'en doute. J'espère que tu t'en remettras</p>"#
        );
        let converted = convert(html, &[]);
        assert_eq!(converted.text, "Je m'en doute. J'espère que tu t'en remettras");
        assert_eq!(
            converted.quotes,
            vec![Quoted {
                id: Some("1792500000000".into()),
                author: Some("Marc-Etienne BARRUT".into()),
                author_mri: Some("8:orgid:marc".into()),
                ts: Some(1792500000000),
                text: "Je suis outré".into(),
                ..Default::default()
            }]
        );
        let d = Directory::default();
        let m = message("19:c@thread.v2", &raw("1792600000000", json!({"content": html})), &d).unwrap();
        let quotes: Value = serde_json::from_str(m.attachments.as_deref().unwrap()).unwrap();
        assert_eq!(quotes[0]["author_name"], "Marc-Etienne BARRUT");
        assert_eq!(quotes[0]["text"], "Je suis outré");
        assert_eq!(quotes[0]["message_link"], permalink("19:c@thread.v2", "1792500000000"));
    }

    #[test]
    fn a_group_mention_keeps_its_whole_name() {
        let span = |item: u8, word: &str| {
            format!(r#"<span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="{item}">{word}</span>"#)
        };
        let html = format!(
            "<p>{}&nbsp;Bonjour à tous,</p><p>{}&nbsp;{} hello</p>",
            span(0, "Tout le monde"),
            span(1, "ID"),
            span(2, "Capture")
        );
        let team = "19:0123456789abcdef@thread.tacv2";
        let mentions = json!([
            {"itemid": 0, "mri": "19:c@thread.v2", "mentionType": "everyone", "displayName": "Tout le monde"},
            {"itemid": 1, "mri": team, "mentionType": "team", "displayName": "ID"},
            {"itemid": 2, "mri": team, "mentionType": "team", "displayName": "Capture"},
        ]);
        let raw = raw("1792600000001", json!({"content": html, "properties": {"mentions": mentions.to_string()}}));
        let d = Directory::default();
        let text = message("19:c@thread.v2", &raw, &d).unwrap().text.unwrap();
        assert_eq!(text, "@\u{2060}Everyone\u{2060} Bonjour à tous,\n@\u{2060}ID Capture\u{2060} hello");
        assert_eq!(d.editable(&text), "@Everyone Bonjour à tous,\n@ID Capture hello");
        assert!(!d.known(team));
    }

    #[test]
    fn a_mention_spelled_one_span_per_word_is_one_mention() {
        let html = concat!(
            r#"<p>bien vu. <span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="0">Marc-Etienne</span>"#,
            r#"&nbsp;<span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="1">BARRUT</span> pour action</p>"#,
            r#"<p><span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="2">Olivier</span> "#,
            r#"<span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="3">DAUMIN</span> pour info</p>"#
        );
        let marc = "8:orgid:f1c9871e-4fe6-43b1-aa6f-5151f41cb073";
        let olivier = "8:orgid:0a7c1d02-1111-2222-3333-444455556666";
        let mentions = json!([
            {"@type": "http://schema.skype.com/Mention", "itemid": 0, "mri": marc, "mentionType": "person", "displayName": "Marc-Etienne"},
            {"@type": "http://schema.skype.com/Mention", "itemid": 1, "mri": marc, "mentionType": "person", "displayName": "BARRUT"},
            {"@type": "http://schema.skype.com/Mention", "itemid": 2, "mri": olivier, "mentionType": "person", "displayName": "Olivier"},
            {"@type": "http://schema.skype.com/Mention", "itemid": 3, "mri": olivier, "mentionType": "person", "displayName": "DAUMIN"},
        ]);
        let raw = raw("1792600000001", json!({"content": html, "properties": {"mentions": mentions.to_string()}}));
        let d = Directory::default();
        let m = message("19:c@thread.v2", &raw, &d).unwrap();
        assert_eq!(
            m.text.as_deref(),
            Some(
                "bien vu. @f1c9871e-4fe6-43b1-aa6f-5151f41cb073 pour action\n@0a7c1d02-1111-2222-3333-444455556666 pour info"
            )
        );
        assert_eq!(d.by_token("f1c9871e-4fe6-43b1-aa6f-5151f41cb073").as_deref(), Some("Marc-Etienne BARRUT"));
        assert_eq!(d.mri_of_token("0a7c1d02-1111-2222-3333-444455556666").as_deref(), Some(olivier));
        assert_eq!(
            spell_mentions(m.text.as_deref().unwrap(), |t| d.by_token(t)),
            "bien vu. @Marc-Etienne BARRUT pour action\n@Olivier DAUMIN pour info"
        );
        assert_eq!(html_to_markdown(html), "bien vu. @Marc-Etienne BARRUT pour action\n@Olivier DAUMIN pour info");
    }

    #[test]
    fn a_stale_snapshot_chat_catches_up_with_the_chat_service() {
        let me = "8:orgid:me";
        let rid = "19:me_other@unq.gbl.spaces";
        let stale = json!({
            "id": rid, "isRead": true, "consumptionHorizon": {"originalArrivalTime": 100},
            "lastMessage": {"id": "100", "content": "Ah", "from": "8:orgid:other", "messageType": "Text"},
        });
        let said = |id: &str, seen: i64| {
            json!({
                "id": rid, "consumptionHorizon": {"originalArrivalTime": seen},
                "lastMessage": {"id": id, "content": "new", "from": "8:orgid:other", "messageType": "Text"},
            })
        };

        let mut entry = stale.clone();
        catch_up_listed(&mut entry, &said("300", 100));
        assert_eq!(entry["lastMessage"]["content"], "new");
        assert!(entry.get("isRead").is_none(), "the snapshot's flag no longer speaks for it");
        assert_eq!(subscription(rid, &entry, me, 0, None).unread, 1, "unread past the horizon");

        let mut entry = stale.clone();
        catch_up_listed(&mut entry, &said("300", 300));
        assert_eq!(subscription(rid, &entry, me, 0, None).unread, 0, "read elsewhere up to it");

        let mut entry = stale.clone();
        catch_up_listed(&mut entry, &said("50", 50));
        assert_eq!(entry, stale, "an older copy changes nothing");
    }

    #[test]
    fn a_lagging_list_never_rewinds_a_last_message() {
        let held = json!({"lastMessage": {"id": "1793600000200", "content": "new"}, "isRead": false});
        let listed =
            json!({"lastMessage": {"id": "1793600000100", "content": "old"}, "isRead": true, "displayName": "x"});
        assert!(newer_last(&held, &listed));
        let merged = keep_newer_last(&held, listed.clone());
        assert_eq!(merged["lastMessage"]["content"], "new");
        assert_eq!(merged["isRead"], false);
        assert_eq!(merged["displayName"], "x");
        let fresher = json!({"lastMessage": {"id": "1793600000300", "content": "newest"}, "isRead": true});
        assert_eq!(keep_newer_last(&held, fresher)["lastMessage"]["content"], "newest");
        let timed = |t: &str| json!({"lastMessage": {"composeTime": t}});
        assert!(newer_last(&timed("2026-11-06T10:00:01Z"), &timed("2026-11-06T10:00:00Z")));
        assert!(!newer_last(&json!({}), &timed("2026-11-06T10:00:00Z")));
    }

    #[test]
    fn a_one_on_one_id_ignores_the_case_a_search_spells() {
        let lower = one_on_one_id("8:orgid:aaaa", "8:orgid:bbbb").unwrap();
        assert_eq!(one_on_one_id("8:orgid:aaaa", "8:orgid:BBBB").as_deref(), Some(lower.as_str()));
        assert_eq!(one_on_one_id("8:orgid:AAAA", "8:orgid:aaaa"), None);
    }

    #[test]
    fn html_layout_whitespace_never_starts_a_line() {
        let html = "<p>Réponse de Cloud Temple :<br>\n  Après vérification,&nbsp; rien</p>\n  <p>  Fin</p>";
        assert_eq!(html_to_markdown(html), "Réponse de Cloud Temple :\nAprès vérification, rien\nFin");
        assert_eq!(html_to_markdown("<p>a <b>b</b> c</p>"), "a **b** c");
        assert_eq!(html_to_markdown("<pre><code>  x\n    y</code></pre>"), "```\n  x\n    y\n```");
    }

    #[test]
    fn blocks_of_a_post_stay_apart() {
        for (html, text) in [
            ("<h1>Title</h1><p>x</p>", "# Title\nx"),
            ("<p>a</p><h2><strong>T</strong></h2><h3>S</h3><p>b</p>", "a\n## T\n### S\nb"),
            ("<p>a</p><h1>&nbsp;</h1><p>b</p>", "a\n\nb"),
            ("<p>a</p>\r\n<ul>\r\n<li>k</li></ul>\r\n<p>b</p>", "a\n\n- k\n\nb"),
            ("<ul><li><p>a</p></li><li><p>b</p></li></ul>", "- a\n- b"),
            ("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>", "- a\n  - b\n- c"),
            ("<blockquote><p>a</p><p>b</p></blockquote><p>c</p>", "> a\n> b\n\nc"),
            ("<blockquote><p>open", "> open"),
            ("<table><tr><td><h2>T</h2></td><td>u</td></tr></table>", "| T | u |\n| --- | --- |"),
        ] {
            assert_eq!(html_to_markdown(html), text, "{html}");
        }
    }

    #[test]
    fn html_tables_become_pipe_tables() {
        let html = "<p>Config :</p><table itemprop=\"copy-paste-table\"><tbody>\
            <tr><td><p></p></td><td><p><strong>Valeur</strong></p></td><td><p>Où</p></td></tr>\
            <tr><td><p><code>KEYCLOAK_URL</code></p></td><td><p><a href=\"https://auth.example/auth\">https://auth.example/auth</a></p></td>\
            <td><p>values ou ConfigMap<br>(pas secret)</p></td></tr>\
            <tr><td><p>A|B</p></td><td><p>x</p></td></tr>\
            </tbody></table><p>Fin</p>";
        assert_eq!(
            html_to_markdown(html),
            "Config :\n\n|  | **Valeur** | Où |\n| --- | --- | --- |\n\
             | `KEYCLOAK_URL` | https://auth.example/auth | values ou ConfigMap (pas secret) |\n\
             | A\\|B | x |  |\n\nFin"
        );
        let nested = "<table><tr><td>a<table><tr><td>b</td><td>c</td></tr></table></td><td>d</td></tr></table>";
        assert_eq!(html_to_markdown(nested), "| a b c | d |\n| --- | --- |");
        assert_eq!(html_to_markdown("<table><tr><td>open"), "| open |\n| --- |");
    }

    #[test]
    fn a_giphy_gif_is_an_image_with_its_link() {
        let gif = "https://media4.giphy.com/media/abc/giphy.gif";
        let raw = json!({"messagetype": "RichText/Html", "content": format!(
            "<p><img alt=\"Sent a GIF\" src=\"{gif}\" itemtype=\"http://schema.skype.com/Giphy\" width=\"200\" height=\"150\"></p>"
        )});
        let found: Vec<Value> = serde_json::from_str(&file_attachments(&raw).unwrap()).unwrap();
        assert_eq!(found[0]["image_url"], json!(gif));
        assert_eq!(found[0]["title_link"], json!(gif));
        assert_eq!(found[0]["image_dimensions"], json!({"width": 200, "height": 150}));
        assert!(
            media::is_giphy("https://i.giphy.com/x.gif") && !media::is_giphy("https://giphy.com.evil.example/x.gif")
        );
    }
}
