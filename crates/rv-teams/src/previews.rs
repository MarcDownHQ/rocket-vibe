//! The link preview Teams' clients put on a message they sent, read from
//! messages Teams web sent (2026-12-19): one `properties.links` entry for the
//! first public link, filled from the URL preview service
//! (`<ams>/urlp/v1/url/info`) and written after the post with
//! `PUT …/messages/<id>/properties?name=links`. Receivers draw what the
//! message carries. YouTube falls back to oEmbed when the extension returns no card.
use serde_json::{Map, Value, json};

pub const YOUTUBE: &str = "com.microsoft.teamspace.tab.youtube";

pub fn youtube_app(entitlements: &Value) -> Option<(&Value, &str)> {
    let definitions = entitlements.pointer("/value/definitions")?;
    let app = definitions
        .get(YOUTUBE)
        .or_else(|| definitions.as_array()?.iter().find(|app| app["id"] == YOUTUBE || app["appId"] == YOUTUBE))?;
    let bot = app.pointer("/messageExtensions/0/botId")?.as_str()?;
    let valid =
        bot.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && bot.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-');
    (valid && app["isBlocked"] != true && app["isDisabled"] != true).then_some((app, bot))
}

pub fn youtube_card(app: &Value, response: &Value) -> Option<Value> {
    let result = &response["composeExtension"];
    let attachment = result.pointer("/attachments/0")?;
    let content = &attachment["content"];
    if result["type"] != "result"
        || attachment["contentType"] != "application/vnd.microsoft.card.adaptive"
        || content["type"] != "AdaptiveCard"
        || content["body"].as_array()?.is_empty()
    {
        return None;
    }
    let mut card = json!({"appId":YOUTUBE,"appName":app["name"].as_str().unwrap_or("YouTube"),
        "contentType":attachment["contentType"], "content":content});
    if let Some(icon) = app["largeImageUrl"].as_str().filter(|url| url.starts_with("https://")) {
        card["appIcon"] = json!(icon);
    }
    Some(card)
}

pub fn attach_card(body: &mut Value, link: &str, mut card: Value, id: &str) {
    card["cardClientId"] = json!(id);
    body["properties"]["cards"] = json!(json!([card]).to_string());
    body["properties"]["links"] =
        json!(json!([{"@type":HYPERLINK,"url":link,"itemid":"0","previewenabled":false}]).to_string());
    let html = body["content"].as_str().unwrap_or_default();
    body["content"] = json!(format!("{html}{}", card_span(id)));
}

pub fn card_span(id: &str) -> String {
    format!(
        r#"<span class="inline-compose-card" itemid="{id}" itemscope="" itemtype="http://schema.skype.com/InputExtension"><span itemprop="cardId" content="{id}"></span></span>"#
    )
}

pub const HYPERLINK: &str = "http://schema.skype.com/HyperLink";

/// The first public link of a message's HTML, outside code (`to_html`
/// writes every address as `<a href="…">`, none inside code). Microsoft's
/// own documents and Teams' links are not previewed.
pub fn first_link(html: &str) -> Option<String> {
    let mut rest = html;
    while let Some(at) = rest.find("<a href=\"") {
        rest = &rest[at + 9..];
        let href = unescape(&rest[..rest.find('"')?]);
        if public(&href) {
            return Some(href);
        }
    }
    None
}

fn public(link: &str) -> bool {
    let Ok(url) = url::Url::parse(link) else { return false };
    let Some(host) = url.host_str() else { return false };
    let own = [
        "sharepoint.com",
        "onedrive.live.com",
        "1drv.ms",
        "office.com",
        "office365.com",
        "microsoft365.com",
        "live.com",
        "teams.microsoft.com",
        "skype.com",
    ];
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && !own.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The video id of a YouTube watch, short or Shorts link.
pub fn youtube_id(link: &str) -> Option<String> {
    let url = url::Url::parse(link).ok()?;
    let host = url.host_str()?.trim_start_matches("www.").trim_start_matches("m.");
    let id = match host {
        "youtu.be" => url.path_segments()?.next()?.to_owned(),
        "youtube.com" | "music.youtube.com" => match url.path() {
            "/watch" => url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned(),
            path => path.strip_prefix("/shorts/")?.split('/').next()?.to_owned(),
        },
        _ => return None,
    };
    (id.len() >= 6 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then_some(id)
}

/// `url` through the URL preview service's image proxy, encoded as Teams
/// writes it (lowercase hex).
pub fn proxied(ams: &str, url: &str) -> String {
    format!("{}/urlp/v1/url/content?url={}", ams.trim_end_matches('/'), encode(url))
}

pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02x}"),
        })
        .collect()
}

/// The URL preview service's address for one link.
pub fn info_url(ams: &str, link: &str) -> String {
    format!("{}/urlp/v1/url/info?url={}", ams.trim_end_matches('/'), encode(link))
}

/// A link's entry from the preview service's answer, when it has two of
/// an image, a title and a description.
pub fn link_entry(link: &str, info: &Value) -> Option<Value> {
    let text = |key: &str| info.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    entry(
        link,
        text("thumbnail"),
        info.get("thumbnail_meta").filter(|m| m.is_object()),
        text("title"),
        text("description"),
    )
}

