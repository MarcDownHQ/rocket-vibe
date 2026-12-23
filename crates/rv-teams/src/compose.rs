//! What a message is sent and edited as: typed markdown to the HTML Teams'
//! composer stores, with its mentions, and the parts of an edited message that
//! stay.

use serde_json::{Value, json};

use crate::auth::refusal;
use crate::marks;
use crate::previews;
use crate::translate::{self, Directory, str_of};
use rv_provider::rest::RestError;

pub(crate) fn compose_post(body: &mut Value, room: &str, subject: Option<&str>, text: &str, directory: &Directory) {
    compose_message(body, room, text, directory);
    if let Some(title) = subject {
        body["properties"]["subject"] = json!(escape(title));
    }
}

pub(crate) fn compose_edit(
    current: &Value,
    room: &str,
    subject: Option<&str>,
    text: &str,
    directory: &Directory,
) -> Result<Value, RestError> {
    let replies = translate::reply_html(current).ok_or_else(|| refusal("invalid_message", 0))?;
    let mut body = json!({"messagetype": "RichText/Html", "contenttype": "text"});
    if subject.is_some() {
        compose_post(&mut body, room, subject, &marks::protect(text), directory);
    } else {
        compose_message(&mut body, room, &marks::protect(&translate::without_subject(current, text)), directory);
    }
    let old = &current["properties"];
    if let Some(id) = str_of(current, "id") {
        body["id"] = json!(id);
    }
    if let Some(refs) = current.get("amsreferences") {
        body["amsreferences"] = refs.clone();
    }
    let urls: Vec<_> = body["content"]
        .as_str()
        .unwrap_or_default()
        .split("<a href=\"")
        .skip(1)
        .filter_map(|anchor| anchor.split_once('"').map(|(href, _)| rv_provider::text::decode_entities(href)))
        .collect();
    let properties = &mut body["properties"];
    properties["edittime"] = json!(chrono::Utc::now().timestamp_millis().to_string());
    for name in ["files", "qtdMsgs", "importance"] {
        if let Some(value) = old.get(name) {
            properties[name] = value.clone();
        }
    }
    if subject.is_none()
        && let Some(title) = translate::subject(current)
    {
        properties["subject"] = json!(escape(&title));
    }
    let mut extra = translate::retained_images(current);
    let rows = |key: &str| -> Vec<Value> {
        old[key].as_array().cloned().or_else(|| serde_json::from_str(old[key].as_str()?).ok()).unwrap_or_default()
    };
    let links: Vec<_> = rows("links").into_iter().filter(|row| urls.iter().any(|url| row["url"] == *url)).collect();
    if !links.is_empty() {
        properties["links"] = json!(json!(links).to_string());
    }
    let cards: Vec<_> = rows("cards")
        .into_iter()
        .filter(|row| {
            let Some(id) = str_of(row, "cardClientId") else { return true };
            if id.starts_with("app-preview-card-") && !links.iter().any(|row| row["previewenabled"] == false) {
                return false;
            }
            if id.len() <= 150 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
                extra.push_str(&previews::card_span(id));
            }
            true
        })
        .collect();
    if !cards.is_empty() {
        properties["cards"] = json!(json!(cards).to_string());
    }
    if let Value::String(content) = &mut body["content"] {
        content.insert_str(0, &replies);
        content.push_str(&extra);
    }
    Ok(body)
}

