//! What a message is sent and edited as: typed markdown to the HTML Teams'
//! composer stores, with its mentions, and the parts of an edited message that
//! stay.

use serde_json::{Value, json};

use crate::auth::refusal;
use crate::entities::decode;
use crate::html::{self, Tag, attribute};
use crate::marks;
use crate::translate::{self, Directory, str_of};
use rv_provider::rest::RestError;

pub(crate) fn compose_post(body: &mut Value, room: &str, subject: Option<&str>, text: &str, directory: &Directory) {
    compose_message(body, room, text, directory);
    if let Some(title) = subject {
        body["properties"]["subject"] = json!(escape(title));
    }
}

/// An edit's request: the parts of the message the new text leaves as they
/// were keep their own HTML, and so does what the text never showed (clips,
/// stickers, quotes, cards), next to the words that changed.
pub(crate) fn compose_edit(
    current: &Value,
    room: &str,
    subject: Option<&str>,
    text: &str,
    directory: &Directory,
) -> Result<Value, RestError> {
    if !matches!(str_of(current, "messagetype"), None | Some("Text" | "RichText" | "RichText/Html")) {
        return Err(refusal("not_editable", 0));
    }
    translate::reply_html(current).ok_or_else(|| refusal("invalid_message", 0))?;
    let words = if subject.is_some() { text.to_owned() } else { translate::without_subject(current, text) };
    let old = &current["properties"];
    let rows = |key: &str| -> Vec<Value> {
        old[key].as_array().cloned().or_else(|| serde_json::from_str(old[key].as_str()?).ok()).unwrap_or_default()
    };
    let item =
        |row: &Value| str_of(row, "itemid").map(str::to_owned).or_else(|| Some(row["itemid"].as_i64()?.to_string()));

    let kept = keep(current, &words, directory);
    let mut mentions: Vec<Value> = rows("mentions");
    let still = mentioned_items(&[kept.before.as_str(), &kept.after].concat());
    mentions.retain(|row| item(row).is_some_and(|id| still.contains(&id)));
    let first = still.iter().filter_map(|id| id.parse::<usize>().ok()).max().map_or(0, |last| last + 1);
    let (html, new) = mention_spans(&kept.changed, room, directory, first);
    mentions.extend(new);
    let mut content = [kept.before, html, kept.after].concat();

    let urls = hrefs(&content);
    let mut properties = json!({"edittime": chrono::Utc::now().timestamp_millis().to_string()});
    for (name, value) in old.as_object().into_iter().flatten() {
        if matches!(name.as_str(), "files" | "qtdMsgs" | "importance") || name.starts_with("originalMessageContext") {
            properties[name] = value.clone();
        }
    }
    if !mentions.is_empty() {
        properties["mentions"] = json!(json!(mentions).to_string());
    }
    let title = subject.map(str::to_owned).or_else(|| translate::subject(current));
    if let Some(title) = title {
        properties["subject"] = json!(escape(&title));
    }
    let links: Vec<_> = rows("links").into_iter().filter(|row| urls.iter().any(|url| row["url"] == *url)).collect();
    if !links.is_empty() {
        properties["links"] = json!(json!(links).to_string());
    }
    let dismissed = links.iter().any(|row| row["previewenabled"] == false);
    let previewed = |row: &Value| str_of(row, "cardClientId").is_some_and(|id| id.starts_with("app-preview-card-"));
    let (gone, cards): (Vec<_>, Vec<_>) = rows("cards").into_iter().partition(|row| previewed(row) && !dismissed);
    for id in gone.iter().filter_map(|row| str_of(row, "cardClientId")) {
        content = html::without(&content, |tag| attribute(tag, "itemid") == Some(id));
    }
    if !cards.is_empty() {
        properties["cards"] = json!(json!(cards).to_string());
    }
    let mut body = json!({
        "messagetype": "RichText/Html",
        "contenttype": "text",
        "content": content,
        "properties": properties,
    });
    for name in ["id", "amsreferences"] {
        if let Some(value) = current.get(name) {
            body[name] = value.clone();
        }
    }
    Ok(body)
}

