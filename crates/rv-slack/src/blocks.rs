//! Block Kit: the blocks an app's message is made of, and the rich text
//! Slack's own composer writes, into the markdown the renderer reads; and who
//! a message names, wherever its blocks say it.

use serde_json::Value;

use super::emojis;
use super::translate::{is_gif_host, unescape};

type Mrkdwn<'a> = &'a dyn Fn(&str) -> String;

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn items<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// What a message or an attachment says. Its blocks win over `text` where an
/// app wrote them, `text` being then the notification's summary; the composer's
/// own rich text says the same as `text`, and is read only without it.
pub fn body(holder: &Value, text: &str, mrkdwn: Mrkdwn) -> String {
    let blocks = items(holder, "blocks");
    let says_more = |b: &Value| {
        matches!(
            str_of(b, "type"),
            "header" | "section" | "context" | "markdown" | "table" | "video" | "call" | "image"
        ) && !block(b, mrkdwn).is_empty()
    };
    if text.is_empty() || blocks.iter().any(says_more) {
        let shown = lines(blocks.iter().map(|b| block(b, mrkdwn)));
        if !shown.is_empty() {
            return shown;
        }
    }
    mrkdwn(text)
}

fn lines(parts: impl Iterator<Item = String>) -> String {
    parts.filter(|p| !p.trim().is_empty()).collect::<Vec<_>>().join("\n")
}

