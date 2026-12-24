//! What a message carries beside its words: pasted pictures, GIFs, stickers,
//! video clips and files on Teams' object store, and Skype's `<URIObject>`.

use serde_json::{Value, json};

use crate::entities::decode;
use crate::html::{Tag, attribute, element_end, is_item, next_tag};
use crate::marks;
use crate::translate::html_to_markdown;

const GATEWAY: &str = ".asyncgw.teams.microsoft.com";
const SKYPE_STORE: &str = ".asm.skype.com";

/// The name a voice note is shown and saved under: Teams gives it none.
pub(crate) const VOICE: &str = "voice-message";

fn safe(url: &str) -> Option<url::Url> {
    url::Url::parse(url).ok().filter(|u| u.scheme() == "https" && u.username().is_empty() && u.password().is_none())
}

fn on_host(url: &url::Url, suffix: &str) -> bool {
    url.host_str().is_some_and(|h| h.ends_with(suffix))
}

/// The view of an object on Teams' store this url reads
/// (`/v1/objects/<id>/views/<view>`), by the regional gateway's host or by
/// Skype's older name for the same store.
pub(crate) fn object_view(url: &str) -> Option<String> {
    let url = safe(url).filter(|u| on_host(u, GATEWAY) || on_host(u, SKYPE_STORE))?;
    let (id, view) = url.path().strip_prefix("/v1/objects/")?.split_once("/views/")?;
    (!id.is_empty() && !view.is_empty()).then(|| view.to_owned())
}

/// An object of Teams' store, or a foreign image through its proxy
/// (`/urlp/v1/url/content?url=…`, a card's logo), both read with the skype
/// token (verified live 2026-10-24 and 2026-12-10).
pub fn is_teams_image(url: &str) -> bool {
    object_view(url).is_some() || safe(url).is_some_and(|u| on_host(&u, GATEWAY) && u.path() == "/urlp/v1/url/content")
}

/// Where a store object is read from: one named by Skype's host is asked of the
/// account's own gateway, so the token never leaves it.
pub fn routed(url: &str, ams: &str) -> String {
    match safe(url) {
        Some(parsed) if on_host(&parsed, SKYPE_STORE) && ams.starts_with("https://") => {
            format!("{}{}", ams.trim_end_matches('/'), parsed.path())
        }
        _ => url.to_owned(),
    }
}

/// A GIF Teams' picker inserts: an `<img>` on Giphy's media hosts, fetched
/// without credentials like any other site's image.
pub fn is_giphy(url: &str) -> bool {
    safe(url).is_some_and(|u| u.host_str() == Some("giphy.com") || on_host(&u, ".giphy.com"))
}

/// A sticker of Teams' picker: a public file on one of Microsoft's CDNs,
/// fetched without credentials too.
fn is_sticker(url: &str) -> bool {
    const HOSTS: [&str; 2] = ["teams.public.onecdn.static.microsoft", "statics.teams.cdn.office.net"];
    safe(url)
        .is_some_and(|u| u.host_str().is_some_and(|h| HOSTS.contains(&h)) && u.path().starts_with("/evergreen-assets/"))
}

pub(crate) fn image(url: &str, title: Option<&str>, width: Option<i64>, height: Option<i64>) -> Value {
    let mut a = json!({ "image_url": url });
    if let Some(title) = title {
        a["title"] = json!(title);
    }
    if let (Some(w), Some(h)) = (width.filter(|w| *w > 0), height.filter(|h| *h > 0)) {
        a["image_dimensions"] = json!({ "width": w, "height": h });
    }
    a
}

fn size(tag: &str, name: &str) -> Option<i64> {
    let value = attribute(tag, name)?.trim();
    value[..value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len())].parse().ok()
}

/// The pictures, clips and files of a message's HTML, in its order; what a
/// quoted message holds is left to its quote, emoji to the text.
pub(crate) fn attachments(html: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(tag) = next_tag(html, from) {
        from = tag.end;
        if tag.closing {
            continue;
        }
        match tag.name.as_str() {
            "blockquote" if is_item(tag.text, "Reply") || is_item(tag.text, "Forward") => {
                from = element_end(html, &tag).1;
            }
            "img" => out.extend(picture(tag.text)),
            "video" | "audio" => {
                let (inside, end) = element_end(html, &tag);
                out.extend(clip(&tag, &html[tag.end..inside]));
                from = end;
            }
            "a" => {
                let (inside, _) = element_end(html, &tag);
                out.extend(linked_object(tag.text, &html[tag.end..inside]));
            }
            _ => {}
        }
    }
    out
}

fn picture(tag: &str) -> Option<Value> {
    if ["Emoji", "CustomEmoji", "EmojiAsImage"].iter().any(|kind| is_item(tag, kind)) {
        return None;
    }
    let src = attribute(tag, "src").map(decode)?;
    let (width, height) = (size(tag, "width"), size(tag, "height"));
    if is_teams_image(&src) {
        return Some(image(&src, None, width, height));
    }
    let alt = attribute(tag, "alt").map(decode).filter(|alt| !alt.trim().is_empty());
    let title = if is_sticker(&src) {
        alt.unwrap_or_else(|| "Sticker".to_owned())
    } else if is_item(tag, "Giphy") || is_giphy(&src) {
        "GIF".to_owned()
    } else {
        return None;
    };
    let mut shown = image(&src, Some(&title), width, height);
    shown["title_link"] = json!(src);
    Some(shown)
}

