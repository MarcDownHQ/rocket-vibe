//! What a message carries besides its text: quoted messages, files, link
//! previews the server fetched, and video links found in the text.

use serde_json::{Map, Value};

use crate::media::{ImageAttachment, image_attachments};
pub use rv_provider::text::{decode_entities, is_web_link};

/// Nesting the server keeps with `Message_QuoteChainLimit` at its default.
pub const QUOTE_DEPTH: usize = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub unavailable: bool,
    /// A post the text links to, previewed by the server (Mattermost): shown under the text.
    pub below: bool,
    pub link: String,
    pub author: Option<String>,
    pub text: String,
    /// The quoted message's parsed markdown, serialized.
    pub md: Option<String>,
    pub images: Vec<ImageAttachment>,
    pub files: Vec<FileAttachment>,
    pub quotes: Vec<Quote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Audio,
    Video,
    Pdf,
    Text,
    Other,
}

/// Past these sizes a preview is not fetched unasked: a video's first image,
/// a PDF's first page, a text's first lines.
pub const VIDEO_POSTER_MAX_BYTES: i64 = 25 * 1024 * 1024;
pub const PDF_PREVIEW_MAX_BYTES: i64 = 10 * 1024 * 1024;
pub const TEXT_PREVIEW_MAX_BYTES: i64 = 256 * 1024;

const TEXT_MIMES: &[&str] = &[
    "application/json",
    "application/xml",
    "application/x-yaml",
    "application/yaml",
    "application/toml",
    "application/javascript",
    "application/x-javascript",
    "application/x-sh",
    "application/x-shellscript",
    "application/sql",
    "application/x-ndjson",
];

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv", "ogv", "3gp"];
const AUDIO_EXTENSIONS: &[&str] = &["mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "flac", "weba"];
const TEXT_EXTENSIONS: &[&str] = &[
    "txt",
    "text",
    "md",
    "markdown",
    "log",
    "csv",
    "tsv",
    "json",
    "jsonl",
    "ndjson",
    "xml",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "properties",
    "rs",
    "py",
    "js",
    "mjs",
    "cjs",
    "ts",
    "tsx",
    "jsx",
    "java",
    "kt",
    "kts",
    "swift",
    "go",
    "rb",
    "php",
    "c",
    "h",
    "cc",
    "cpp",
    "hpp",
    "cs",
    "sh",
    "bash",
    "zsh",
    "sql",
    "html",
    "htm",
    "css",
    "scss",
    "diff",
    "patch",
    "gradle",
    "lua",
    "pl",
    "r",
    "dart",
    "vue",
    "svelte",
];

impl FileKind {
    /// What a file is from its MIME when that names a type, else from its
    /// name's extension. Rocket.Chat's `format` is a label (`PDF`), not a MIME.
    pub fn of(mime: Option<&str>, name: &str) -> FileKind {
        let mime = mime
            .map(|m| m.trim().to_ascii_lowercase())
            .filter(|m| m.contains('/') && m != "application/octet-stream" && m != "binary/octet-stream");
        if let Some(mime) = mime {
            let essence = mime.split(';').next().unwrap_or_default().trim();
            return if essence.starts_with("video/") {
                FileKind::Video
            } else if essence.starts_with("audio/") {
                FileKind::Audio
            } else if essence == "application/pdf" {
                FileKind::Pdf
            } else if essence.starts_with("text/") || TEXT_MIMES.contains(&essence) {
                FileKind::Text
            } else {
                FileKind::Other
            };
        }
        let last = name.rsplit('/').next().unwrap_or_default();
        let last = last.split(['?', '#']).next().unwrap_or_default();
        let Some((_, extension)) = last.rsplit_once('.') else { return FileKind::Other };
        let extension = extension.to_ascii_lowercase();
        let extension = extension.as_str();
        if VIDEO_EXTENSIONS.contains(&extension) {
            FileKind::Video
        } else if AUDIO_EXTENSIONS.contains(&extension) {
            FileKind::Audio
        } else if extension == "pdf" {
            FileKind::Pdf
        } else if TEXT_EXTENSIONS.contains(&extension) {
            FileKind::Text
        } else {
            FileKind::Other
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileAttachment {
    pub kind: FileKind,
    /// Relative to the server for uploads.
    pub url: String,
    pub title: String,
    pub size: Option<i64>,
    pub mime: Option<String>,
    pub description: Option<String>,
}

impl FileAttachment {
    /// Whether its preview may be fetched without being asked: its size is
    /// known and small enough for its kind.
    pub fn previews_unasked(&self) -> bool {
        let cap = match self.kind {
            FileKind::Video => VIDEO_POSTER_MAX_BYTES,
            FileKind::Pdf => PDF_PREVIEW_MAX_BYTES,
            FileKind::Text => TEXT_PREVIEW_MAX_BYTES,
            FileKind::Audio | FileKind::Other => return false,
        };
        self.size.is_some_and(|size| size > 0 && size <= cap)
    }
}

/// Lines of a text file's preview shown folded, and at most unfolded.
pub const TEXT_PREVIEW_LINES: usize = 8;
pub const TEXT_EXPANDED_LINES: usize = 200;
const TEXT_LINE_CHARS: usize = 1000;

/// A text file's first lines, ready to show in monospace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPreview {
    /// At most `TEXT_EXPANDED_LINES`.
    pub lines: Vec<String>,
    /// The file goes on past them.
    pub more: bool,
}

impl TextPreview {
    /// The lines shown folded or unfolded, with an ellipsis line when the
    /// file goes on.
    pub fn shown(&self, expanded: bool) -> String {
        let take = if expanded { TEXT_EXPANDED_LINES } else { TEXT_PREVIEW_LINES };
        let mut out = self.lines.iter().take(take).cloned().collect::<Vec<_>>().join("\n");
        if expanded && self.more {
            out.push_str("\n…");
        }
        out
    }

    /// Unfolding shows more than folded.
    pub fn folds(&self) -> bool {
        self.lines.len() > TEXT_PREVIEW_LINES || self.more
    }
}

/// The first lines of `bytes`, or None for a binary (a NUL in its first
/// 8 KiB) or empty file.
pub fn text_preview(bytes: &[u8]) -> Option<TextPreview> {
    if bytes[..bytes.len().min(8 * 1024)].contains(&0) {
        return None;
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if text.trim().is_empty() {
        return None;
    }
    let mut all = text.split('\n');
    let lines = all
        .by_ref()
        .take(TEXT_EXPANDED_LINES)
        .map(|line| match line.char_indices().nth(TEXT_LINE_CHARS) {
            Some((at, _)) => format!("{}…", &line[..at]),
            None => line.to_owned(),
        })
        .collect();
    Some(TextPreview { lines, more: all.next().is_some() })
}

/// What a bot or an integration posts: a card with an author, a linked
/// title, text, labelled fields and a colour.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardAttachment {
    /// Markdown shown above the card.
    pub pretext: Option<String>,
    pub author: Option<String>,
    pub title: Option<String>,
    pub link: Option<String>,
    pub text: Option<String>,
    pub color: Option<String>,
    /// A small picture beside the title (`thumb_url`: a bot's logo).
    pub icon: Option<String>,
    /// Label, value, and whether it sits beside the next one.
    pub fields: Vec<(String, String, bool)>,
    /// Its buttons and menus (Mattermost's interactive messages).
    pub actions: Vec<CardAction>,
}

/// What the server answered a button: words for me alone, a page to open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionAnswer {
    pub note: Option<String>,
    pub open: Option<String>,
}

/// A card's button: pressed through the server (`Session::press_card_action`),
/// with the cookie a "visible only to you" post carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardAction {
    pub id: String,
    pub name: String,
    /// `primary`, `danger`, `good`… as the integration asks; empty for the default.
    pub style: String,
    pub cookie: Option<String>,
    /// A menu rather than a button: its choice is sent as `selected_option`.
    pub menu: Option<CardMenu>,
}

/// Where a card menu's choices come from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum MenuSource {
    /// The `options` the integration listed.
    #[default]
    Options,
    /// People of the server, searched (`data_source: "users"`).
    Users,
    /// Channels of the room's team, searched (`data_source: "channels"`).
    Channels,
}