fn block(b: &Value, mrkdwn: Mrkdwn) -> String {
    let link_of = |url: &str, label: &str| link(url, label, mrkdwn);
    match str_of(b, "type") {
        "rich_text" => lines(items(b, "elements").iter().map(|e| rich(e, mrkdwn))),
        "header" => styled(&object(b.get("text"), mrkdwn), Some(&serde_json::json!({"bold": true}))),
        "section" => {
            let said = std::iter::once(object(b.get("text"), mrkdwn));
            let fields = items(b, "fields").iter().map(|f| object(Some(f), mrkdwn));
            let button = b.get("accessory").map(|a| button(a, mrkdwn)).unwrap_or_default();
            lines(said.chain(fields).chain([button]))
        }
        "context" => items(b, "elements")
            .iter()
            .map(|e| object(Some(e), mrkdwn))
            .filter(|said| !said.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        "actions" => {
            let links = items(b, "elements").iter().map(|e| button(e, mrkdwn));
            links.filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
        }
        "markdown" => str_of(b, "text").trim().to_owned(),
        "image" => {
            let url = str_of(b, "image_url");
            if is_gif_host(url) {
                return String::new();
            }
            let title = object(b.get("title"), mrkdwn);
            link_of(url, if title.is_empty() { str_of(b, "alt_text") } else { &title })
        }
        "video" => {
            let url = Some(str_of(b, "title_url")).filter(|u| !u.is_empty()).unwrap_or(str_of(b, "video_url"));
            let title = object(b.get("title"), mrkdwn);
            let title = if title.is_empty() { str_of(b, "alt_text").to_owned() } else { title };
            lines([link_of(url, &title), object(b.get("description"), mrkdwn)].into_iter())
        }
        "call" => {
            let call = b.pointer("/call/v1").unwrap_or(&Value::Null);
            link_of(str_of(call, "join_url"), str_of(call, "name"))
        }
        "table" => lines(b.get("rows").and_then(Value::as_array).into_iter().flatten().map(|row| {
            let cells = row.as_array().into_iter().flatten().map(|cell| match str_of(cell, "type") {
                "rich_text" => block(cell, mrkdwn).replace('\n', " "),
                _ => match cell.get("text").or_else(|| cell.get("value")) {
                    Some(Value::String(said)) => said.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                },
            });
            cells.collect::<Vec<_>>().join(" | ")
        })),
        "divider" | "file" | "input" | "context_actions" | "" => String::new(),
        unknown => format!("[{}]", unknown.replace('_', " ")),
    }
}

/// A text object: mrkdwn converted, plain text kept as it is written.
fn object(v: Option<&Value>, mrkdwn: Mrkdwn) -> String {
    let Some(v) = v else { return String::new() };
    let said = str_of(v, "text");
    match str_of(v, "type") {
        "mrkdwn" => mrkdwn(said).trim().to_owned(),
        "plain_text" => emojis::replace(&unescape(said)).trim().to_owned(),
        _ => String::new(),
    }
}

/// A button that opens a page, as a link; one that answers its app has no use here.
fn button(b: &Value, mrkdwn: Mrkdwn) -> String {
    let url = str_of(b, "url");
    if url.is_empty() { String::new() } else { link(url, &object(b.get("text"), mrkdwn), mrkdwn) }
}

fn link(url: &str, label: &str, mrkdwn: Mrkdwn) -> String {
    let escaped = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', " ");
    let url = escaped(url).replace('|', "%7C");
    match (url.is_empty(), label.is_empty()) {
        (true, _) => label.to_owned(),
        (false, true) => mrkdwn(&format!("<{url}>")),
        (false, false) => mrkdwn(&format!("<{url}|{}>", escaped(label))),
    }
}

/// One part of a `rich_text` block.
fn rich(part: &Value, mrkdwn: Mrkdwn) -> String {
    let inner = |v: &Value| items(v, "elements").iter().map(|e| inline(e, mrkdwn)).collect::<String>();
    match str_of(part, "type") {
        "rich_text_list" => {
            let number = |key: &str| part.get(key).and_then(Value::as_u64).unwrap_or(0).min(100_000);
            let indent = "  ".repeat(number("indent").min(8) as usize);
            let ordered = str_of(part, "style") == "ordered";
            let rows = items(part, "elements").iter().enumerate().map(|(i, item)| {
                let mark = if ordered { format!("{}.", number("offset") + i as u64 + 1) } else { "-".to_owned() };
                format!("{indent}{mark} {}", inner(item))
            });
            lines(rows)
        }
        "rich_text_quote" => inner(part).lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"),
        "rich_text_preformatted" => {
            let code: String = items(part, "elements")
                .iter()
                .map(|e| Some(str_of(e, "text")).filter(|t| !t.is_empty()).unwrap_or(str_of(e, "url")))
                .collect();
            format!("```\n{}\n```", code.trim_end_matches('\n'))
        }
        _ => inner(part).trim_end_matches('\n').to_owned(),
    }
}

fn inline(e: &Value, mrkdwn: Mrkdwn) -> String {
    let style = e.get("style");
    let said = match str_of(e, "type") {
        "text" => return styled(str_of(e, "text"), style),
        "link" => {
            let link = link(str_of(e, "url"), str_of(e, "text"), mrkdwn);
            let style = style.cloned().map(|mut s| {
                s["code"] = Value::Bool(false);
                s
            });
            return styled(&link, style.as_ref());
        }
        "user" => mrkdwn(&format!("<@{}>", str_of(e, "user_id"))),
        "usergroup" => mrkdwn(&format!("<!subteam^{}>", str_of(e, "usergroup_id"))),
        "channel" => mrkdwn(&format!("<#{}>", str_of(e, "channel_id"))),
        "broadcast" => mrkdwn(&format!("<!{}>", str_of(e, "range"))),
        "emoji" => {
            let tone = e.get("skin_tone").and_then(Value::as_u64).map(|t| format!(":skin-tone-{t}:"));
            mrkdwn(&format!(":{}:{}", str_of(e, "name"), tone.unwrap_or_default()))
        }
        "date" => match (str_of(e, "fallback"), e.get("timestamp").and_then(Value::as_i64)) {
            ("", Some(at)) => chrono::DateTime::from_timestamp(at, 0)
                .map(|at| at.format("%Y-%m-%d %H:%M UTC").to_string())
                .unwrap_or_default(),
            (fallback, _) => fallback.to_owned(),
        },
        "color" => str_of(e, "value").to_owned(),
        _ => Some(str_of(e, "text")).filter(|t| !t.is_empty()).unwrap_or(str_of(e, "fallback")).to_owned(),
    };
    styled(&said, style)
}

/// The text in its style's marks, line by line, the space around it left outside them.
fn styled(text: &str, style: Option<&Value>) -> String {
    let on = |key: &str| style.and_then(|s| s.get(key)).and_then(Value::as_bool) == Some(true);
    let marks: Vec<&str> = [("code", "`"), ("strike", "~~"), ("italic", "_"), ("bold", "**")]
        .into_iter()
        .filter(|(key, _)| on(key))
        .map(|(_, mark)| mark)
        .collect();
    if marks.is_empty() {
        return text.to_owned();
    }
    let wrap = |line: &str| {
        let said = line.trim();
        if said.is_empty() {
            return line.to_owned();
        }
        let (before, after) = line.split_once(said).unwrap_or_default();
        format!("{before}{}{after}", marks.iter().fold(said.to_owned(), |inner, mark| format!("{mark}{inner}{mark}")))
    };
    text.split('\n').map(wrap).collect::<Vec<_>>().join("\n")
}

/// A name a message carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    User(String),
    Group(String),
    /// `@here`, `@channel` or `@everyone`.
    Everyone,
}