/// A clip recorded in Teams: `<video itemtype=".../AMSVideo" src>`, or its
/// `<source src>`.
fn clip(tag: &Tag, inside: &str) -> Option<Value> {
    let src = attribute(tag.text, "src").map(decode).or_else(|| {
        let source = next_tag(inside, 0).filter(|t| t.name == "source")?;
        attribute(source.text, "src").map(decode)
    })?;
    object_view(&src)?;
    Some(if tag.name == "audio" { audio(&src) } else { json!({ "video_url": src, "title": "video-clip" }) })
}

pub(crate) fn audio(url: &str) -> Value {
    json!({ "audio_url": url, "title": VOICE })
}

/// A link to an object of the store, which no browser can open: the file it is.
fn linked_object(tag: &str, inside: &str) -> Option<Value> {
    let href = attribute(tag, "href").map(decode)?;
    let view = object_view(&href)?;
    let label = marks::unescape(&html_to_markdown(inside)).replace('\n', " ");
    let label = Some(label.trim()).filter(|l| !l.is_empty() && !l.starts_with("https://"));
    Some(object(&href, &view, label))
}

fn object(url: &str, view: &str, name: Option<&str>) -> Value {
    match view.split('/').next().unwrap_or_default() {
        "audio" => json!({ "audio_url": url, "title": name.unwrap_or(VOICE) }),
        "video" => json!({ "video_url": url, "title": name.unwrap_or("video-clip") }),
        view if view.starts_with("img") || view.starts_with("thumb") => image(url, name, None, None),
        _ => json!({ "title": name.unwrap_or("file"), "title_link": url, "type": "file" }),
    }
}

/// Skype's media message, `<URIObject type="File.1/PDF.1" uri=…>` with an
/// `<OriginalName v=…>`: a picture, sticker, clip, voice note or file, only its
/// name where the media itself is out of reach.
pub(crate) fn uri_object(content: &str) -> Option<Value> {
    let mut tags = crate::html::tags(content).filter(|tag| !tag.closing);
    let tag = tags.find(|tag| tag.name == "uriobject")?;
    let read = |tag: &Tag, name: &str| {
        attribute(tag.text, name).map(decode).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    };
    let kind = read(&tag, "type").unwrap_or_default().to_ascii_lowercase();
    let view = match kind.split(['.', '/']).next().unwrap_or_default() {
        "picture" | "sticker" => "imgo",
        "video" => "video",
        "audio" => "audio",
        "file" => "original",
        _ => return None,
    };
    let (mut name, mut bytes) = (None, None);
    for inner in tags {
        match inner.name.as_str() {
            "originalname" => name = name.or_else(|| read(&inner, "v")),
            "filesize" => bytes = bytes.or_else(|| read(&inner, "v")?.parse::<i64>().ok()),
            _ => {}
        }
    }
    let name = name.or_else(|| read(&tag, "alt"));
    let url = read(&tag, "uri")
        .map(|uri| if uri.contains("/views/") { uri } else { format!("{}/views/{view}", uri.trim_end_matches('/')) });
    match url.filter(|url| object_view(url).is_some()) {
        Some(url) if view == "imgo" => {
            Some(image(&url, name.as_deref(), size(tag.text, "width"), size(tag.text, "height")))
        }
        Some(url) => {
            let mut out = object(&url, view, name.as_deref());
            if let Some(bytes) = bytes.filter(|_| view == "original") {
                out["size"] = json!(bytes);
            }
            Some(out)
        }
        None => name.map(|name| json!({ "title": name })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_object_is_read_from_the_accounts_own_gateway() {
        let ams = "https://fr-prod.asyncgw.teams.microsoft.com/";
        let old = "https://us-api.asm.skype.com/v1/objects/0-wus-d1-ab/views/video";
        assert!(is_teams_image(old));
        assert_eq!(routed(old, ams), "https://fr-prod.asyncgw.teams.microsoft.com/v1/objects/0-wus-d1-ab/views/video");
        let own = "https://de-prod.asyncgw.teams.microsoft.com/v1/objects/0-a/views/imgo";
        assert_eq!(routed(own, ams), own);
        assert_eq!(routed(old, ""), old);
        for url in [
            "https://asm.skype.com.evil.example/v1/objects/a/views/imgo",
            "https://us-api.asm.skype.com/v1/users/a/views/imgo",
            "https://me@us-api.asm.skype.com/v1/objects/a/views/imgo",
            "http://us-api.asm.skype.com/v1/objects/a/views/imgo",
        ] {
            assert!(!is_teams_image(url), "{url}");
        }
    }
}