/// A card menu: its listed choices as (label, value), and the value chosen
/// before any press (`default_option`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardMenu {
    pub source: MenuSource,
    pub options: Vec<(String, String)>,
    pub initial: Option<String>,
}

impl CardMenu {
    /// The label of the choice made before any press, when it is a listed one.
    pub fn initial_label(&self) -> Option<&str> {
        let initial = self.initial.as_deref()?;
        self.options.iter().find(|(_, value)| value == initial).map(|(label, _)| label.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkPreview {
    Image {
        url: String,
    },
    Card {
        url: String,
        title: Option<String>,
        description: Option<String>,
        image: Option<String>,
        site: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoLink {
    pub provider: &'static str,
    pub id: String,
    pub url: String,
    pub thumbnail: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
}

/// An X (Twitter) post linked in a message, filled from the server's `urls`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XPost {
    pub id: String,
    /// From the link, then from the server's title; None for `i/web/status` links.
    pub handle: Option<String>,
    /// The post's canonical address, opened in the browser.
    pub url: String,
    /// The author's display name.
    pub name: Option<String>,
    pub text: Option<String>,
    /// The author's photo, X's image for a post without media. A Vibez server drops it.
    pub avatar: Option<String>,
    /// The post's first picture, or its video's first image.
    pub media: Option<String>,
    pub video: bool,
}

fn list(json: Option<&str>) -> Vec<Value> {
    json.and_then(|j| serde_json::from_str::<Vec<Value>>(j).ok()).unwrap_or_default()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(decode_entities).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn is_quote(a: &Value) -> bool {
    a.get("message_link").and_then(Value::as_str).is_some()
}

fn quote_of(a: &Value, depth: usize) -> Quote {
    let unavailable = a.get("native_unavailable").and_then(Value::as_bool) == Some(true);
    let inner = a.get("attachments").map(|v| v.to_string());
    let source = a.get("text").and_then(Value::as_str).unwrap_or_default();
    Quote {
        unavailable,
        below: a.get("permalink_preview").and_then(Value::as_bool) == Some(true),
        link: if unavailable { String::new() } else { text(a, "message_link").unwrap_or_default() },
        author: if unavailable { None } else { text(a, "author_name") },
        text: if unavailable {
            String::new()
        } else if a.get("native_reference").is_some_and(Value::is_object) {
            source.to_owned()
        } else {
            crate::actions::strip_quote_prefix(source).to_owned()
        },
        md: if unavailable { None } else { a.get("md").filter(|v| v.is_array()).map(Value::to_string) },
        images: if unavailable { Vec::new() } else { image_attachments(inner.as_deref()) },
        files: if unavailable { Vec::new() } else { files(inner.as_deref()) },
        quotes: if !unavailable && depth < QUOTE_DEPTH { quotes_at(inner.as_deref(), depth + 1) } else { Vec::new() },
    }
}

fn quotes_at(json: Option<&str>, depth: usize) -> Vec<Quote> {
    list(json).iter().filter(|a| is_quote(a)).map(|a| quote_of(a, depth)).collect()
}

/// The quoted messages, nested up to `QUOTE_DEPTH`.
pub fn quotes(attachments: Option<&str>) -> Vec<Quote> {
    quotes_at(attachments, 1)
}

/// Uploads that are not images: audio, video, anything else.
pub fn files(attachments: Option<&str>) -> Vec<FileAttachment> {
    list(attachments)
        .iter()
        .filter(|a| !is_quote(a) && a.get("image_url").is_none())
        .filter_map(|a| {
            let (kind, url, mime, size) = if let Some(url) = text(a, "audio_url") {
                (FileKind::Audio, url, text(a, "audio_type"), a.get("audio_size"))
            } else if let Some(url) = text(a, "video_url") {
                (FileKind::Video, url, text(a, "video_type"), a.get("video_size"))
            } else {
                let link = text(a, "title_link").filter(|link| is_upload(a, link))?;
                let mime = text(a, "format");
                let name = text(a, "title").filter(|t| t.contains('.')).unwrap_or_else(|| link.clone());
                (FileKind::of(mime.as_deref(), &name), link, mime, a.get("size"))
            };
            Some(FileAttachment {
                kind,
                title: text(a, "title").unwrap_or_else(|| url.rsplit('/').next().unwrap_or_default().to_owned()),
                size: size.and_then(Value::as_i64).or_else(|| a.get("size").and_then(Value::as_i64)),
                description: text(a, "description"),
                url,
                mime,
            })
        })
        .collect()
}

/// A file on the server, not a page elsewhere that a card links to.
fn is_upload(a: &Value, link: &str) -> bool {
    link.starts_with('/')
        || a.get("title_link_download").and_then(Value::as_bool) == Some(true)
        || a.get("type").and_then(Value::as_str) == Some("file")
}

/// Attachments that are neither quotes, images, audio, video nor uploads.
pub fn cards(attachments: Option<&str>) -> Vec<CardAttachment> {
    list(attachments)
        .iter()
        .filter(|a| !is_quote(a) && ["image_url", "audio_url", "video_url"].iter().all(|k| a.get(*k).is_none()))
        .filter(|a| !text(a, "title_link").is_some_and(|link| is_upload(a, &link)))
        .map(|a| {
            let read = |v: &Value, key: &str| {
                if a.get("native_card").and_then(Value::as_bool) == Some(true) {
                    v.get(key).and_then(Value::as_str).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
                } else {
                    text(v, key)
                }
            };
            CardAttachment {
                pretext: read(a, "pretext"),
                author: read(a, "author_name"),
                title: read(a, "title"),
                link: read(a, "title_link"),
                text: read(a, "text"),
                color: read(a, "color"),
                icon: a
                    .get("thumb_url")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
                    .map(str::to_owned),
                fields: a
                    .get("fields")
                    .and_then(Value::as_array)
                    .map(|fields| {
                        fields
                            .iter()
                            .filter_map(|f| {
                                let short = f.get("short").and_then(Value::as_bool).unwrap_or(false);
                                Some((read(f, "title")?, read(f, "value").unwrap_or_default(), short))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                actions: a
                    .get("actions")
                    .and_then(Value::as_array)
                    .map(|actions| {
                        actions
                            .iter()
                            .filter_map(|b| {
                                let menu = card_menu(b);
                                if menu.is_none() && b.get("type").and_then(Value::as_str) == Some("select") {
                                    return None;
                                }
                                Some(CardAction {
                                    id: read(b, "id")?,
                                    name: read(b, "name")?,
                                    style: read(b, "style").unwrap_or_default(),
                                    cookie: read(b, "cookie"),
                                    menu,
                                })
                            })
                            .take(10)
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .filter(|c| {
            c.title.is_some()
                || c.text.is_some()
                || c.pretext.is_some()
                || !c.fields.is_empty()
                || !c.actions.is_empty()
        })
        .collect()
}

fn card_menu(action: &Value) -> Option<CardMenu> {
    if action.get("type").and_then(Value::as_str) != Some("select") {
        return None;
    }
    let source = match action.get("source").and_then(Value::as_str) {
        Some("users") => MenuSource::Users,
        Some("channels") => MenuSource::Channels,
        _ => MenuSource::Options,
    };
    let options: Vec<(String, String)> = action
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| Some((text(o, "text")?, o.get("value").and_then(Value::as_str)?.to_owned())))
        .take(500)
        .collect();
    (source != MenuSource::Options || !options.is_empty()).then(|| CardMenu {
        source,
        options,
        initial: action.get("default").and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_owned),
    })
}

/// "1.4 MB", "830 KB", "12 B".
pub fn human_size(bytes: i64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 10.0 { format!("{value:.1} {}", UNITS[unit]) } else { format!("{value:.0} {}", UNITS[unit]) }
}

fn first(meta: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    let meta = Value::Object(meta.clone());
    keys.iter().find_map(|k| text(&meta, k))
}

fn host(url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_owned();
    Some(host.strip_prefix("www.").map(str::to_owned).unwrap_or(host))
}

fn is_image(entry: &Value, url: &str) -> bool {
    let content_type = entry.pointer("/headers/contentType").and_then(Value::as_str).unwrap_or_default();
    if content_type.starts_with("image/") && !content_type.contains("svg") {
        return true;
    }
    let path = url.split(['?', '#']).next().unwrap_or_default().to_lowercase();
    [".jpg", ".jpeg", ".png", ".gif", ".webp", ".avif", ".bmp"].iter().any(|ext| path.ends_with(ext))
}

/// Previews of the message's links, video links and X posts left to
/// `video_links` and `x_posts`.
pub fn link_previews(urls: Option<&str>, max: usize) -> Vec<LinkPreview> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for entry in list(urls) {
        if out.len() >= max {
            break;
        }
        let Some(url) = entry.get("url").and_then(Value::as_str).filter(|u| is_web_link(u)) else { continue };
        if seen.iter().any(|s| s == url) || video_id(url).is_some() || x_post_id(url).is_some() {
            continue;
        }
        let preview = if entry.get("native_preview").is_some() {
            crate::native::link_previews::from_entry(&entry).and_then(|(p, image)| match p.kind {
                rv_protocol::link_previews::PreviewKind::Image => {
                    (!image.is_empty()).then_some(LinkPreview::Image { url: image })
                }
                rv_protocol::link_previews::PreviewKind::Page => Some(LinkPreview::Card {
                    url: p.url,
                    title: p.title,
                    description: p.description,
                    image: (!image.is_empty()).then_some(image),
                    site: p.site,
                }),
            })
        } else if is_image(&entry, url) {
            Some(LinkPreview::Image { url: url.to_owned() })
        } else if let Some(meta) = entry.get("meta").and_then(Value::as_object) {
            let title = first(meta, &["ogTitle", "oembedTitle", "twitterTitle", "pageTitle"]);
            // A WhatsApp preview's thumbnail comes from its message, through the helper.
            let image = first(meta, &["ogImage", "twitterImage", "oembedThumbnailUrl"])
                .filter(|i| is_web_link(i) || i.starts_with(crate::whatsapp::MEDIA_LINK));
            (title.is_some() || image.is_some()).then(|| LinkPreview::Card {
                url: url.to_owned(),
                description: first(meta, &["ogDescription", "twitterDescription", "description", "oembedAuthorName"]),
                site: first(meta, &["ogSiteName", "oembedProviderName"]).or_else(|| host(url)),
                title,
                image,
            })
        } else {
            None
        };
        if let Some(p) = preview {
            seen.push(url.to_owned());
            out.push(p);
        }
    }
    out
}

fn take_id(rest: &str, allowed: impl Fn(char) -> bool, exact: Option<usize>) -> Option<String> {
    let id: String = rest.chars().take_while(|c| allowed(*c)).collect();
    match exact {
        Some(n) if id.chars().count() >= n => Some(id.chars().take(n).collect()),
        Some(_) => None,
        None => (!id.is_empty()).then_some(id),
    }
}

fn youtube_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// (provider, id) of a YouTube, Dailymotion or Vimeo link.
fn video_id(link: &str) -> Option<(&'static str, String)> {
    let mut rest = link;
    for scheme in ["https://", "http://"] {
        rest = rest.strip_prefix(scheme).unwrap_or(rest);
    }
    for sub in ["www.", "m."] {
        rest = rest.strip_prefix(sub).unwrap_or(rest);
    }
    if let Some(r) = rest.strip_prefix("youtu.be/") {
        return take_id(r, youtube_char, Some(11)).map(|id| ("YouTube", id));
    }
    if let Some(r) = rest.strip_prefix("youtube.com/") {
        for prefix in ["shorts/", "embed/", "live/", "v/"] {
            if let Some(r) = r.strip_prefix(prefix) {
                return take_id(r, youtube_char, Some(11)).map(|id| ("YouTube", id));
            }
        }
        let query = r.strip_prefix("watch?")?;
        let v = query.split('&').find_map(|pair| pair.strip_prefix("v="))?;
        return take_id(v, youtube_char, Some(11)).map(|id| ("YouTube", id));
    }
    if let Some(r) = rest.strip_prefix("dailymotion.com/video/").or_else(|| rest.strip_prefix("dai.ly/")) {
        return take_id(r, |c| c.is_ascii_alphanumeric(), None).map(|id| ("Dailymotion", id));
    }
    if let Some(r) = rest.strip_prefix("vimeo.com/") {
        return take_id(r, |c| c.is_ascii_digit(), None).map(|id| ("Vimeo", id));
    }
    None
}

/// Video links in the text, in order, titled from the server's `urls` when it has them.
pub fn video_links(text: &str, urls: Option<&str>, max: usize) -> Vec<VideoLink> {
    let entries = list(urls);
    let native = entries.iter().any(|e| e.get("native_message").is_some());
    let titles: Vec<(String, Option<String>, Option<String>)> = entries
        .iter()
        .filter_map(|e| {
            let (_, id) = video_id(e.get("url")?.as_str()?)?;
            if e.get("native_preview").is_some() {
                let (preview, _) = crate::native::link_previews::from_entry(e)?;
                return Some((id, preview.title, preview.site));
            }
            let meta = e.get("meta")?.as_object()?;
            Some((
                id,
                first(meta, &["oembedTitle", "ogTitle", "twitterTitle", "pageTitle"]),
                first(meta, &["oembedAuthorName", "ogSiteName"]),
            ))
        })
        .collect();
    let mut out: Vec<VideoLink> = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || "<>\"'()[]".contains(c)) {
        if out.len() >= max {
            break;
        }
        let Some((provider, id)) = video_id(token) else { continue };
        if out.iter().any(|v| v.provider == provider && v.id == id) {
            continue;
        }
        let (url, thumbnail) = match provider {
            "YouTube" => (
                format!("https://www.youtube.com/watch?v={id}"),
                Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
            ),
            "Dailymotion" => (
                format!("https://www.dailymotion.com/video/{id}"),
                Some(format!("https://www.dailymotion.com/thumbnail/video/{id}")),
            ),
            _ => (format!("https://vimeo.com/{id}"), None),
        };
        let (title, author) =
            titles.iter().find(|(i, _, _)| *i == id).map(|(_, t, a)| (t.clone(), a.clone())).unwrap_or_default();
        let thumbnail = if native {
            entries.iter().find_map(|e| {
                let (_, found) = video_id(e.get("url")?.as_str()?)?;
                if found != id {
                    return None;
                }
                let (_, image) = crate::native::link_previews::from_entry(e)?;
                (!image.is_empty()).then_some(image)
            })
        } else {
            // A WhatsApp sender's own thumbnail beats asking the video site.
            entries
                .iter()
                .find_map(|e| {
                    let (_, found) = video_id(e.get("url")?.as_str()?)?;
                    let image = e.pointer("/meta/ogImage")?.as_str()?;
                    (found == id && image.starts_with(crate::whatsapp::MEDIA_LINK)).then(|| image.to_owned())
                })
                .or(thumbnail)
        };
        out.push(VideoLink { provider, id, url, thumbnail, title, author });
    }
    out
}

/// An X handle: 1 to 15 of `[A-Za-z0-9_]`.
fn is_x_handle(handle: &str) -> bool {
    (1..=15).contains(&handle.len()) && handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// (handle, post id) of an X post link: `x.com/<handle>/status/<id>`, the
/// same on `twitter.com` and its `www.` and `mobile.` hosts, and the
/// handle-less `x.com/i/web/status/<id>`.
fn x_post_id(link: &str) -> Option<(Option<String>, String)> {
    let mut rest = link;
    for scheme in ["https://", "http://"] {
        rest = rest.strip_prefix(scheme).unwrap_or(rest);
    }
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("mobile.")).unwrap_or(&host);
    if host != "x.com" && host != "twitter.com" {
        return None;
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let segments: Vec<&str> = path.split('/').collect();
    let (handle, id) = match segments.as_slice() {
        ["i", "web", "status", id, ..] => (None, *id),
        [handle, "status" | "statuses", id, ..] => {
            if !is_x_handle(handle) {
                return None;
            }
            // `x.com/i/status/<id>` is X's own handle-less form, not a user named "i".
            ((!handle.eq_ignore_ascii_case("i")).then_some(*handle), *id)
        }
        _ => return None,
    };
    // Punctuation may follow the id in a sentence, a letter may not.
    let digits = &id[..id.find(|c: char| !c.is_ascii_digit()).unwrap_or(id.len())];
    if !(1..=20).contains(&digits.len()) || id[digits.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some((handle.map(str::to_owned), digits.to_owned()))
}

/// The post id of an X post link, None for any other link.
pub fn x_post_id_of(link: &str) -> Option<String> {
    x_post_id(link).map(|(_, id)| id)
}

/// X titles a post `"<name> (@<handle>) on X"`: the name and handle, or the
/// whole title as the name.
fn split_x_title(title: &str) -> (String, Option<String>) {
    let split = title
        .strip_suffix(" on X")
        .or_else(|| title.strip_suffix(" on Twitter"))
        .and_then(|t| t.strip_suffix(')'))
        .and_then(|t| t.rsplit_once(" (@"))
        .filter(|(_, h)| is_x_handle(h));
    match split {
        Some((name, handle)) if !name.trim().is_empty() => (name.trim().to_owned(), Some(handle.to_owned())),
        Some((_, handle)) => (handle.to_owned(), Some(handle.to_owned())),
        None => (title.to_owned(), None),
    }
}

/// What X's image of a post shows, by its path: the author's photo, a
/// video's first image, or a picture.
fn x_image(url: &str) -> (bool, bool) {
    let path = url::Url::parse(url)
        .ok()
        .filter(|u| u.host_str() == Some("pbs.twimg.com"))
        .map(|u| u.path().to_owned())
        .unwrap_or_default();
    let avatar = path.starts_with("/profile_images/");
    let video =
        ["/ext_tw_video_thumb/", "/amplify_video_thumb/", "/tweet_video_thumb/"].iter().any(|p| path.starts_with(p));
    (avatar, video)
}

/// X post links in the text, in order, filled from what the server collected
/// (X serves ordinary OpenGraph tags: title "<name> (@<handle>) on X", the
/// text as description, an image told apart by its path). Asking X itself is
/// `x_syndication`'s, on Rocket.Chat accounts only.
pub fn x_posts(text: &str, urls: Option<&str>, max: usize) -> Vec<XPost> {
    let entries = list(urls);
    let mut out: Vec<XPost> = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || "<>\"'()[]".contains(c)) {
        if out.len() >= max {
            break;
        }
        // `*https://x.com/...*`: the server's `urls` has the bare link, which
        // `link_previews` skips, so an emphasised link must still be found.
        let token = token.trim_matches(|c| "*_~".contains(c));
        let Some((handle, id)) = x_post_id(token) else { continue };
        if out.iter().any(|p| p.id == id) {
            continue;
        }
        let mut post = XPost {
            url: match &handle {
                Some(h) => format!("https://x.com/{h}/status/{id}"),
                None => format!("https://x.com/i/status/{id}"),
            },
            id,
            handle,
            name: None,
            text: None,
            avatar: None,
            media: None,
            video: false,
        };
        let entry = entries.iter().find(|e| {
            e.get("url").and_then(Value::as_str).and_then(x_post_id).is_some_and(|(_, found)| found == post.id)
        });
        if let Some(entry) = entry {
            let (title, description, image, native) = if entry.get("native_preview").is_some() {
                match crate::native::link_previews::from_entry(entry) {
                    Some((p, image)) => (p.title, p.description, (!image.is_empty()).then_some(image), true),
                    None => (None, None, None, true),
                }
            } else if let Some(meta) = entry.get("meta").and_then(Value::as_object) {
                let image = first(meta, &["ogImage", "twitterImage"])
                    .filter(|i| is_web_link(i) || i.starts_with(crate::whatsapp::MEDIA_LINK));
                (
                    first(meta, &["ogTitle", "twitterTitle"]),
                    first(meta, &["ogDescription", "twitterDescription"]),
                    image,
                    false,
                )
            } else {
                (None, None, None, false)
            };
            if let Some(title) = title {
                let (name, handle) = split_x_title(&title);
                post.name = Some(name);
                // The title names the account as it is now; a link may carry an old handle.
                post.handle = handle.or(post.handle.take());
            }
            post.text = description;
            if let Some(image) = image {
                let (avatar, video) = if native { (false, false) } else { x_image(&image) };
                post.video = video;
                if avatar {
                    post.avatar = Some(image);
                } else {
                    post.media = Some(image);
                }
            }
        }
        out.push(post);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_quotes_preserve_literal_legacy_like_prefixes_without_changing_official_quotes() {
        let source = "[ ](https://example.test/channel/general?msg=source) mots";
        let local = json!([{"message_link":"","text":source,"native_reference":{"message_id":"source","room_id":"origin","revision":"1"}}]).to_string();
        assert_eq!(quotes(Some(&local))[0].text, source);
        let official =
            json!([{"message_link":"https://example.test/channel/general?msg=source","text":source}]).to_string();
        assert_eq!(quotes(Some(&official))[0].text, "mots");
        assert!(!quotes(Some(&official))[0].unavailable);
        let unavailable=json!([{"message_link":"https://private.invalid","native_unavailable":true,"text":"private words","author_name":"private author","attachments":[{"image_url":"/private.png"}],"native_reference":{"message_id":"source","room_id":"origin","revision":"1"}}]).to_string();
        let censored = quotes(Some(&unavailable)).remove(0);
        assert!(censored.unavailable);
        assert!(
            censored.author.is_none()
                && censored.text.is_empty()
                && censored.link.is_empty()
                && censored.images.is_empty()
                && censored.quotes.is_empty()
        );
    }

    #[test]
    fn quotes_nest_up_to_the_limit() {
        let level3 = json!({"message_link":"http://x/c?msg=3","text":"three"});
        let level2 = json!({"message_link":"http://x/c?msg=2","text":"two","attachments":[level3]});
        let attachments = json!([
            {"message_link":"http://x/c?msg=1","author_name":"bob","text":"[ ](http://x/c?msg=0) one",
             "attachments":[level2, {"image_url":"/i.png","title_link":"/full.png"}]},
            {"title":"file.pdf","title_link":"/f.pdf"}
        ])
        .to_string();
        let q = quotes(Some(&attachments));
        assert_eq!(q.len(), 1);
        assert_eq!((q[0].author.as_deref(), q[0].text.as_str()), (Some("bob"), "one"));
        assert_eq!(q[0].images[0].source, "/full.png");
        assert_eq!(q[0].quotes[0].text, "two");
        assert!(q[0].quotes[0].quotes.is_empty());
    }

    #[test]
    fn a_file_on_another_host_is_a_file_not_a_card() {
        let attachments = json!([
            {"title":"report.pdf","title_link":"https://contoso-my.sharepoint.com/personal/u/Documents/report.pdf","type":"file"},
            {"title":"A page","title_link":"https://example.com/page","text":"an integration's card"}
        ])
        .to_string();
        let f = files(Some(&attachments));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].url, "https://contoso-my.sharepoint.com/personal/u/Documents/report.pdf");
        let c = cards(Some(&attachments));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].title.as_deref(), Some("A page"));
    }

    #[test]
    fn files_by_kind() {
        let attachments = json!([
            {"title":"a.png","image_url":"/a.png"},
            {"title":"voice.m4a","audio_url":"/v.m4a","audio_type":"audio/mp4","audio_size":2048},
            {"title":"clip.mp4","video_url":"/c.mp4","video_size":5_000_000},
            {"title":"doc.pdf","title_link":"/d.pdf","size":900,"format":"PDF"},
            {"message_link":"http://x/c?msg=1","text":"q"}
        ])
        .to_string();
        let f = files(Some(&attachments));
        assert_eq!(f.iter().map(|f| f.kind).collect::<Vec<_>>(), [FileKind::Audio, FileKind::Video, FileKind::Pdf]);
        assert_eq!(f[0].size, Some(2048));
        assert_eq!(f[2].title, "doc.pdf");
        assert_eq!(human_size(900), "900 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5_000_000), "4.8 MB");
    }

    #[test]
    fn a_file_without_a_type_is_known_by_its_name() {
        let attachments = json!([
            {"title":"annexe.mp4","title_link":"https://contoso.sharepoint.com/sites/x/annexe.mp4","type":"file"},
            {"title":"notes.TXT","title_link":"/files/1","type":"file"},
            {"title":"song.opus","title_link":"/files/2","type":"file"},
            {"title":"spec.pdf","title_link":"/files/3","type":"file","format":"PDF"},
            {"title":"archive.zip","title_link":"/files/4","type":"file"},
            {"title":"Makefile","title_link":"/files/build.sh","type":"file"},
            {"title":"no-extension","title_link":"/files/5","type":"file"}
        ])
        .to_string();
        let kinds = files(Some(&attachments)).iter().map(|f| f.kind).collect::<Vec<_>>();
        assert_eq!(
            kinds,
            [
                FileKind::Video,
                FileKind::Text,
                FileKind::Audio,
                FileKind::Pdf,
                FileKind::Other,
                FileKind::Text,
                FileKind::Other
            ]
        );
    }

    #[test]
    fn a_named_type_wins_over_the_extension() {
        assert_eq!(FileKind::of(Some("application/zip"), "clip.mp4"), FileKind::Other);
        assert_eq!(FileKind::of(Some("video/quicktime"), "clip"), FileKind::Video);
        assert_eq!(FileKind::of(Some("audio/ogg; codecs=opus"), "x"), FileKind::Audio);
        assert_eq!(FileKind::of(Some("application/pdf"), "x.bin"), FileKind::Pdf);
        assert_eq!(FileKind::of(Some("text/x-rust"), "x"), FileKind::Text);
        assert_eq!(FileKind::of(Some("application/json"), "x"), FileKind::Text);
        assert_eq!(FileKind::of(Some("application/octet-stream"), "clip.webm"), FileKind::Video);
        assert_eq!(FileKind::of(Some("binary/octet-stream"), "a.pdf"), FileKind::Pdf);
        assert_eq!(FileKind::of(Some("PDF"), "a.pdf"), FileKind::Pdf);
        assert_eq!(FileKind::of(Some(""), "a.log"), FileKind::Text);
        assert_eq!(FileKind::of(None, "/file-upload/abc/report.final.PDF?x=1"), FileKind::Pdf);
    }

    #[test]
    fn previews_are_fetched_unasked_only_when_small() {
        let file = |kind, size| FileAttachment {
            kind,
            url: "/f".into(),
            title: "f".into(),
            size,
            mime: None,
            description: None,
        };
        assert!(file(FileKind::Video, Some(VIDEO_POSTER_MAX_BYTES)).previews_unasked());
        assert!(!file(FileKind::Video, Some(VIDEO_POSTER_MAX_BYTES + 1)).previews_unasked());
        assert!(!file(FileKind::Video, Some(2 * 1024 * 1024 * 1024)).previews_unasked());
        assert!(!file(FileKind::Video, None).previews_unasked());
        assert!(!file(FileKind::Pdf, Some(0)).previews_unasked());
        assert!(file(FileKind::Pdf, Some(PDF_PREVIEW_MAX_BYTES)).previews_unasked());
        assert!(!file(FileKind::Pdf, Some(PDF_PREVIEW_MAX_BYTES + 1)).previews_unasked());
        assert!(file(FileKind::Text, Some(TEXT_PREVIEW_MAX_BYTES)).previews_unasked());
        assert!(!file(FileKind::Text, Some(TEXT_PREVIEW_MAX_BYTES + 1)).previews_unasked());
        assert!(!file(FileKind::Other, Some(10)).previews_unasked());
        assert!(!file(FileKind::Audio, Some(10)).previews_unasked());
    }

    #[test]
    fn a_text_preview_reads_the_first_lines() {
        let preview = text_preview(b"\xEF\xBB\xBFfn main() {\r\n\tlet x = 1;\r\n}\n").unwrap();
        assert_eq!(preview.lines, ["fn main() {", "    let x = 1;", "}"]);
        assert!(!preview.more && !preview.folds());
        assert_eq!(preview.shown(false), "fn main() {\n    let x = 1;\n}");

        let long = (1..=250).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        let preview = text_preview(long.as_bytes()).unwrap();
        assert_eq!(preview.lines.len(), TEXT_EXPANDED_LINES);
        assert!(preview.more && preview.folds());
        assert_eq!(preview.shown(false).lines().count(), TEXT_PREVIEW_LINES);
        assert!(preview.shown(true).ends_with("line 200\n…"));

        let exact = (1..=TEXT_EXPANDED_LINES).map(|n| n.to_string()).collect::<Vec<_>>().join("\n") + "\n";
        assert!(!text_preview(exact.as_bytes()).unwrap().more);

        assert_eq!(text_preview(b"PK\x03\x04\x00\x00binary"), None);
        assert_eq!(text_preview(b""), None);
        assert_eq!(text_preview(b"  \n\n"), None);
        let wide = "x".repeat(5000);
        assert_eq!(text_preview(wide.as_bytes()).unwrap().lines[0].chars().count(), 1001);
        assert_eq!(text_preview(b"caf\xE9").unwrap().lines, ["caf\u{FFFD}"]);
    }

    #[test]
    fn integration_cards_are_not_files() {
        let attachments = json!([
            {"author_name":"CI","title":"Build #42","title_link":"https://ci.example/42","text":"passed","color":"#2de0a5",
             "thumb_url":"https://ci.example/logo.png","fields":[{"short":true,"title":"Branch","value":"master"},{"title":"Log"}]},
            {"title":"doc.pdf","title_link":"/d.pdf"},
            {"title":"ext.pdf","title_link":"https://x/ext.pdf","title_link_download":true},
            {"image_url":"https://media.giphy.com/x.gif","title_link":"https://giphy.com/x"},
            {"message_link":"http://x/c?msg=1","text":"q"}
        ])
        .to_string();
        let c = cards(Some(&attachments));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].author.as_deref(), Some("CI"));
        assert_eq!(c[0].link.as_deref(), Some("https://ci.example/42"));
        assert_eq!(c[0].color.as_deref(), Some("#2de0a5"));
        assert_eq!(c[0].icon.as_deref(), Some("https://ci.example/logo.png"));
        let local = json!([{"title": "x", "thumb_url": "javascript:alert(1)"}]).to_string();
        assert_eq!(cards(Some(&local))[0].icon, None);
        assert_eq!(
            c[0].fields,
            [("Branch".to_owned(), "master".to_owned(), true), ("Log".to_owned(), String::new(), false)]
        );
        let f = files(Some(&attachments));
        assert_eq!(f.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["doc.pdf", "ext.pdf"]);
    }

    #[test]
    fn a_card_of_pretext_or_buttons_alone_shows_and_keeps_ten_buttons() {
        let buttons: Vec<Value> = (0..12).map(|i| json!({"id": format!("b{i}"), "name": format!("B{i}")})).collect();
        let attachments = json!([{"pretext": "Above"}, {"actions": buttons}, {"color": "#fff"}]).to_string();
        let c = cards(Some(&attachments));
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].pretext.as_deref(), Some("Above"));
        assert_eq!(c[1].actions.len(), 10);
        assert_eq!(c[1].actions[9].id, "b9");
    }

    #[test]
    fn previews_skip_videos_and_empty_meta() {
        let urls = json!([
            {"url":"https://example.com/a","meta":{"ogTitle":"A &amp; B","ogDescription":"desc","ogImage":"https://example.com/a.png"}},
            {"url":"https://example.com/a","meta":{"ogTitle":"dup"}},
            {"url":"https://youtu.be/dQw4w9WgXcQ","meta":{"oembedTitle":"Never"}},
            {"url":"https://cdn.example.com/cat.JPG"},
            {"url":"https://example.com/empty","meta":{}},
            {"url":"javascript:alert(1)","meta":{"ogTitle":"x"}}
        ])
        .to_string();
        let p = link_previews(Some(&urls), 3);
        assert_eq!(p.len(), 2);
        assert_eq!(
            p[0],
            LinkPreview::Card {
                url: "https://example.com/a".into(),
                title: Some("A & B".into()),
                description: Some("desc".into()),
                image: Some("https://example.com/a.png".into()),
                site: Some("example.com".into()),
            }
        );
        assert_eq!(p[1], LinkPreview::Image { url: "https://cdn.example.com/cat.JPG".into() });
    }

    #[test]
    fn video_links_in_text() {
        let urls =
            json!([{"url":"https://youtu.be/dQw4w9WgXcQ","meta":{"oembedTitle":"Never","oembedAuthorName":"Rick"}}])
                .to_string();
        let v = video_links(
            "see https://youtu.be/dQw4w9WgXcQ and [x](https://www.youtube.com/watch?t=3&v=dQw4w9WgXcQ) \
             https://vimeo.com/76979871 dai.ly/x7tgad0 youtube.com/shorts/short",
            Some(&urls),
            5,
        );
        assert_eq!(
            v.iter().map(|v| (v.provider, v.id.as_str())).collect::<Vec<_>>(),
            [("YouTube", "dQw4w9WgXcQ"), ("Vimeo", "76979871"), ("Dailymotion", "x7tgad0")]
        );
        assert_eq!(v[0].title.as_deref(), Some("Never"));
        assert_eq!(v[0].author.as_deref(), Some("Rick"));
        assert_eq!(v[1].thumbnail, None);
        assert!(video_links("mail me at bob@vimeo.com/1", None, 3).is_empty());
    }

    #[test]
    fn x_posts_in_text_filled_from_the_server() {
        let urls = json!([
            {"url":"https://twitter.com/BarackObama/status/266031293945503744?s=20","meta":{
                "ogTitle":"Barack Obama (@BarackObama) on X","ogDescription":"Four more years.",
                "ogImage":"https://pbs.twimg.com/media/A7EiDWcCYAAZT1D?format=webp&amp;name=large"}},
            {"url":"https://x.com/jack/status/20","meta":{"ogTitle":"jack (@jack) on X",
                "ogDescription":"just setting up my twttr",
                "ogImage":"https://pbs.twimg.com/profile_images/1661201415899951105/azNjKOSH_400x400.jpg"}},
            {"url":"https://x.com/elonmusk/status/1585341984679469056","meta":{"ogTitle":"Elon Musk (@elonmusk) on X",
                "ogImage":"https://pbs.twimg.com/ext_tw_video_thumb/1585341912877146112/pu/img/DwJ7wlGIe9iryk6N"}}
        ])
        .to_string();
        let p = x_posts(
            "a https://x.com/BarackObama/status/266031293945503744. b [x](https://mobile.twitter.com/jack/statuses/20) \
             c x.com/elonmusk/status/1585341984679469056/video/1 d x.com/i/web/status/7 e twitter.com/jack/status/20",
            Some(&urls),
            5,
        );
        assert_eq!(
            p.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["266031293945503744", "20", "1585341984679469056", "7"]
        );
        assert_eq!(p[0].name.as_deref(), Some("Barack Obama"));
        assert_eq!(p[0].handle.as_deref(), Some("BarackObama"));
        assert_eq!(p[0].text.as_deref(), Some("Four more years."));
        assert_eq!(p[0].media.as_deref(), Some("https://pbs.twimg.com/media/A7EiDWcCYAAZT1D?format=webp&name=large"));
        assert_eq!((p[0].avatar.is_none(), p[0].video), (true, false));
        assert_eq!(p[1].url, "https://x.com/jack/status/20");
        assert!(p[1].avatar.as_deref().is_some_and(|a| a.contains("/profile_images/")) && p[1].media.is_none());
        assert!(p[2].video && p[2].media.is_some());
        assert_eq!(
            (p[3].handle.as_deref(), p[3].url.as_str(), p[3].name.as_deref()),
            (None, "https://x.com/i/status/7", None)
        );
        assert_eq!(x_posts("x.com/i/status/8", None, 3)[0].handle, None);
        for text in [
            "box.com/a/status/1",
            "me@x.com/a/status/1",
            "https://notx.com/a/status/1",
            "https://x.com/jack",
            "https://x.com/jack/status/12ab",
            "https://x.com/a.b/status/1",
        ] {
            assert!(x_posts(text, None, 3).is_empty(), "{text}");
        }
        assert!(link_previews(Some(&urls), 3).is_empty(), "X posts have their own card");
        assert_eq!(split_x_title("Something else"), ("Something else".into(), None));
        assert_eq!(split_x_title("A (B) (@c_d) on Twitter"), ("A (B)".into(), Some("c_d".into())));
    }

    #[test]
    fn x_posts_need_x_as_the_host_and_trust_the_title_s_handle() {
        // Another host whose path or query names an X post is that host's page.
        let evil = "https://evil.example/x.com/elonmusk/status/1585341984679469056";
        let urls = json!([{"url": evil, "meta": {"ogTitle": "Elon Musk (@elonmusk) on X", "ogDescription": "forged"}}])
            .to_string();
        assert!(x_posts(evil, Some(&urls), 3).is_empty());
        assert_eq!(link_previews(Some(&urls), 3).len(), 1, "its own preview stays");
        assert!(x_posts("https://web.archive.org/web/2023/https://x.com/jack/status/20", None, 3).is_empty());
        // An emphasised link is still found, the bare link in `urls` being skipped by the previews.
        assert_eq!(x_posts("*https://x.com/jack/status/20*", None, 3)[0].id, "20");
        // A renamed account: the link says @old, X's title says @new.
        let urls = json!([{"url": "https://x.com/old/status/7", "meta": {"ogTitle": "Name (@new) on X"}}]).to_string();
        let post = x_posts("https://x.com/old/status/7", Some(&urls), 3).remove(0);
        assert_eq!((post.handle.as_deref(), post.url.as_str()), (Some("new"), "https://x.com/old/status/7"));
    }

    #[test]
    fn x_posts_on_vibez_take_the_private_picture_as_a_plain_photo() {
        let url = "https://x.com/elonmusk/status/1585341984679469056";
        let image = json!({"file_id": "a".repeat(64), "sha256": "b".repeat(64), "bytes": "10",
            "width": 1, "height": 1, "media_type": "image/png"});
        let urls = json!([{"url": url, "native_message": "message-1", "native_preview": {
            "url": url, "kind": "page", "title": "Elon Musk (@elonmusk) on X", "description": "Entering",
            "site": "X", "image": image}}])
        .to_string();
        let post = x_posts(url, Some(&urls), 3).remove(0);
        assert_eq!(post.name.as_deref(), Some("Elon Musk"));
        assert_eq!(post.text.as_deref(), Some("Entering"));
        assert_eq!(post.media, Some(format!("rv-preview:message-1/{}", "a".repeat(64))));
        assert!(!post.video && post.avatar.is_none(), "a private PNG says nothing of its source");
    }
}