/// An edited message's HTML: what stays before and after the lines that
/// changed, and those lines composed.
struct Kept {
    before: String,
    changed: String,
    after: String,
}

fn keep(current: &Value, text: &str, directory: &Directory) -> Kept {
    let composed = to_blocks(&marks::protect(text));
    let content = str_of(current, "content").unwrap_or_default();
    let old = if translate::is_html(current) { html::blocks(content) } else { Vec::new() };
    let mentions = translate::mentions_of(current);
    let named = |text: &str| translate::spell_mentions(text, |token| directory.by_token(token));
    let shown = |blocks: &[&str]| -> Vec<String> {
        named(&translate::convert(&blocks.concat(), &mentions).text).lines().map(str::to_owned).collect()
    };
    let blank = |block: &&&str| shown(&[**block]).is_empty() && undrawn(block).is_empty();
    let blanks = |lines: &mut dyn Iterator<Item = &String>| lines.take_while(|line| line.trim().is_empty()).count();
    let splits = |line: usize| composed.iter().any(|block| block.from < line && line < block.to);

    let (was, now) = (shown(&old), named(text).lines().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>());
    let (mut head, mut top) = (0, 0);
    for count in (1..=old.len()).rev() {
        let lines = shown(&old[..count]);
        if was.starts_with(&lines) && now.starts_with(&lines) && !splits(lines.len()) {
            (head, top) = (count, lines.len());
            break;
        }
    }
    if was.is_empty() {
        head = old
            .iter()
            .rposition(|block| html::next_tag(block, 0).is_some_and(|tag| tag.name == "blockquote"))
            .map_or(0, |at| at + 1);
    }
    let gap = blanks(&mut now[top..].iter());
    if top > 0 && gap != blanks(&mut was[top..].iter()) {
        head -= old[..head].iter().rev().take_while(blank).count();
    } else {
        top += gap;
    }
    let (mut tail, mut bottom) = (old.len(), now.len());
    for from in head..old.len() {
        let lines = shown(&old[from..]);
        let start = now.len().saturating_sub(lines.len());
        if start >= top && was.ends_with(&lines) && now.ends_with(&lines) && !splits(start) {
            (tail, bottom) = (from, start);
            break;
        }
    }
    let gap = blanks(&mut now[top..bottom].iter().rev());
    let before = was.len() - (now.len() - bottom);
    if bottom < now.len() && gap != blanks(&mut was[..before].iter().rev()) {
        tail += old[tail..].iter().take_while(blank).count();
    } else {
        bottom -= gap;
    }
    let mut changed: String = composed
        .iter()
        .filter(|block| top <= block.from && block.to <= bottom)
        .map(|block| marks::plain(&block.html))
        .collect();
    changed.push_str(&undrawn(&old[head..tail].concat()));
    let kept = Kept { before: old[..head].concat(), changed, after: old[tail..].concat() };
    if kept.before.is_empty() && kept.changed.is_empty() && kept.after.is_empty() {
        return Kept { changed: "<p></p>".to_owned(), ..kept };
    }
    kept
}

