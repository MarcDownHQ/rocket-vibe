//! Bot cards: a `RichText/Media_Card` message (Workflows, connectors, bots)
//! carries its Bot Framework activity base64 in `<Swift b64="…">`, and any
//! other message its cards in `properties.cards`. They become the Rocket.Chat
//! card attachments the apps draw: a title, markdown text, fields, links, a
//! color; a card nobody here knows still shows its words and its links.
use base64::Engine;
use serde_json::{Map, Value, json};

use crate::entities::decode;
use crate::html::{attribute, element_end, is_item, next_tag};
use crate::{media, translate};

/// What a card shows when it holds no word of its own.
const UNNAMED: &str = "Card";

/// A `RichText/Media_Card` message's text and cards; None when its payload
/// cannot be read.
pub(crate) fn activity(content: &str) -> Option<(String, Vec<Value>)> {
    let activity = payload(content)?;
    let words = text(&activity, "text").map(|t| {
        let html = text(&activity, "textFormat").is_some_and(|f| f.eq_ignore_ascii_case("xml"));
        if html { translate::html_to_markdown(t) } else { named(t) }
    });
    let cards = items(activity.get("attachments"))
        .filter_map(|a| card(text(a, "contentType").unwrap_or_default(), a.get("content")?))
        .collect();
    Some((words.unwrap_or_default(), cards))
}

fn payload(content: &str) -> Option<Value> {
    let Some(at) = content.find("b64=\"") else {
        let json = &content[content.find('{')?..=content.rfind('}')?];
        return serde_json::from_str(json).or_else(|_| serde_json::from_str(&decode(json))).ok();
    };
    let at = at + 5;
    let end = at + content[at..].find('"')?;
    let b64: String = content[at..end].chars().filter(|c| !c.is_whitespace() && *c != '=').collect();
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The cards a message's `properties.cards` carry (a JSON string or an array),
/// `shown` being the text they stand beside: the card of a link's preview is
/// left out, the apps drawing that preview themselves, and a Loop component
/// whose link the text already holds.
pub(crate) fn listed(rows: &[Value], shown: &str) -> Vec<Value> {
    let ours = |row: &&Value| {
        !(text(row, "cardClientId").is_some_and(|id| id.starts_with("app-preview-card-")) && shown.contains("https://"))
    };
    rows.iter()
        .filter(ours)
        .filter_map(|row| {
            let content = whole(row.get("content")?);
            if let Some(url) = text(&content, "componentUrl").filter(|url| url.starts_with("https://")) {
                let page = url.split(['?', '#']).next().unwrap_or(url);
                return (!shown.contains(page)).then(|| json!({ "title": "Loop component", "title_link": url }));
            }
            card(text(row, "contentType").unwrap_or_default(), &content)
        })
        .collect()
}

/// A card's content, which may be written as a JSON string.
fn whole(content: &Value) -> Value {
    content.as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| content.clone())
}

fn card(kind: &str, content: &Value) -> Option<Value> {
    let content = &whole(content);
    let mut out = Card::default();
    match kind.trim_start_matches("application/vnd.microsoft.").trim_start_matches("teams.") {
        "card.adaptive" => {
            out.walk(content.get("body"));
            out.actions(content.get("actions"));
            if out.is_empty() {
                out.line(text(content, "fallbackText"), false);
            }
        }
        "card.hero" | "card.thumbnail" => out.hero(content),
        "card.o365connector" => out.connector(content),
        "card.audio" => {
            let url = items(content.get("media")).find_map(|m| text(m, "url"))?;
            if media::object_view(url).is_some() {
                return Some(media::audio(url));
            }
            out.any(content);
            out.links.extend(link(Some(media::VOICE), Some(url)));
        }
        _ => {
            if let Some(gif) = gif(content) {
                return Some(gif);
            }
            out.any(content);
        }
    }
    Some(out.finish())
}

/// A Tenor GIF, a card of nothing but `{dimensions, images: [{url, alt}]}`.
fn gif(content: &Value) -> Option<Value> {
    let picture = items(content.get("images")).next()?;
    let size = |key: &str| content.pointer(&format!("/dimensions/{key}")).and_then(Value::as_i64);
    let url = text(picture, "url").filter(|url| url.starts_with("https://"))?;
    if size("width").is_none() || text(content, "title").or_else(|| text(content, "text")).is_some() {
        return None;
    }
    let mut out = media::image(url, Some(text(picture, "alt").unwrap_or("GIF")), size("width"), size("height"));
    out["title_link"] = json!(url);
    Some(out)
}