fn compose_message(body: &mut Value, room: &str, text: &str, directory: &Directory) {
    let html = marks::plain(&to_html(text));
    let everyone = translate::everyone_room(room);
    let schema = "http://schema.skype.com/Mention";
    let mut mentions = Vec::new();
    let mut content = String::new();
    let mut skip = false;
    for part in html.split_inclusive('>') {
        let Some((mut words, tag)) = part.rsplit_once('<') else { continue };
        while !skip && let Some(at) = words.find('@') {
            content.push_str(&words[..at]);
            let boundary = !words[..at].ends_with(|c: char| c.is_alphanumeric() || "._-".contains(c));
            words = &words[at + 1..];
            if boundary
                && everyone
                && let Some(tail) = words.strip_prefix(translate::EVERYONE)
                && !tail.starts_with(|c: char| c.is_alphanumeric() || "_-".contains(c))
            {
                let item = mentions.len();
                content.push_str(&format!(
                    r#"<span itemtype="{schema}" itemscope="" itemid="{item}">{}</span>"#,
                    translate::EVERYONE
                ));
                mentions.push(json!({"@type":schema,"itemid":item,"mri":room,"mentionType":"everyone","displayName":translate::EVERYONE}));
                words = tail;
                continue;
            }
            let Some((mri, name, len)) = boundary.then(|| directory.mention_at(words)).flatten() else {
                content.push('@');
                continue;
            };
            words = &words[len..];
            for (index, word) in name.split_whitespace().enumerate() {
                let item = mentions.len();
                if index > 0 {
                    content.push_str("&nbsp;");
                }
                content.push_str(&format!(
                    r#"<span itemtype="{schema}" itemscope="" itemid="{item}">{}</span>"#,
                    escape(word)
                ));
                mentions
                    .push(json!({"@type":schema,"itemid":item,"mri":mri,"mentionType":"person","displayName":word}));
            }
        }
        content.push_str(words);
        content.push('<');
        content.push_str(tag);
        match tag {
            "code>" => skip = true,
            "/code>" | "/a>" => skip = false,
            _ if tag.starts_with("a ") => skip = true,
            _ => {}
        }
    }
    body["content"] = json!(content);
    if !mentions.is_empty() {
        body["properties"]["mentions"] = json!(Value::Array(mentions).to_string());
    }
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Typed markdown as the HTML Teams' own composer stores and renders: code
/// blocks, headings, lists, quotes, tables, then bold, italic, strikethrough,
/// inline code and links inside each line; anything else stays text. A blank
/// line between two paragraphs is a `&nbsp;` one, an empty `<p>` having no
/// height in Teams; around the other blocks it only separates.
pub fn to_html(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut after_paragraph = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        i += 1;
        if trimmed.is_empty() {
            let next = next_shown(&lines, i);
            if after_paragraph && next < lines.len() && !starts_block(&lines[next..]) {
                out.push_str("<p>&nbsp;</p>");
            }
            continue;
        }
        after_paragraph = false;
        if trimmed.starts_with("```") {
            let mut code = Vec::new();
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(escape(lines[i]));
                i += 1;
            }
            i += 1;
            out.push_str(&format!("<pre><code>{}</code></pre>", code.join("\n")));
        } else if let Some((level, rest)) = heading(trimmed) {
            out.push_str(&format!("<h{level}>{}</h{level}>", inline(rest)));
        } else if let Some(rest) = quoted_line(trimmed) {
            let mut quoted = vec![inline(rest)];
            while let Some(more) = lines.get(i).and_then(|l| quoted_line(l.trim_start())) {
                quoted.push(inline(more));
                i += 1;
            }
            out.push_str(&format!("<blockquote><p>{}</p></blockquote>", quoted.join("<br>")));
        } else if let Some((ordered, item)) = list_item(trimmed) {
            let tag = if ordered { "ol" } else { "ul" };
            let mut items = vec![inline(item)];
            loop {
                let next = next_shown(&lines, i);
                match lines.get(next).and_then(|l| list_item(l.trim_start())) {
                    Some((o, more)) if o == ordered => {
                        items.push(inline(more));
                        i = next + 1;
                    }
                    _ => break,
                }
            }
            let items: String = items.iter().map(|i| format!("<li>{i}</li>")).collect();
            out.push_str(&format!("<{tag}>{items}</{tag}>"));
        } else if let Some(header) = table_header(&lines[i - 1..]) {
            let width = header.len();
            let mut rows = vec![header];
            i += 1;
            while let Some(row) = lines.get(i).and_then(|l| table_cells(l)) {
                rows.push(row);
                i += 1;
            }
            out.push_str("<table itemprop=\"copy-paste-table\"><tbody>");
            for row in &rows {
                out.push_str("<tr>");
                for at in 0..width {
                    out.push_str(&format!("<td><p>{}</p></td>", inline(row.get(at).map_or("", String::as_str))));
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table>");
        } else {
            out.push_str(&format!("<p>{}</p>", inline(line)));
            after_paragraph = true;
        }
    }
    if out.is_empty() { "<p></p>".to_owned() } else { out }
}

fn next_shown(lines: &[&str], from: usize) -> usize {
    (from..lines.len()).find(|&i| !lines[i].trim().is_empty()).unwrap_or(lines.len())
}

fn starts_block(lines: &[&str]) -> bool {
    let line = lines[0].trim_start();
    line.starts_with("```")
        || heading(line).is_some()
        || quoted_line(line).is_some()
        || list_item(line).is_some()
        || table_header(lines).is_some()
}

fn quoted_line(line: &str) -> Option<&str> {
    line.strip_prefix("> ").or_else(|| (line == ">").then_some(""))
}

/// The header cells of a GFM pipe table starting at `lines[0]`: its next line
/// is the `| --- |` one, with as many cells.
fn table_header(lines: &[&str]) -> Option<Vec<String>> {
    let header = table_cells(lines.first()?)?;
    let rule = table_cells(lines.get(1)?)?;
    let dashes = |cell: &String| {
        let cell = cell.strip_prefix(':').unwrap_or(cell);
        let cell = cell.strip_suffix(':').unwrap_or(cell);
        !cell.is_empty() && cell.bytes().all(|b| b == b'-')
    };
    (header.len() == rule.len() && rule.iter().all(dashes)).then_some(header)
}

/// A line's cells between its pipes, `\|` being a typed pipe; None without one.
fn table_cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    let mut cells = vec![String::new()];
    let mut chars = line.strip_prefix('|').unwrap_or(line).chars().peekable();
    let mut piped = line.starts_with('|');
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => cells.last_mut()?.push(chars.next()?),
            '|' => {
                piped = true;
                if chars.peek().is_some() {
                    cells.push(String::new());
                }
            }
            c => cells.last_mut()?.push(c),
        }
    }
    piped.then(|| cells.iter().map(|c| c.trim().to_owned()).collect())
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&level).then(|| line[level..].strip_prefix(' ')).flatten().map(|rest| (level, rest))
}