/// What a message's HTML holds that its text does not show, in its order.
pub(crate) fn undrawn(html: &str) -> String {
    const LAYOUT: [&str; 38] = [
        "p",
        "div",
        "br",
        "hr",
        "b",
        "strong",
        "i",
        "em",
        "u",
        "s",
        "strike",
        "del",
        "code",
        "pre",
        "codeblock",
        "blockquote",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "ul",
        "ol",
        "li",
        "a",
        "table",
        "thead",
        "tbody",
        "tfoot",
        "tr",
        "td",
        "th",
        "col",
        "colgroup",
        "font",
        "sub",
        "sup",
    ];
    html::elements(html, |tag| {
        let item = |kinds: &[&str]| kinds.iter().any(|kind| html::is_item(tag.text, kind));
        match tag.name.as_str() {
            "img" => !item(&["Emoji", "CustomEmoji", "EmojiAsImage"]),
            "blockquote" => item(&["Reply", "Forward"]),
            "video" | "audio" | "iframe" | "object" | "embed" => true,
            "span" => attribute(tag.text, "itemtype").is_some() && !item(&["Mention"]),
            "" | "at" | "customemoji" | "script" | "style" => false,
            name => !LAYOUT.contains(&name),
        }
    })
    .into_iter()
    .filter(|(tag, element)| {
        !matches!(tag.name.as_str(), "span") && LAYOUT.contains(&tag.name.as_str())
            || translate::html_to_markdown(element).is_empty()
    })
    .map(|(_, element)| element)
    .collect()
}

fn hrefs(html: &str) -> Vec<String> {
    tags(html).filter(|tag| tag.name == "a").filter_map(|tag| attribute(tag.text, "href").map(decode)).collect()
}

fn mentioned_items(html: &str) -> Vec<String> {
    tags(html)
        .filter(|tag| html::is_item(tag.text, "Mention"))
        .filter_map(|tag| attribute(tag.text, "itemid").map(str::to_owned))
        .collect()
}

fn tags(html: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let tag = html::next_tag(html, from)?;
        from = tag.end;
        Some(tag)
    })
}

fn compose_message(body: &mut Value, room: &str, text: &str, directory: &Directory) {
    let (content, mentions) = mention_spans(&to_html(text), room, directory, 0);
    body["content"] = json!(content);
    if !mentions.is_empty() {
        body["properties"]["mentions"] = json!(Value::Array(mentions).to_string());
    }
}

/// `html` with the people its text names as mentions, numbered from `first`,
/// and their `properties.mentions` rows.
fn mention_spans(html: &str, room: &str, directory: &Directory, first: usize) -> (String, Vec<Value>) {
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
                let item = first + mentions.len();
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
                let item = first + mentions.len();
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
    (content, mentions)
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
    let html: String = to_blocks(text).into_iter().map(|block| block.html).collect();
    if html.is_empty() { "<p></p>".to_owned() } else { html }
}

/// A block of a message's HTML, and the lines of its text it stands for.
struct Block {
    from: usize,
    to: usize,
    html: String,
}

fn to_blocks(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut after_paragraph = false;
    let mut i = 0;
    while i < lines.len() {
        let (from, line) = (i, lines[i]);
        let trimmed = line.trim_start();
        i += 1;
        if trimmed.is_empty() {
            let next = next_shown(&lines, i);
            if after_paragraph && next < lines.len() && !starts_block(&lines[next..]) {
                blocks.push(Block { from, to: i, html: "<p>&nbsp;</p>".to_owned() });
            }
            continue;
        }
        after_paragraph = false;
        let html = if trimmed.starts_with("```") {
            let mut code = Vec::new();
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(escape(lines[i]));
                i += 1;
            }
            i = (i + 1).min(lines.len());
            format!("<pre><code>{}</code></pre>", code.join("\n"))
        } else if let Some((level, rest)) = heading(trimmed) {
            format!("<h{level}>{}</h{level}>", inline(rest))
        } else if let Some(rest) = quoted_line(trimmed) {
            let mut quoted = vec![inline(rest)];
            while let Some(more) = lines.get(i).and_then(|l| quoted_line(l.trim_start())) {
                quoted.push(inline(more));
                i += 1;
            }
            format!("<blockquote><p>{}</p></blockquote>", quoted.join("<br>"))
        } else if let Some(first) = list_item(line) {
            let (indent, ordered) = (first.indent, first.number.is_some());
            let mut items = vec![first];
            loop {
                let next = next_shown(&lines, i);
                match lines.get(next).and_then(|l| list_item(l)) {
                    Some(more) if more.nests_in(indent) || more.number.is_some() == ordered => {
                        items.push(more);
                        i = next + 1;
                    }
                    _ => break,
                }
            }
            let mut rest = items.as_slice();
            let mut html = String::new();
            while !rest.is_empty() {
                html.push_str(&list(&mut rest));
            }
            html
        } else if let Some(header) = table_header(&lines[i - 1..]) {
            let width = header.len();
            let mut rows = vec![header];
            i += 1;
            while let Some(row) = lines.get(i).and_then(|l| table_cells(l)) {
                rows.push(row);
                i += 1;
            }
            let mut html = String::from("<table itemprop=\"copy-paste-table\"><tbody>");
            for row in &rows {
                html.push_str("<tr>");
                for at in 0..width {
                    html.push_str(&format!("<td><p>{}</p></td>", inline(row.get(at).map_or("", String::as_str))));
                }
                html.push_str("</tr>");
            }
            html + "</tbody></table>"
        } else {
            after_paragraph = true;
            format!("<p>{}</p>", inline(line))
        };
        blocks.push(Block { from, to: i, html });
    }
    blocks
}