/// A YouTube link's entry from the video's oEmbed answer: its title, its
/// channel and its thumbnail through the preview service's image proxy.
pub fn youtube_entry(ams: &str, link: &str, id: &str, oembed: &Value) -> Option<Value> {
    let text = |key: &str| oembed.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let thumbnail = proxied(ams, &format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
    entry(link, Some(&thumbnail), None, Some(text("title")?), text("author_name"))
}

fn entry(
    link: &str,
    image: Option<&str>,
    meta: Option<&Value>,
    title: Option<&str>,
    description: Option<&str>,
) -> Option<Value> {
    if [image.is_some(), title.is_some(), description.is_some()].iter().filter(|x| **x).count() < 2 {
        return None;
    }
    let mut preview = Map::new();
    if let Some(image) = image {
        preview.insert("previewurl".into(), json!(image));
        if let Some(meta) = meta {
            preview.insert("previewmeta".into(), meta.clone());
        }
    }
    if let Some(title) = title {
        preview.insert("title".into(), json!(title));
    }
    if let Some(description) = description {
        preview.insert("description".into(), json!(description));
    }
    Some(json!({"@type": HYPERLINK, "itemid": "0", "url": link, "previewenabled": true, "preview": preview}))
}

/// The body of the `PUT …/properties?name=links` that puts `entry` on a message.
pub fn links_property(entry: &Value) -> Value {
    json!({"links": Value::Array(vec![entry.clone()]).to_string()})
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMS: &str = "https://fr-prod.asyncgw.teams.microsoft.com";

    #[test]
    fn only_a_live_entitled_youtube_extension_can_build_a_card() {
        let mut app = json!({"id":YOUTUBE,"messageExtensions":[{"botId":"11111111-2222-3333-4444-555555555555"}]});
        assert!(youtube_app(&json!({"value":{"definitions":[app]}})).is_some());
        app["isBlocked"] = json!(true);
        assert!(youtube_app(&json!({"value":{"definitions":[app]}})).is_none());
        assert!(youtube_card(&app, &json!({"composeExtension":{"type":"auth"}})).is_none());
    }

    #[test]
    fn finds_the_first_public_link_and_youtube_ids() {
        let html = r#"<p>see <code>https://no.example</code> <a href="https://contoso.sharepoint.com/x">doc</a> <a href="https://a.example/?x=1&amp;y=2">a</a> <a href="https://b.example">b</a></p>"#;
        assert_eq!(first_link(html).as_deref(), Some("https://a.example/?x=1&y=2"));
        assert_eq!(first_link("<p>plain</p>"), None);
        assert_eq!(first_link(r#"<a href="https://teams.microsoft.com/l/x">t</a>"#), None);
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=AbCdEf12345&t=3").as_deref(), Some("AbCdEf12345"));
        assert_eq!(youtube_id("https://youtu.be/AbCdEf12345?si=x").as_deref(), Some("AbCdEf12345"));
        assert_eq!(youtube_id("https://m.youtube.com/shorts/AbCdEf12345").as_deref(), Some("AbCdEf12345"));
        assert_eq!(youtube_id("https://youtube.com.evil.example/watch?v=AbCdEf12345"), None);
        assert_eq!(youtube_id("https://www.youtube.com/channel/x"), None);
    }

    #[test]
    fn a_link_entry_from_the_preview_service() {
        let info: Value = serde_json::from_str(include_str!("../tests/fixtures/urlp-info.json")).unwrap();
        let entry = link_entry("https://www.example.org/", &info).unwrap();
        assert_eq!(
            entry,
            json!({"@type": HYPERLINK, "itemid": "0", "url": "https://www.example.org/", "previewenabled": true,
                "preview": {
                    "previewurl": "https://fr-prod.asyncgw.teams.microsoft.com/urlp/v1/url/image/Thumbnail?url=https%3a%2f%2fwww.example.org%2fsocial.jpg",
                    "previewmeta": {"width": 240, "height": 240},
                    "title": "Example Domain",
                    "description": "An illustrative page."}})
        );
        assert_eq!(link_entry("https://x.example", &json!({"title": "T"})), None);
        assert_eq!(link_entry("https://x.example", &json!({"title": "  ", "description": "D"})), None);
        assert_eq!(
            link_entry("https://x.example", &json!({"title": "T", "description": "D"})).unwrap()["preview"],
            json!({"title": "T", "description": "D"})
        );
        let put = links_property(&entry);
        let links: Value = serde_json::from_str(put["links"].as_str().unwrap()).unwrap();
        assert_eq!(links, json!([entry]));
    }

    #[test]
    fn a_youtube_entry_from_oembed() {
        let oembed = json!({"title": "A short film", "author_name": "Some channel"});
        assert_eq!(
            youtube_entry(AMS, "https://youtu.be/AbCdEf12345", "AbCdEf12345", &oembed).unwrap(),
            json!({"@type": HYPERLINK, "itemid": "0", "url": "https://youtu.be/AbCdEf12345", "previewenabled": true,
                "preview": {
                    "previewurl": "https://fr-prod.asyncgw.teams.microsoft.com/urlp/v1/url/content?url=https%3a%2f%2fi.ytimg.com%2fvi%2fAbCdEf12345%2fmqdefault.jpg",
                    "title": "A short film",
                    "description": "Some channel"}})
        );
        assert_eq!(youtube_entry(AMS, "https://youtu.be/x", "x", &json!({})), None);
    }
}