fn list_item(line: &str) -> Option<(bool, &str)> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some((false, rest));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| line[digits..].strip_prefix(". ")).flatten().map(|rest| (true, rest))
}

/// One line's inline marks: `code` first (its content kept verbatim), then
/// links, then bold, italic and strikethrough on the escaped text.
fn inline(line: &str) -> String {
    let mut out = String::new();
    for (i, part) in line.split('`').enumerate() {
        if i % 2 == 1 && line.matches('`').count() > i {
            out.push_str(&format!("<code>{}</code>", escape(part)));
        } else if i % 2 == 1 {
            out.push('`');
            out.push_str(&marks(part));
        } else {
            out.push_str(&marks(part));
        }
    }
    out
}

fn marks(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|mid| {
            let url = &after[mid + 2..];
            let close = url.find(')')?;
            let href = &url[..close];
            (href.starts_with("https://") || href.starts_with("http://"))
                .then(|| (&after[..mid], href, open + 1 + mid + 2 + close + 1))
        });
        match link {
            Some((label, href, end)) => {
                out.push_str(&prose(&rest[..open]));
                out.push_str(&format!("<a href=\"{}\">{}</a>", escape(href), emphasis(&escape(label))));
                rest = &rest[end..];
            }
            None => {
                out.push_str(&prose(&rest[..=open]));
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(&prose(rest));
    out
}

fn prose(text: &str) -> String {
    let mut out = String::new();
    let mut start = 0;
    for (at, _) in text.match_indices(['h', 'H']) {
        if at < start || text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rest = &text[at..];
        if !["https://", "http://"]
            .iter()
            .any(|scheme| rest.split_at_checked(scheme.len()).is_some_and(|(s, _)| s.eq_ignore_ascii_case(scheme)))
        {
            continue;
        }
        let candidate =
            rest.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).next().unwrap_or_default();
        let mut href = candidate.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '’', '»']);
        for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
            let excess = href.matches(close).count().saturating_sub(href.matches(open).count());
            for _ in 0..excess {
                let Some(shorter) = href.strip_suffix(close) else { break };
                href = shorter;
            }
        }
        if url::Url::parse(href).is_ok_and(|url| url.has_host()) {
            out.push_str(&emphasis(&escape(&text[start..at])));
            let escaped = escape(href);
            out.push_str(&format!(r#"<a href="{escaped}">{escaped}</a>"#));
            start = at + href.len();
        }
    }
    out.push_str(&emphasis(&escape(&text[start..])));
    out
}