fn next_shown(lines: &[&str], from: usize) -> usize {
    (from..lines.len()).find(|&i| !lines[i].trim().is_empty()).unwrap_or(lines.len())
}

fn starts_block(lines: &[&str]) -> bool {
    let line = lines[0].trim_start();
    line.starts_with("```")
        || heading(line).is_some()
        || quoted_line(line).is_some()
        || list_item(lines[0]).is_some()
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

/// A list item's line: how far it is indented, its number in an ordered list
/// and its text.
struct Item<'a> {
    indent: usize,
    number: Option<u32>,
    text: &'a str,
}

impl Item<'_> {
    fn nests_in(&self, indent: usize) -> bool {
        self.indent >= indent + 2
    }
}

fn list_item(line: &str) -> Option<Item<'_>> {
    let text = line.trim_start();
    let indent = line[..line.len() - text.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
    if let Some(text) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) {
        return Some(Item { indent, number: None, text });
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let number = text[..digits].parse().ok().filter(|_| digits < 10);
    text[digits..].strip_prefix(". ").filter(|_| number.is_some()).map(|text| Item { indent, number, text })
}

/// The list `items` starts with, each item holding the lists indented under it.
fn list(items: &mut &[Item]) -> String {
    let (indent, first) = (items[0].indent, items[0].number);
    let (open, close) = match first {
        None => ("<ul>".to_owned(), "</ul>"),
        Some(1) => ("<ol>".to_owned(), "</ol>"),
        Some(n) => (format!("<ol start=\"{n}\">"), "</ol>"),
    };
    let mut html = open;
    while let Some((item, rest)) = items.split_first()
        && item.number.is_some() == first.is_some()
        && item.indent + 1 >= indent
    {
        *items = rest;
        html.push_str(&format!("<li>{}", inline(item.text)));
        while items.first().is_some_and(|next| next.nests_in(item.indent)) {
            html.push_str(&list(items));
        }
        html.push_str("</li>");
    }
    html + close
}

/// Stands for a finished piece of a line, code or a link, while the emphasis
/// around it is read.
const PIECE: char = '\u{FDEF}';

