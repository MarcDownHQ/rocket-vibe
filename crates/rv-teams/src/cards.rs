//! Bot cards: a `RichText/Media_Card` message (Workflows, connectors, bots)
//! carries its Bot Framework activity base64 in `<Swift b64="…">`. Its Adaptive,
//! hero, thumbnail and Office 365 connector cards become the Rocket.Chat card
//! attachments the apps draw: a title, markdown text, fields, links, a color.
use base64::Engine;
use serde_json::{Map, Value, json};

pub const KIND: &str = "RichText/Media_Card";

/// The card attachments a `RichText/Media_Card` message's content carries.
pub fn attachments(content: &str) -> Vec<Value> {
    let Some(activity) = activity(content) else { return Vec::new() };
    activity
        .get("attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let card = a.get("content")?;
            let mut out = Card::default();
            match a.get("contentType").and_then(Value::as_str)? {
                "application/vnd.microsoft.card.adaptive" => {
                    out.walk(card.get("body"));
                    out.actions(card.get("actions"));
                }
                "application/vnd.microsoft.card.hero" | "application/vnd.microsoft.card.thumbnail" => out.hero(card),
                "application/vnd.microsoft.teams.card.o365connector" => out.connector(card),
                _ => return None,
            }
            out.finish()
        })
        .collect()
}

fn activity(content: &str) -> Option<Value> {
    let at = content.find("b64=\"")? + 5;
    let end = at + content[at..].find('"')?;
    let b64: String = content[at..end].chars().filter(|c| !c.is_whitespace() && *c != '=').collect();
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[derive(Default)]
struct Card {
    title: Option<String>,
    lines: Vec<String>,
    fields: Vec<Value>,
    links: Vec<String>,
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
    fn line(&mut self, line: Option<&str>, heading: bool) {
        let Some(line) = line else { return };
        if heading && self.title.is_none() && self.lines.is_empty() {
            let bare = line.strip_prefix("**").and_then(|l| l.strip_suffix("**")).unwrap_or(line);
            self.title = Some(bare.trim().to_owned());
        } else {
            self.lines.push(line.to_owned());
        }
    }

    fn field(&mut self, title: Option<&str>, value: Option<&str>) {
        if let Some(title) = title {
            self.fields.push(json!({"title": title, "value": value.unwrap_or_default(), "short": false}));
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
            if text(action, "type") == Some("Action.OpenUrl")
                && let Some(link) = link(text(action, "title"), text(action, "url"))
            {
                self.links.push(link);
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
        self.title = text(card, "title").map(str::to_owned);
        self.line(text(card, "subtitle"), false);
        self.line(text(card, "text"), false);
        for button in items(card.get("buttons")) {
            if text(button, "type") == Some("openUrl")
                && let Some(link) = link(text(button, "title"), text(button, "value"))
            {
                self.links.push(link);
            }
        }
    }

    fn connector(&mut self, card: &Value) {
        self.icon(items(card.get("sections")).find_map(|s| text(s, "activityImage")));
        self.title = text(card, "title").map(str::to_owned);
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
    }

    fn open_uri(&mut self, actions: Option<&Value>) {
        for action in items(actions) {
            if text(action, "@type") != Some("OpenUri") {
                continue;
            }
            let target = items(action.get("targets")).find(|t| text(t, "os").is_none_or(|os| os == "default"));
            if let Some(link) = link(text(action, "name"), target.and_then(|t| text(t, "uri"))) {
                self.links.push(link);
            }
        }
    }

    fn finish(self) -> Option<Value> {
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
        if out.is_empty() {
            return None;
        }
        if let Some(icon) = self.icon {
            out.insert("thumb_url".into(), json!(icon));
        }
        if let Some(color) = self.color {
            out.insert("color".into(), json!(color));
        }
        Some(Value::Object(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            {"contentType": "application/vnd.microsoft.card.signin", "content": {"text": "x"}}
        ]});
        assert_eq!(
            attachments(&wrap(&activity)),
            vec![
                json!({"title": "Build 42", "text": "passed\n\n[Open](https://ci.example/42)", "thumb_url": "https://ci.example/logo.png"}),
                json!({"title": "Deploy", "text": "prod\n\n[Logs](https://logs.example)",
                    "fields": [{"title": "Version", "value": "1.2", "short": false}], "color": "#0076d7"}),
            ]
        );
    }

    #[test]
    fn unreadable_or_empty_cards_give_nothing() {
        assert!(attachments("<URIObject>no payload</URIObject>").is_empty());
        assert!(attachments("<Swift b64=\"!!!\" />").is_empty());
        let empty = json!({"attachments": [{"contentType": "application/vnd.microsoft.card.adaptive", "content": {"body": []}}]});
        assert!(attachments(&wrap(&empty)).is_empty());
    }
}