/// A card's words with each mention, `<at>` or Skype's span, as `@name`.
fn named(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut from = 0;
    while let Some(tag) = next_tag(words, from) {
        out.push_str(&words[from..tag.start]);
        if !tag.closing && (tag.name == "at" || is_item(tag.text, "Mention") && attribute(tag.text, "itemid").is_some())
        {
            let (inside, end) = element_end(words, &tag);
            let mut name = String::new();
            let mut at = tag.end;
            while let Some(inner) = next_tag(&words[..inside], at) {
                name.push_str(&words[at..inner.start]);
                at = inner.end;
            }
            name.push_str(&words[at..inside]);
            out.push_str(&format!("@{}", decode(&name).trim().trim_start_matches('@')));
            from = end;
        } else {
            out.push_str(&words[tag.start..tag.end]);
            from = tag.end;
        }
    }
    out + &words[from..]
}

#[derive(Default)]
struct Card {
    title: Option<String>,
    lines: Vec<String>,
    fields: Vec<Value>,
    links: Vec<String>,
    /// What the buttons that only the bot answers say, for a card of nothing else.
    buttons: Vec<String>,
    color: Option<String>,
    icon: Option<String>,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn items(v: Option<&Value>) -> impl Iterator<Item = &Value> {
    v.and_then(Value::as_array).into_iter().flatten()
}

/// An Adaptive Card container style as the card's edge color.
fn style_color(style: &str) -> Option<&'static str> {
    match style.to_ascii_lowercase().as_str() {
        "good" => Some("#2eb886"),
        "attention" => Some("#e01e5a"),
        "warning" => Some("#daa038"),
        "accent" => Some("#0078d4"),
        _ => None,
    }
}

fn heading(block: &Value) -> bool {
    let is =
        |key: &str, values: &[&str]| text(block, key).is_some_and(|v| values.iter().any(|w| v.eq_ignore_ascii_case(w)));
    is("weight", &["bolder"]) || is("size", &["medium", "large", "extraLarge"])
}

fn link(title: Option<&str>, url: Option<&str>) -> Option<String> {
    let url = url.filter(|u| u.starts_with("https://") || u.starts_with("http://"))?;
    Some(match title {
        Some(title) => format!("[{}]({url})", title.replace(['[', ']'], "")),
        None => url.to_owned(),
    })
}

impl Card {
    fn is_empty(&self) -> bool {
        self.title.is_none() && self.lines.is_empty() && self.fields.is_empty() && self.links.is_empty()
    }

    fn line(&mut self, line: Option<&str>, heading: bool) {
        let Some(line) = line.map(named) else { return };
        if heading && self.title.is_none() && self.lines.is_empty() {
            let bare = line.strip_prefix("**").and_then(|l| l.strip_suffix("**")).unwrap_or(&line);
            self.title = Some(bare.trim().to_owned());
        } else {
            self.lines.push(line);
        }
    }

    fn field(&mut self, title: Option<&str>, value: Option<&str>) {
        if let Some(title) = title {
            let value = value.map(named).unwrap_or_default();
            self.fields.push(json!({"title": named(title), "value": value, "short": false}));
        }
    }

    fn walk(&mut self, body: Option<&Value>) {
        for item in items(body) {
            if item.get("isVisible") == Some(&Value::Bool(false)) {
                continue;
            }
            if self.color.is_none() {
                self.color = text(item, "style").and_then(style_color).map(str::to_owned);
            }
            match text(item, "type").unwrap_or_default() {
                "TextBlock" => self.line(text(item, "text"), heading(item)),
                "Image" => self.icon(text(item, "url")),
                "RichTextBlock" => {
                    let runs: String = items(item.get("inlines"))
                        .filter_map(|run| run.as_str().or_else(|| run.get("text").and_then(Value::as_str)))
                        .collect();
                    self.line(Some(runs.trim()).filter(|r| !r.is_empty()), false);
                }
                "FactSet" => items(item.get("facts")).for_each(|f| self.field(text(f, "title"), text(f, "value"))),
                "ActionSet" => self.actions(item.get("actions")),
                "ColumnSet" => items(item.get("columns")).for_each(|c| self.walk(c.get("items"))),
                "Table" => {
                    for row in items(item.get("rows")) {
                        items(row.get("cells")).for_each(|c| self.walk(c.get("items")));
                    }
                }
                _ => self.walk(item.get("items")),
            }
        }
    }

    fn actions(&mut self, actions: Option<&Value>) {
        for action in items(actions) {
            if text(action, "type") == Some("Action.OpenUrl") {
                self.links.extend(link(text(action, "title"), text(action, "url")));
            } else {
                self.buttons.extend(text(action, "title").map(str::to_owned));
            }
        }
    }