/// One line's inline marks: `code` first (its content kept verbatim), then
/// links, then bold, italic and strikethrough on the escaped text.
fn inline(line: &str) -> String {
    let line = line.replace(PIECE, "");
    let ticks = line.matches('`').count();
    let mut codes = Vec::new();
    let mut text = String::new();
    for (i, part) in line.split('`').enumerate() {
        if i % 2 == 1 && ticks > i {
            codes.push(format!("<code>{}</code>", escape(part)));
            text.push(PIECE);
        } else {
            text.push_str(if i % 2 == 1 { "`" } else { "" });
            text.push_str(part);
        }
    }
    let mut codes = codes.into_iter();
    let mut pieces = Vec::new();
    let mut out = String::new();
    let (mut from, mut at) = (0, 0);
    while let Some(open) = text[at..].find('[').map(|i| i + at) {
        let Some((label, href, end)) = link_at(&text, open) else {
            at = open + 1;
            continue;
        };
        prose(&text[from..open], &mut out, &mut pieces, &mut codes);
        let href = escape(href);
        let shown = if label.trim().is_empty() { href.clone() } else { emphasis(&escape(label)) };
        pieces.push(format!("<a href=\"{href}\">{}</a>", put_back(&shown, &mut codes)));
        out.push(PIECE);
        (from, at) = (end, end);
    }
    prose(&text[from..], &mut out, &mut pieces, &mut codes);
    put_back(&emphasis(&out), &mut pieces.into_iter())
}

fn put_back(text: &str, pieces: &mut dyn Iterator<Item = String>) -> String {
    text.split_inclusive(PIECE)
        .map(|part| {
            part.strip_suffix(PIECE).map_or(part.to_owned(), |t| t.to_owned() + &pieces.next().unwrap_or_default())
        })
        .collect()
}

/// The `[label](address)` opening at `open`: its label, its web address and
/// where it ends. Brackets and parentheses are read in pairs.
fn link_at(text: &str, open: usize) -> Option<(&str, &str, usize)> {
    let label = pair(&text[open..], '[', ']')?;
    let target = &text[open + label + 1..];
    let word = target.split(|c: char| c.is_whitespace() || c == PIECE).next().unwrap_or_default();
    if !["(https://", "(http://"].iter().any(|scheme| word.starts_with(scheme)) {
        return None;
    }
    let end = pair(word, '(', ')').or_else(|| word.find(')'))?;
    Some((&text[open + 1..open + label], &word[1..end], open + label + 1 + end + 1))
}

/// Where the bracket `text` starts with is closed.
fn pair(text: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    text.char_indices().find_map(|(at, c)| {
        depth += i32::from(c == open) - i32::from(c == close);
        (depth == 0).then_some(at)
    })
}

