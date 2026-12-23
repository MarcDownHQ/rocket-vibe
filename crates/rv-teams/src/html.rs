//! Reading Teams' HTML by its tags: where one ends, its attributes, the
//! element it opens and the blocks a message is made of.

/// Where the tag `html` starts with closes (its `>`): one inside a quoted
/// attribute value does not count.
pub(crate) fn tag_end(html: &str) -> Option<usize> {
    let mut quote = None;
    let mut assigned = false;
    for (at, c) in html.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if assigned => quote = Some(c),
            (None, '>') => return Some(at),
            _ => {}
        }
        if quote.is_none() && !c.is_whitespace() {
            assigned = c == '=';
        }
    }
    html.find('>')
}

/// The attributes of a tag (what stands between its `<` and `>`).
pub(crate) fn attributes(tag: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = tag.trim_start_matches(['<', '/']);
    rest = &rest[rest.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(rest.len())..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() || rest.starts_with('>') {
            return out;
        }
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>')).unwrap_or(rest.len());
        let name = &rest[..end.max(rest.chars().next().map_or(0, char::len_utf8))];
        rest = &rest[name.len()..];
        let Some(value) = rest.trim_start().strip_prefix('=').map(str::trim_start) else {
            out.push((name, ""));
            continue;
        };
        let (value, after) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
            _ => value.split_at(value.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(value.len())),
        };
        out.push((name, value));
        rest = after;
    }
}

pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    attributes(tag).into_iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value)
}

/// Whether a tag's `itemtype` is one of Skype's schema, `Mention` or `Reply`.
pub(crate) fn is_item(tag: &str, kind: &str) -> bool {
    attribute(tag, "itemtype").and_then(|t| t.rsplit_once('/')).is_some_and(|(_, name)| name == kind)
}

pub(crate) fn tag_name(tag: &str) -> String {
    let name = tag.trim_start_matches(['<', '/']);
    name[..name.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(name.len())].to_ascii_lowercase()
}

const VOID: [&str; 7] = ["br", "hr", "img", "input", "meta", "link", "source"];

/// A tag `html` holds, with where it starts and ends.
pub(crate) struct Tag<'a> {
    pub name: String,
    pub closing: bool,
    /// Between its `<` and `>`.
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
}

/// The next tag of `html` from byte `from`, comments aside.
pub(crate) fn next_tag(html: &str, mut from: usize) -> Option<Tag<'_>> {
    loop {
        let start = from + html.get(from..)?.find('<')?;
        let rest = &html[start..];
        if rest.starts_with("<!--") {
            from = start + rest.find("-->")? + 3;
            continue;
        }
        let end = tag_end(rest)?;
        let text = &rest[1..end];
        return Some(Tag { name: tag_name(text), closing: text.starts_with('/'), text, start, end: start + end + 1 });
    }
}

/// Every tag of `html`, in order.
pub(crate) fn tags(html: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let tag = next_tag(html, from)?;
        from = tag.end;
        Some(tag)
    })
}

/// Where the content of the element opened by `open` ends and where the
/// element itself does; an unclosed one runs to the end.
pub(crate) fn element_end(html: &str, open: &Tag) -> (usize, usize) {
    if VOID.contains(&open.name.as_str()) || open.text.ends_with('/') {
        return (open.end, open.end);
    }
    let mut depth = 1;
    let mut from = open.end;
    while let Some(tag) = next_tag(html, from) {
        from = tag.end;
        if tag.name == open.name && !(tag.text.ends_with('/') && !tag.closing) {
            depth = if tag.closing { depth - 1 } else { depth + 1 };
            if depth == 0 {
                return (tag.start, tag.end);
            }
        }
    }
    (html.len(), html.len())
}

/// The elements of `html` that `wanted` picks, whole, the outermost only.
pub(crate) fn elements<'a>(html: &'a str, wanted: impl Fn(&Tag) -> bool) -> Vec<(Tag<'a>, &'a str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(tag) = next_tag(html, from) {
        from = tag.end;
        if !tag.closing && wanted(&tag) {
            let (_, end) = element_end(html, &tag);
            from = end;
            out.push((Tag { ..tag }, &html[tag.start..end]));
        }
    }
    out
}

/// `html` cut into its outermost elements and the text between them.
pub(crate) fn blocks(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(tag) = next_tag(html, from) {
        if tag.start > from {
            out.push(&html[from..tag.start]);
        }
        from = if tag.closing { tag.end } else { element_end(html, &tag).1 };
        out.push(&html[tag.start..from]);
    }
    if from < html.len() {
        out.push(&html[from..]);
    }
    out
}

/// `html` without the elements `gone` picks by their tag.
pub(crate) fn without(html: &str, gone: impl Fn(&str) -> bool) -> String {
    let mut out = String::new();
    let mut from = 0;
    while let Some(tag) = next_tag(html, from) {
        let picked = !tag.closing && gone(tag.text);
        out.push_str(&html[from..if picked { tag.start } else { tag.end }]);
        from = if picked { element_end(html, &tag).1 } else { tag.end };
    }
    out + &html[from..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attribute_is_read_by_its_whole_name_and_value() {
        let tag = r#"a data-href="A" HREF = 'B>c' title=x/y hidden"#;
        assert_eq!(attribute(tag, "href"), Some("B>c"));
        assert_eq!((attribute(tag, "title"), attribute(tag, "hidden")), (Some("x/y"), Some("")));
        assert_eq!(attribute(tag, "ref"), None);
        assert_eq!(tag_end(r#"<a title="a>b" x='"'>c>"#), Some(20));
        assert_eq!(tag_end(r#"<p it"s>"#), Some(7));
        assert_eq!(tag_end(r#"<p a="open>x"#), Some(10), "an open quote does not swallow the message");
        assert!(is_item(r#"span itemtype="http://schema.skype.com/Mention""#, "Mention"));
    }

    #[test]
    fn blocks_are_the_outermost_elements() {
        assert_eq!(
            blocks("a<p>b<br></p><div><div>c</div></div> <img src=x><p>open"),
            ["a", "<p>b<br></p>", "<div><div>c</div></div>", " ", "<img src=x>", "<p>open"]
        );
        let found = elements("<p><video a>x<video>y</video></video></p><video b/>", |t| t.name == "video");
        let found: Vec<&str> = found.into_iter().map(|(_, html)| html).collect();
        assert_eq!(found, ["<video a>x<video>y</video></video>", "<video b/>"]);
    }
}