fn emphasis(text: &str) -> String {
    let text = wrap(text, "**", "b");
    let text = wrap(&text, "~~", "s");
    let text = wrap(&text, "__", "b");
    let text = wrap(&text, "*", "i");
    wrap(&text, "_", "i")
}

/// Pairs of `mark` around non-blank text become `<tag>`; an unpaired mark
/// stays as typed, and `_` inside a word (snake_case) is left alone.
fn wrap(text: &str, mark: &str, tag: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = find_mark(rest, mark, true) {
        let inner_start = open + mark.len();
        let Some(close) = find_mark(&rest[inner_start..], mark, false).map(|c| c + inner_start) else { break };
        let inner = &rest[inner_start..close];
        if inner.trim().is_empty() || inner.starts_with(' ') || inner.ends_with(' ') {
            out.push_str(&rest[..inner_start]);
            rest = &rest[inner_start..];
            continue;
        }
        out.push_str(&rest[..open]);
        out.push_str(&format!("<{tag}>{inner}</{tag}>"));
        rest = &rest[close + mark.len()..];
    }
    out.push_str(rest);
    out
}

fn find_mark(text: &str, mark: &str, opening: bool) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = text[from..].find(mark).map(|i| i + from) {
        let before = text[..at].chars().next_back();
        let after = text[at + mark.len()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let intraword = mark.starts_with('_') && word(before) && word(after);
        let doubled = mark.len() == 1 && (after == mark.chars().next() || before == mark.chars().next());
        let ok = if opening {
            !word(before) || !mark.starts_with('_')
        } else {
            (!word(after) && after != Some('@')) || !mark.starts_with('_')
        };
        if !intraword && !doubled && ok {
            return Some(at);
        }
        from = at + mark.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_post_subject_is_separate_from_the_body_and_replies() {
        let rid = "19:abc@thread.tacv2";
        let directory = Directory::default();
        let draft = translate::post_draft(" R&D <today> ", "https://x.org");
        let (title, text) = translate::outgoing_post(rid, None, &draft);
        let mut body = json!({"properties":{"files":"[]"}, "messagetype":"RichText/Html"});
        compose_post(&mut body, "19:c@thread.tacv2", title, text, &directory);
        assert_eq!(body["properties"]["subject"], "R&amp;D &lt;today&gt;");
        assert_eq!(body["properties"]["files"], "[]");
        assert_eq!(body["content"], r#"<p><a href="https://x.org">https://x.org</a></p>"#);
        assert_eq!(translate::post_parts(&translate::body(&body).text), Some(("R&D <today>", "https://x.org")));
        assert_eq!(translate::outgoing_post(rid, Some("root"), &draft).0, None);
        assert_eq!(translate::outgoing_post("19:c@thread.v2", None, &draft).0, None);
        assert_eq!(translate::outgoing_post(rid, None, "**bold**\n\nbody").0, None);
        let edit = compose_edit(&body, "19:c@thread.tacv2", Some("Changed"), "update", &directory).unwrap();
        assert_eq!(edit["properties"]["subject"], "Changed");
        assert_eq!(edit["content"], "<p>update</p>");
        let cleared = compose_edit(&body, "19:c@thread.tacv2", Some(""), "update", &directory).unwrap();
        assert_eq!(cleared["properties"]["subject"], "");
    }

    #[test]
    fn edits_keep_native_reply_metadata_and_replace_only_the_body() {
        let quote = r#"<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="123"><p itemprop="preview">A &amp; B</p></blockquote>"#;
        let other = quote.replace("123", "456");
        let current = json!({"messagetype":"RichText/Html", "subject":"Title",
            "content":format!("{quote}{other}<blockquote>ordinary</blockquote><p>old</p>")});
        let directory = Directory::default();
        let body =
            compose_edit(&current, "19:c@thread.tacv2", None, "**Title**\n\nnew https://x.org", &directory).unwrap();
        assert_eq!(body["content"], format!(r#"{quote}{other}<p>new <a href="https://x.org">https://x.org</a></p>"#));
        let received = translate::body(&body);
        assert_eq!(received.quotes.len(), 2);
        assert_eq!(received.quotes[1].id.as_deref(), Some("456"));
        assert_eq!(received.text, "**Title**\n\nnew https://x.org");
        let broken = json!({"messagetype":"RichText/Html", "content":quote.replace("</blockquote>", "")});
        assert!(compose_edit(&broken, "19:c@thread.tacv2", None, "new", &directory).is_err());
        assert!(compose_edit(&json!({}), "19:c@thread.tacv2", None, "new", &directory).is_err());
        let plain = json!({"messagetype":"Text", "content":quote});
        assert_eq!(
            compose_edit(&plain, "19:c@thread.tacv2", None, "new", &directory).unwrap()["content"],
            "<p>new</p>"
        );
    }

    #[test]
    fn multi_word_mentions_round_trip_by_id_and_skip_email_links_and_code() {
        let directory = Directory::default();
        directory.remember("8:orgid:abc", "Ada Lovelace");
        directory.remember("8:orgid:def", "Ada");
        let mut body = json!({});
        compose_message(
            &mut body,
            "",
            "@Ada Lovelace, @abc! person@Ada.example `@Ada` [@Ada](https://example.org)",
            &directory,
        );
        let mentions = translate::mentions_of(&body);
        assert_eq!(mentions.len(), 4, "{body}");
        let received = translate::convert(body["content"].as_str().unwrap(), &mentions);
        assert!(received.text.starts_with("@abc, @abc! person@Ada.example"), "{}", received.text);
        directory.remember("8:orgid:other", "Ada Lovelace");
        let mut body = json!({});
        compose_message(&mut body, "", "@Ada Lovelace", &directory);
        assert!(translate::mentions_of(&body).is_empty());
    }

    #[test]
    fn an_edit_shows_mentions_by_name_and_sends_them_back_as_mentions() {
        let directory = Directory::default();
        let schema = "http://schema.skype.com/Mention";
        let oid = "ac0d5ed5-0a63-47d1-9756-7e95ebd31834";
        let current = json!({
            "id": "1", "messagetype": "RichText/Html",
            "content": format!(r#"<p>vu <span itemtype="{schema}" itemscope="" itemid="0">Ada</span>&nbsp;<span itemtype="{schema}" itemscope="" itemid="1">Lovelace</span> merci</p>"#),
            "properties": {"mentions": json!([
                {"@type": schema, "itemid": 0, "mri": format!("8:orgid:{oid}"), "mentionType": "person", "displayName": "Ada"},
                {"@type": schema, "itemid": 1, "mri": format!("8:orgid:{oid}"), "mentionType": "person", "displayName": "Lovelace"},
            ]).to_string()},
        });
        let stored = translate::convert(current["content"].as_str().unwrap(), &translate::mentions_of(&current)).text;
        assert_eq!(stored, format!("vu @{oid} merci"));
        assert_eq!(directory.editable(&stored), stored, "nobody known yet");
        directory.learn_mentioned(&current);
        let shown = directory.editable(&stored);
        assert_eq!(shown, "vu @Ada Lovelace merci");
        for typed in [format!("{shown} encore"), format!("{stored} encore")] {
            let edit = compose_edit(&current, "19:c@thread.tacv2", None, &typed, &directory).unwrap();
            let mentions = translate::mentions_of(&edit);
            assert_eq!(mentions.len(), 2, "{edit}");
            assert!(mentions.iter().all(|m| m.mri == format!("8:orgid:{oid}")));
            assert!(
                edit["content"]
                    .as_str()
                    .unwrap()
                    .contains(&format!(r#"<span itemtype="{schema}" itemscope="" itemid="0">Ada</span>"#))
            );
        }
        directory.remember("8:orgid:other", "Ada Lovelace");
        assert_eq!(directory.editable(&stored), stored, "a name two people share stays a token");
    }

    #[test]
    fn everyone_is_mentioned_in_group_chats_only() {
        let directory = Directory::default();
        let group = "19:abc@thread.v2";
        let mut body = json!({});
        compose_message(&mut body, group, "@Everyone, look. @Everyones", &directory);
        assert_eq!(
            body["content"],
            r#"<p><span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="0">Everyone</span>, look. @Everyones</p>"#
        );
        let mentions: Value = serde_json::from_str(body["properties"]["mentions"].as_str().unwrap()).unwrap();
        assert_eq!(
            mentions,
            json!([{"@type":"http://schema.skype.com/Mention","itemid":0,"mri":group,"mentionType":"everyone","displayName":"Everyone"}])
        );
        for room in ["19:a_b@unq.gbl.spaces", "19:c@thread.tacv2"] {
            let mut body = json!({});
            compose_message(&mut body, room, "@Everyone", &directory);
            assert_eq!(body["content"], "<p>@Everyone</p>");
        }
    }

    #[test]
    fn typed_text_is_escaped_html() {
        assert_eq!(to_html("a <b> & \"c\"\nnext"), "<p>a &lt;b&gt; &amp; &quot;c&quot;</p><p>next</p>");
        assert_eq!(to_html(""), "<p></p>");
    }

    #[test]
    fn typed_markdown_becomes_the_html_teams_renders() {
        assert_eq!(
            to_html("**bold** _it_ ~~gone~~ `a<b`"),
            "<p><b>bold</b> <i>it</i> <s>gone</s> <code>a&lt;b</code></p>"
        );
        assert_eq!(to_html("```\nfn x() {}\n  <y>\n```"), "<pre><code>fn x() {}\n  &lt;y&gt;</code></pre>");
        assert_eq!(to_html("# Title\n## Sub"), "<h1>Title</h1><h2>Sub</h2>");
        assert_eq!(
            to_html("- a\n- **b**\n1. one\n2. two"),
            "<ul><li>a</li><li><b>b</b></li></ul><ol><li>one</li><li>two</li></ol>"
        );
        assert_eq!(to_html("> said\n> twice"), "<blockquote><p>said<br>twice</p></blockquote>");
        assert_eq!(to_html("see [docs](https://x.y/a_b) now"), "<p>see <a href=\"https://x.y/a_b\">docs</a> now</p>");
        assert_eq!(to_html("snake_case_name and 2*3*4"), "<p>snake_case_name and 2<i>3</i>4</p>");
    }

    #[test]
    fn blank_lines_and_tables_leave_as_teams_writes_them() {
        assert_eq!(to_html("a\n\nb"), "<p>a</p><p>&nbsp;</p><p>b</p>");
        assert_eq!(to_html("a\n\n- b\n\n- c\n\nd"), "<p>a</p><ul><li>b</li><li>c</li></ul><p>d</p>");
        assert_eq!(to_html("1. a\n\n2. b"), "<ol><li>a</li><li>b</li></ol>");
        assert_eq!(
            to_html("t\n\n| A | B |\n|:--|--:|\n| x\\|y | **z** | cut |\n| `k` |\nend"),
            "<p>t</p><table itemprop=\"copy-paste-table\"><tbody>\
             <tr><td><p>A</p></td><td><p>B</p></td></tr>\
             <tr><td><p>x|y</p></td><td><p><b>z</b></p></td></tr>\
             <tr><td><p><code>k</code></p></td><td><p></p></td></tr>\
             </tbody></table><p>end</p>"
        );
        assert_eq!(to_html("a | b\nc"), "<p>a | b</p><p>c</p>");
        assert_eq!(to_html("| a | b |\n| --- |"), "<p>| a | b |</p><p>| --- |</p>");
    }

    #[test]
    fn sent_markdown_reads_back_the_same() {
        for text in [
            "**bold** and _it_",
            "- a\n- b",
            "```\ncode\n```",
            "a\n\nb",
            "a\nb",
            "a\n\n- b\n- c\n\nd",
            "# Title\nx",
            "> a\n> b\n\nc",
            "| Page | Time |\n| --- | --- |\n| a\\|b | `1` → **2** |\n|  | 3 |\n\nend",
        ] {
            let back = crate::translate::convert(&to_html(text), &[]).text;
            assert_eq!(back.trim(), text.trim(), "{text}");
        }
    }
}