/// Text between links: escaped, its bare addresses made links.
fn prose(text: &str, out: &mut String, pieces: &mut Vec<String>, codes: &mut dyn Iterator<Item = String>) {
    let mut start = 0;
    let mut write = |words: &str, link: Option<String>| {
        pieces.extend(codes.take(words.matches(PIECE).count()));
        out.push_str(&escape(words));
        if let Some(link) = link {
            out.push(PIECE);
            pieces.push(link);
        }
    };
    for (at, _) in text.match_indices(['h', 'H']) {
        if at < start || text[..at].ends_with(char::is_alphanumeric) {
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
            rest.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | PIECE)).next().unwrap_or_default();
        let slanted = opens_underscore(&text[start..at]);
        if text[..at].ends_with('_') && !(slanted && candidate.ends_with('_')) {
            continue;
        }
        let mut href = candidate.trim_end_matches(|c: char| {
            matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '’' | '»' | '*' | '~') || (slanted && c == '_')
        });
        for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
            let excess = href.matches(close).count().saturating_sub(href.matches(open).count());
            for _ in 0..excess {
                let Some(shorter) = href.strip_suffix(close) else { break };
                href = shorter;
            }
        }
        if url::Url::parse(href).is_ok_and(|url| url.has_host()) {
            let escaped = escape(href);
            write(&text[start..at], Some(format!(r#"<a href="{escaped}">{escaped}</a>"#)));
            start = at + href.len();
        }
    }
    write(&text[start..], None);
}

/// Whether `text` leaves an italic or bold `_` open.
fn opens_underscore(text: &str) -> bool {
    let left = wrap(&wrap(text, "__", "b"), "_", "i");
    find_mark(&left, "__", true).is_some() || find_mark(&left, "_", true).is_some()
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

    const ITEM: &str = "http://schema.skype.com";

    /// What editing a message from Teams leaves of `html`, its text `from`
    /// changed to `to`.
    fn edited(html: &str, from: &str, to: &str) -> String {
        let current = json!({"messagetype": "RichText/Html", "content": html});
        let text = translate::body(&current).text;
        assert!(text.contains(from), "{text}");
        let body =
            compose_edit(&current, "19:c@thread.v2", None, &text.replace(from, to), &Directory::default()).unwrap();
        body["content"].as_str().unwrap().to_owned()
    }

    #[test]
    fn an_edit_keeps_what_the_text_does_not_show() {
        let clip = format!(r#"<video itemtype="{ITEM}/AMSVideo" src="https://x/v" width="20">clip</video>"#);
        let sticker = format!(r#"<img itemtype="{ITEM}/Sticker" src="https://other.example/s.png" height="9">"#);
        let color = r#"<p><span style="color:red">red <u>u</u></span></p>"#;
        let html = format!("{color}{clip}<p>&nbsp;</p><p>typo</p><p>{sticker}</p><p><font>end</font></p>");
        assert_eq!(edited(&html, "typo", "typo"), html);
        assert_eq!(edited(&html, "typo", "fixed"), html.replace("typo", "fixed"));
        assert_eq!(edited(&html, "red u", "blue"), html.replace(color, "<p>blue</p>"));
        assert_eq!(edited(&html, "\n\ntypo\n\nend", ""), format!("{color}{clip}{sticker}"));
        assert_eq!(edited(&format!("<p>a {sticker} b</p>"), "a", "c"), format!("<p>c b</p>{sticker}"));
    }

    #[test]
    fn an_edit_changes_blank_lines_and_lists_whole() {
        let html = "<p>a</p><p>&nbsp;</p><p>b</p><ul><li>x</li><li>y</li></ul><p>c</p>";
        assert_eq!(edited(html, "a\n\nb", "a\nb"), html.replace("<p>&nbsp;</p>", ""));
        assert_eq!(edited(html, "b", "\nb"), html.replace("<p>b", "<p>&nbsp;</p><p>b"));
        assert_eq!(edited(html, "- y", "- y\n- z"), html.replace("<li>y</li>", "<li>y</li><li>z</li>"));
        assert_eq!(edited("<p>a</p>", "a", "a\nb"), "<p>a</p><p>b</p>");
        assert_eq!(edited("text <b>bold</b> end", "end", "fin"), "<p>text <b>bold</b> fin</p>");
        assert_eq!(edited("<p>x</p>", "x", ""), "<p></p>");
        assert_eq!(edited("<img src=\"https://x/a.png\">", "", "new"), "<p>new</p><img src=\"https://x/a.png\">");
    }

    #[test]
    fn an_edit_keeps_the_words_that_only_look_like_markdown() {
        let html = "<p>__init__ and 2*3*4</p><p>old</p>";
        assert_eq!(edited(html, "old", "new"), html.replace("old", "new"));
        assert_eq!(edited(html, "and", "or"), html.replace("and", "or"));
    }

    #[test]
    fn an_edit_keeps_mentions_cards_and_forwards() {
        let ada = format!(r#"<span itemtype="{ITEM}/Mention" itemscope="" itemid="3">Ada</span>"#);
        let card = format!(r#"<span itemtype="{ITEM}/InputExtension" itemid="k1"></span>"#);
        let forward = format!(r#"<blockquote itemtype="{ITEM}/Forward"><p>theirs</p></blockquote>"#);
        let (one, two) =
            ("8:orgid:11111111-1111-4111-8111-111111111111", "8:orgid:22222222-2222-4222-8222-222222222222");
        let current = json!({"id": "7", "messagetype": "RichText/Html",
            "content": format!("<p>{ada}</p>{forward}{card}<p>old</p>"),
            "properties": {
                "mentions": json!([{"itemid": 3, "mri": one, "displayName": "Ada"}, {"itemid": 9, "mri": two}]).to_string(),
                "originalMessageContext": "{}", "qtdMsgs": "[]", "emotions": [],
                "cards": json!([{"cardClientId": "k1"}, {"cardClientId": "loop"}]).to_string()}});
        let directory = Directory::default();
        directory.learn_mentioned(&current);
        directory.remember(two, "Bob");
        let text = directory.editable(&translate::body(&current).text).replace("old", "@Bob new");
        let body = compose_edit(&current, "19:c@thread.v2", None, &text, &directory).unwrap();
        let bob = ada.replace("\"3\"", "\"4\"").replace("Ada", "Bob");
        assert_eq!(body["content"], format!("<p>{ada}</p>{forward}{card}<p>{bob} new</p>"));
        let mentions: Value = serde_json::from_str(body["properties"]["mentions"].as_str().unwrap()).unwrap();
        assert_eq!(
            (&mentions[0]["mri"], &mentions[1]["mri"], &mentions[1]["itemid"]),
            (&json!(one), &json!(two), &json!(4))
        );
        assert_eq!(mentions.as_array().unwrap().len(), 2);
        assert_eq!(body["properties"]["originalMessageContext"], "{}");
        assert_eq!(body["properties"]["cards"], current["properties"]["cards"]);
        assert!(body["properties"].get("emotions").is_none());
        let clip = json!({"messagetype": "RichText/Media_AudioMsg", "content": "<URIObject/>"});
        assert_eq!(
            compose_edit(&clip, "19:c@thread.v2", None, "x", &directory).unwrap_err().error.as_deref(),
            Some("not_editable")
        );
    }

    #[test]
    fn lists_keep_their_levels_and_their_first_number() {
        for (text, html) in [
            ("- a\n  - b\n  - c\n- d", "<ul><li>a<ul><li>b</li><li>c</li></ul></li><li>d</li></ul>"),
            ("1. a\n   - b\n2. c", "<ol><li>a<ul><li>b</li></ul></li><li>c</li></ol>"),
            ("- a\n\t1. b\n\t\t- c\n- d", "<ul><li>a<ol><li>b<ul><li>c</li></ul></li></ol></li><li>d</li></ul>"),
            ("3. c\n4. d", r#"<ol start="3"><li>c</li><li>d</li></ol>"#),
            ("- a\n1. b", "<ul><li>a</li></ul><ol><li>b</li></ol>"),
            ("- a\n    - b\n  - c", "<ul><li>a<ul><li>b</li></ul><ul><li>c</li></ul></li></ul>"),
        ] {
            assert_eq!(to_html(text), html, "{text}");
        }
        for text in ["- a\n  - b\n- c", "3. a\n  1. b\n4. c"] {
            assert_eq!(translate::html_to_markdown(&to_html(text)), text);
        }
    }

    #[test]
    fn emphasis_goes_around_links_and_code() {
        let link = r#"<a href="https://x.y/a_(b)">see [1]</a>"#;
        let bare = r#"<a href="https://x.y/a">https://x.y/a</a>"#;
        for (text, html) in [
            ("**go [see [1]](https://x.y/a_(b)) now**", format!("<b>go {link} now</b>")),
            ("**see https://x.y/a**", format!("<b>see {bare}</b>")),
            ("_see https://x.y/a_ b", format!("<i>see {bare}</i> b")),
            ("~~https://x.y/a~~", format!("<s>{bare}</s>")),
            ("https://x.y/a_", r#"<a href="https://x.y/a_">https://x.y/a_</a>"#.to_owned()),
            ("**run `a**b` now**", "<b>run <code>a**b</code> now</b>".to_owned()),
            ("[a `b`](https://x.y/a) `c`", r#"<a href="https://x.y/a">a <code>b</code></a> <code>c</code>"#.to_owned()),
            ("[x] (y) [z", "[x] (y) [z".to_owned()),
        ] {
            assert_eq!(to_html(text), format!("<p>{html}</p>"), "{text}");
        }
    }
}