/// Every name in `v`: mrkdwn's `<@U1>`, `<!subteam^S1>` and `<!here>`, their
/// label or not, and rich text's own elements. Text the composer marks as
/// plain names no one, whatever it spells.
pub fn named(v: &Value, out: &mut Vec<Named>) {
    match v {
        Value::String(text) => {
            for (at, _) in text.match_indices('<') {
                let Some(end) = text[at..].find(['>', '|', '\n']).map(|i| at + i) else { continue };
                if text[end..].starts_with('\n') {
                    continue;
                }
                let target = &text[at + 1..end];
                if let Some(id) = target.strip_prefix('@') {
                    out.push(Named::User(id.to_owned()));
                } else if let Some(id) = target.strip_prefix("!subteam^") {
                    out.push(Named::Group(id.to_owned()));
                } else if matches!(target, "!here" | "!channel" | "!everyone") {
                    out.push(Named::Everyone);
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|item| named(item, out)),
        Value::Object(map) => match str_of(v, "type") {
            "text" | "plain_text" | "raw_text" => {}
            "user" if !str_of(v, "user_id").is_empty() => out.push(Named::User(str_of(v, "user_id").to_owned())),
            "usergroup" => out.push(Named::Group(str_of(v, "usergroup_id").to_owned())),
            "broadcast" => out.push(Named::Everyone),
            _ => map.values().for_each(|item| named(item, out)),
        },
        _ => {}
    }
}

/// Whether a message names me, a group I am in, or the whole room.
pub fn names_me(message: &Value, me: &str, in_group: &dyn Fn(&str) -> bool) -> bool {
    let mut found = Vec::new();
    ["text", "blocks"].iter().filter_map(|key| message.get(*key)).for_each(|v| named(v, &mut found));
    found.iter().any(|name| match name {
        Named::User(id) => id == me,
        Named::Group(id) => in_group(id),
        Named::Everyone => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(message: &Value) -> String {
        let user = |id: &str| (id == "U001").then(|| "alice".to_owned());
        let channel = |id: &str| (id == "C001").then(|| "general".to_owned());
        let group = |id: &str| (id == "S001").then(|| "devs".to_owned());
        let names = super::super::translate::Names { user: &user, channel: &channel, group: &group };
        let mrkdwn = |text: &str| super::super::translate::mrkdwn(text, &names, &Default::default());
        body(message, str_of(message, "text"), &mrkdwn)
    }

    #[test]
    fn an_app_message_reads_from_its_blocks_rather_than_its_summary() {
        let message = json!({"text": "New alert", "blocks": [
            {"type": "header", "text": {"type": "plain_text", "text": "Disk full :fire:"}},
            {"type": "section", "text": {"type": "mrkdwn", "text": "*db1* by <@U001> &amp; <!subteam^S001>"},
             "fields": [{"type": "mrkdwn", "text": "*Env*\nprod"}, {"type": "plain_text", "text": "a &lt; b *kept*"}],
             "accessory": {"type": "button", "text": {"type": "plain_text", "text": "Open"}, "url": "https://ci.example/1"}},
            {"type": "divider"},
            {"type": "context", "elements": [{"type": "image", "image_url": "https://ci.example/a.png", "alt_text": "logo"},
                {"type": "mrkdwn", "text": "since <#C001>"}, {"type": "plain_text", "text": "09:00"}]},
            {"type": "actions", "elements": [{"type": "button", "text": {"type": "plain_text", "text": "Runbook"}, "url": "https://ci.example/r"},
                {"type": "button", "text": {"type": "plain_text", "text": "Mute"}}]},
        ]});
        assert_eq!(
            said(&message),
            "**Disk full 🔥**\n**db1** by @alice & @devs\n**Env**\nprod\na < b *kept*\n[Open](https://ci.example/1)\n\
             since #general 09:00\n[Runbook](https://ci.example/r)"
        );
    }

    #[test]
    fn the_composers_rich_text_is_read_only_without_text() {
        let rich = json!([{"type": "rich_text", "elements": [
            {"type": "rich_text_section", "elements": [
                {"type": "text", "text": "a <b> & "}, {"type": "text", "text": "bold ", "style": {"bold": true, "italic": true}},
                {"type": "user", "user_id": "U001"}, {"type": "text", "text": " "}, {"type": "channel", "channel_id": "C001"},
                {"type": "text", "text": " "}, {"type": "broadcast", "range": "here"}, {"type": "text", "text": " "},
                {"type": "usergroup", "usergroup_id": "S001"}, {"type": "emoji", "name": "fire"},
                {"type": "link", "url": "https://x.test/?a=1&b=2", "text": "the doc"}, {"type": "text", "text": "\n"}]},
            {"type": "rich_text_list", "style": "ordered", "offset": 1, "elements": [
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "two"}]},
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "x", "style": {"code": true}}]}]},
            {"type": "rich_text_list", "style": "bullet", "indent": 1, "elements": [
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "deep"}]}]},
            {"type": "rich_text_quote", "elements": [{"type": "text", "text": "said\nso"}]},
            {"type": "rich_text_preformatted", "elements": [{"type": "text", "text": "if a < b {\n"}]},
        ]}]);
        assert_eq!(
            said(&json!({"blocks": rich.clone()})),
            "a <b> & **_bold_** @alice #general @here @devs🔥[the doc](https://x.test/?a=1&b=2)\n2. two\n3. `x`\n  - deep\n\
             > said\n> so\n```\nif a < b {\n```"
        );
        assert_eq!(said(&json!({"text": "as *typed*", "blocks": rich})), "as **typed**");
    }

    #[test]
    fn a_block_that_is_not_drawn_says_what_it_is_when_nothing_else_does() {
        let odd = json!([{"type": "data_visualization"}, {"type": "divider"}]);
        assert_eq!(said(&json!({"blocks": odd.clone()})), "[data visualization]");
        assert_eq!(said(&json!({"text": "summary", "blocks": odd})), "summary");
        assert_eq!(
            said(&json!({"blocks": [
                {"type": "table", "rows": [[{"type": "raw_text", "text": "a"}, {"type": "raw_number", "value": 2}]]},
                {"type": "video", "title": {"type": "plain_text", "text": "Demo"}, "title_url": "https://v.example/1"},
                {"type": "image", "image_url": "https://i.example/a.png", "alt_text": "graph"},
                {"type": "image", "image_url": "https://media.giphy.com/a.gif", "alt_text": "in the attachments"},
                {"type": "call", "call": {"v1": {"name": "Standup", "join_url": "https://meet.example/1"}}},
            ]})),
            "a | 2\n[Demo](https://v.example/1)\n[graph](https://i.example/a.png)\n[Standup](https://meet.example/1)"
        );
    }

    #[test]
    fn a_mention_counts_labelled_grouped_or_in_the_blocks_and_never_as_plain_text() {
        let mine = |message: Value| names_me(&message, "U000", &|id| id == "S001");
        for text in ["hey <@U000>", "<@U000|me>", "<!here|here>", "<!channel>", "<!everyone>", "<!subteam^S001|@devs>"]
        {
            assert!(mine(json!({"text": text})), "{text}");
        }
        for text in ["<@U0001>", "<!subteam^S002>", "@me", "<https://x.test/@U000>", ""] {
            assert!(!mine(json!({"text": text})), "{text}");
        }
        let block = |element: Value| json!({"blocks": [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [element]}]}]});
        assert!(mine(block(json!({"type": "user", "user_id": "U000"}))));
        assert!(mine(block(json!({"type": "usergroup", "usergroup_id": "S001"}))));
        assert!(mine(block(json!({"type": "broadcast", "range": "channel"}))));
        assert!(!mine(block(json!({"type": "text", "text": "<@U000>"}))));
        assert!(mine(json!({"blocks": [{"type": "section", "text": {"type": "mrkdwn", "text": "<@U000>"}}]})));
    }
}