    /// An image ahead of the card's first words: its logo, shown beside the title.
    fn icon(&mut self, url: Option<&str>) {
        let header = self.icon.is_none() && self.title.is_none() && self.lines.is_empty();
        if let Some(url) = url.filter(|u| header && (u.starts_with("https://") || u.starts_with("http://"))) {
            self.icon = Some(url.to_owned());
        }
    }

    fn hero(&mut self, card: &Value) {
        self.icon(items(card.get("images")).find_map(|i| text(i, "url")));
        self.words(card);
        self.tap_buttons(card);
    }

    fn words(&mut self, card: &Value) {
        self.title = text(card, "title").map(named);
        self.line(text(card, "subtitle"), false);
        self.line(text(card, "text"), false);
    }

    fn tap_buttons(&mut self, card: &Value) {
        for button in items(card.get("buttons")) {
            if text(button, "type") == Some("openUrl") {
                self.links.extend(link(text(button, "title"), text(button, "value")));
            } else {
                self.buttons.extend(text(button, "title").map(str::to_owned));
            }
        }
    }

    /// A list, a receipt, a sign-in or an unknown card: its words, its rows
    /// (`items`, each with the page it opens) and its links.
    fn any(&mut self, card: &Value) {
        self.words(card);
        items(card.get("facts"))
            .for_each(|f| self.field(text(f, "key").or_else(|| text(f, "title")), text(f, "value")));
        for item in items(card.get("items")) {
            let title = text(item, "title").map(named);
            let tap = item.get("tap").and_then(|tap| text(tap, "value"));
            let title = link(title.as_deref(), tap).filter(|_| title.is_some()).or(title);
            let rest = ["subtitle", "text", "price"].into_iter().filter_map(|key| text(item, key).map(named));
            let row: Vec<String> = title.into_iter().chain(rest).collect();
            self.line(Some(row.join(" - ").as_str()).filter(|row| !row.is_empty()), false);
        }
        self.field(text(card, "total").and(Some("Total")), text(card, "total"));
        self.actions(card.get("actions"));
        self.tap_buttons(card);
    }

    fn connector(&mut self, card: &Value) {
        self.icon(items(card.get("sections")).find_map(|s| text(s, "activityImage")));
        self.title = text(card, "title").map(named);
        self.line(text(card, "text"), false);
        self.color = text(card, "themeColor")
            .map(|c| c.trim_start_matches('#'))
            .filter(|c| c.len() == 6 && c.chars().all(|ch| ch.is_ascii_hexdigit()))
            .map(|c| format!("#{}", c.to_ascii_lowercase()));
        for section in items(card.get("sections")) {
            for key in ["activityTitle", "activitySubtitle", "activityText", "title", "text"] {
                self.line(text(section, key), false);
            }
            items(section.get("facts")).for_each(|f| self.field(text(f, "name"), text(f, "value")));
            self.open_uri(section.get("potentialAction"));
        }
        self.open_uri(card.get("potentialAction"));
        if self.is_empty() {
            self.line(text(card, "summary"), false);
        }
    }

    fn open_uri(&mut self, actions: Option<&Value>) {
        for action in items(actions) {
            if text(action, "@type") != Some("OpenUri") {
                self.buttons.extend(text(action, "name").map(str::to_owned));
                continue;
            }
            let target = items(action.get("targets")).find(|t| text(t, "os").is_none_or(|os| os == "default"));
            if let Some(link) = link(text(action, "name"), target.and_then(|t| text(t, "uri"))) {
                self.links.push(link);
            }
        }
    }

    fn finish(mut self) -> Value {
        if self.is_empty() {
            self.title = Some(UNNAMED.to_owned());
            self.lines = std::mem::take(&mut self.buttons);
        }
        let mut text = self.lines.join("\n\n");
        if !self.links.is_empty() {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&self.links.join(" · "));
        }
        let mut out = Map::new();
        if let Some(title) = self.title.filter(|t| !t.is_empty()) {
            out.insert("title".into(), json!(title));
        }
        if !text.is_empty() {
            out.insert("text".into(), json!(text));
        }
        if !self.fields.is_empty() {
            out.insert("fields".into(), Value::Array(self.fields));
        }
        if let Some(icon) = self.icon {
            out.insert("thumb_url".into(), json!(icon));
        }
        if let Some(color) = self.color {
            out.insert("color".into(), json!(color));
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attachments(content: &str) -> Vec<Value> {
        activity(content).map(|(_, cards)| cards).unwrap_or_default()
    }

    fn wrap(activity: &Value) -> String {
        let b64 = base64::engine::general_purpose::STANDARD.encode(activity.to_string());
        format!(
            "<URIObject type=\"SWIFT.1\">Card - access it on <a href=\"https://go.skype.com/cards.unsupported\">x</a>. \
             <Title>Card</Title><Swift b64=\"{b64}\" /><Description /></URIObject>"
        )
    }

    #[test]
    fn a_workflows_adaptive_card_becomes_a_card_attachment() {
        let card = json!({"type": "AdaptiveCard", "version": "1.5", "body": [
            {"type": "Container", "items": [{"type": "ColumnSet", "style": "attention", "columns": [
                {"type": "Column", "items": [{"type": "Image", "style": "person", "url": "https://x/icon.png"}]},
                {"type": "Column", "items": [
                    {"type": "TextBlock", "text": "**[GIT] went down**", "weight": "bolder", "size": "medium"},
                    {"type": "TextBlock", "text": "Uptime Kuma Alert", "size": "small", "isSubtle": true}
                ]}
            ]}]},
            {"type": "FactSet", "facts": [
                {"title": "Description", "value": "timeout of 48000ms exceeded"},
                {"title": "URL", "value": "[https://git.example/](https://git.example/)"}
            ]},
            {"type": "ActionSet", "actions": [
                {"type": "Action.OpenUrl", "title": "Visit Uptime Kuma", "url": "https://status.example/dashboard/49"},
                {"type": "Action.Submit", "title": "Ack"},
                {"type": "Action.OpenUrl", "title": "Bad", "url": "javascript:alert(1)"}
            ]},
            {"type": "TextBlock", "text": "hidden", "isVisible": false}
        ]});
        let activity = json!({"type": "message/card", "attachments": [
            {"contentType": "application/vnd.microsoft.card.adaptive", "content": card}
        ]});
        assert_eq!(
            attachments(&wrap(&activity)),
            vec![json!({
                "title": "[GIT] went down",
                "text": "Uptime Kuma Alert\n\n[Visit Uptime Kuma](https://status.example/dashboard/49)",
                "fields": [
                    {"title": "Description", "value": "timeout of 48000ms exceeded", "short": false},
                    {"title": "URL", "value": "[https://git.example/](https://git.example/)", "short": false}
                ],
                "thumb_url": "https://x/icon.png",
                "color": "#e01e5a"
            })]
        );
    }

    #[test]
    fn hero_and_connector_cards_are_read_too() {
        let activity = json!({"attachments": [
            {"contentType": "application/vnd.microsoft.card.hero", "content": {
                "title": "Build 42", "subtitle": "passed", "images": [{"url": "https://ci.example/logo.png"}], "buttons": [{"type": "openUrl", "title": "Open", "value": "https://ci.example/42"}]
            }},
            {"contentType": "application/vnd.microsoft.teams.card.o365connector", "content": {
                "title": "Deploy", "themeColor": "0076D7", "sections": [{
                    "activityTitle": "prod", "facts": [{"name": "Version", "value": "1.2"}],
                    "potentialAction": [{"@type": "OpenUri", "name": "Logs", "targets": [{"os": "default", "uri": "https://logs.example"}]}]
                }]
            }},
            {"contentType": "application/vnd.microsoft.card.o365connector", "content": {"summary": "Pipeline failed"}}
        ]});
        assert_eq!(
            attachments(&wrap(&activity)),
            vec![
                json!({"title": "Build 42", "text": "passed\n\n[Open](https://ci.example/42)", "thumb_url": "https://ci.example/logo.png"}),
                json!({"title": "Deploy", "text": "prod\n\n[Logs](https://logs.example)",
                    "fields": [{"title": "Version", "value": "1.2", "short": false}], "color": "#0076d7"}),
                json!({"text": "Pipeline failed"}),
            ]
        );
    }

    fn one(kind: &str, content: Value) -> Value {
        let activity = json!({"attachments": [
            {"contentType": format!("application/vnd.microsoft.{kind}"), "content": content}
        ]});
        attachments(&wrap(&activity)).remove(0)
    }

    #[test]
    fn a_card_nobody_knows_still_shows_its_words_and_links() {
        assert_eq!(
            one(
                "teams.card.list",
                json!({"title": "Open tickets", "items": [
                    {"type": "section", "title": "Today"},
                    {"type": "resultItem", "title": "Login [2]", "subtitle": "high", "tap": {"type": "openUrl", "value": "https://t.example/2"}}
                ], "buttons": [{"type": "openUrl", "title": "All", "value": "https://t.example"}]})
            ),
            json!({"title": "Open tickets", "text": "Today\n\n[Login 2](https://t.example/2) - high\n\n[All](https://t.example)"})
        );
        assert_eq!(
            one(
                "card.receipt",
                json!({"title": "Order 7", "facts": [{"key": "Paid", "value": "card"}], "total": "12 €"})
            ),
            json!({"title": "Order 7", "fields": [
                {"title": "Paid", "value": "card", "short": false}, {"title": "Total", "value": "12 €", "short": false}
            ]})
        );
        assert_eq!(one("card.signin", json!({"text": "Sign in first"})), json!({"text": "Sign in first"}));
        assert_eq!(
            one("card.adaptive", json!({"body": [], "actions": [{"type": "Action.Submit", "title": "Approve"}]})),
            json!({"title": "Card", "text": "Approve"})
        );
        assert_eq!(
            one("card.adaptive", json!({"body": [{"type": "Image", "url": "https://x.example/a.png"}]})),
            json!({"title": "Card", "thumb_url": "https://x.example/a.png"})
        );
        assert_eq!(one("card.future", json!({})), json!({"title": "Card"}));
    }

    #[test]
    fn the_text_above_the_cards_is_read_and_the_payload_may_be_plain_json() {
        let sent = json!({"text": "Build <at>Bob &amp; co</at> broke", "attachments": [
            {"contentType": "application/vnd.microsoft.card.hero", "content": "{\"title\":\"Build 42\"}"}
        ]});
        let expected = Some(("Build @Bob & co broke".to_owned(), vec![json!({"title": "Build 42"})]));
        assert_eq!(activity(&wrap(&sent)), expected);
        assert_eq!(activity(&format!("<URIObject type=\"SWIFT.1\">{sent}</URIObject>")), expected);
        assert_eq!(activity("<URIObject>no payload</URIObject>"), None);
        assert_eq!(activity("<Swift b64=\"!!!\" />"), None);
    }

    #[test]
    fn a_mention_in_a_card_reads_as_a_name() {
        let span = "<span contenteditable=\"false\" itemscope=\"\" itemtype=\"http://schema.skype.com/Mention\" itemid=\"0\">Bob</span>";
        assert_eq!(
            one(
                "card.adaptive",
                json!({"body": [
                    {"type": "TextBlock", "text": format!("Assigned to {span}, a < b")},
                    {"type": "RichTextBlock", "inlines": [{"type": "TextRun", "text": "cc <at id=\"1\">Ada</at>"}]},
                    {"type": "FactSet", "facts": [{"title": "Owner", "value": span}]}
                ]})
            ),
            json!({"text": "Assigned to @Bob, a < b\n\ncc @Ada", "fields": [{"title": "Owner", "value": "@Bob", "short": false}]})
        );
    }

    #[test]
    fn a_tenor_gif_is_a_picture() {
        assert_eq!(
            one(
                "card.animation",
                json!({"dimensions": {"width": 404, "height": 200}, "images": [{"url": "https://media.tenor.example/a.gif", "alt": "wave"}]})
            ),
            json!({"image_url": "https://media.tenor.example/a.gif", "title": "wave", "title_link": "https://media.tenor.example/a.gif",
                "image_dimensions": {"width": 404, "height": 200}})
        );
    }

    #[test]
    fn the_cards_of_a_message_are_its_voice_note_its_loop_page_and_the_rest() {
        let rows = [
            json!({"cardClientId": "a", "contentType": "application/vnd.microsoft.card.audio",
                "content": "{\"duration\":\"PT12S\",\"media\":[{\"url\":\"https://eu-api.asm.skype.com/v1/objects/0-a/views/audio\"}]}"}),
            json!({"cardClientId": "b", "contentType": "application/vnd.microsoft.card.fluidEmbedCard",
                "content": {"componentUrl": "https://x.sharepoint.com/p.loop?nav=1", "sourceType": "Compose"}}),
            json!({"cardClientId": "app-preview-card-1", "contentType": "application/vnd.microsoft.card.adaptive",
                "content": {"body": [{"type": "TextBlock", "text": "A video"}]}}),
        ];
        let voice =
            json!({"audio_url": "https://eu-api.asm.skype.com/v1/objects/0-a/views/audio", "title": "voice-message"});
        let page = json!({"title": "Loop component", "title_link": "https://x.sharepoint.com/p.loop?nav=1"});
        assert_eq!(listed(&rows, ""), vec![voice.clone(), page, json!({"text": "A video"})]);
        assert_eq!(listed(&rows, "[Notes](https://x.sharepoint.com/p.loop?nav=2)"), vec![voice]);
    }
}
