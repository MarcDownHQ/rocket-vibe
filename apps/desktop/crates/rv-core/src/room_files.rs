//! A room's "Media and files": its uploads, newest first, a page at a time.
//! Each one carries the path the attachment layer already loads (`source`),
//! so the screens open it exactly as they open the same attachment in the
//! timeline.

use serde_json::Value;

use crate::content::{FileAttachment, FileKind};
use crate::store::MessageRow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomFileKind {
    Image,
    Video,
    Audio,
    File,
}

impl RoomFileKind {
    pub fn of_mime(mime: &str) -> Self {
        let mime = mime.trim().to_ascii_lowercase();
        if mime.starts_with("image/") {
            RoomFileKind::Image
        } else if mime.starts_with("video/") {
            RoomFileKind::Video
        } else if mime.starts_with("audio/") {
            RoomFileKind::Audio
        } else {
            RoomFileKind::File
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            RoomFileKind::Image => "image",
            RoomFileKind::Video => "video",
            RoomFileKind::Audio => "audio",
            RoomFileKind::File => "file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomFile {
    pub id: String,
    /// None on Rocket.Chat, whose listing does not name the message.
    pub message_id: Option<String>,
    pub name: String,
    /// Empty when unknown.
    pub mime: String,
    pub kind: RoomFileKind,
    pub size: Option<i64>,
    /// Milliseconds since the epoch.
    pub ts: i64,
    pub author: String,
    /// The attachment's path, as the timeline's image viewer and file cards load it.
    pub source: String,
    /// A smaller image for the grid, when the server makes one.
    pub thumbnail: Option<String>,
}

impl RoomFile {
    /// Images and videos: the Media tab. Everything else is a file.
    pub fn is_media(&self) -> bool {
        matches!(self.kind, RoomFileKind::Image | RoomFileKind::Video)
    }

    /// Its size, author and day, as a list row shows them under its name.
    pub fn detail(&self) -> String {
        let day = (self.ts > 0).then(|| crate::timeline::local(self.ts).format("%d/%m/%Y").to_string());
        [self.size.filter(|s| *s > 0).map(crate::content::human_size), Some(self.author.clone()), day]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// The same file as a timeline file card reads it.
    pub fn attachment(&self) -> FileAttachment {
        FileAttachment {
            kind: match self.kind {
                RoomFileKind::Audio => FileKind::Audio,
                RoomFileKind::Video => FileKind::Video,
                RoomFileKind::Image => FileKind::Other,
                RoomFileKind::File => FileKind::of(Some(&self.mime), &self.name),
            },
            url: self.source.clone(),
            title: self.name.clone(),
            size: self.size,
            mime: (!self.mime.is_empty()).then(|| self.mime.clone()),
            description: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoomFilePage {
    pub files: Vec<RoomFile>,
    /// The cursor of the next page; None at the end.
    pub next: Option<String>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn last_segment(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    url::form_urlencoded::parse(format!("n={}", name.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| name.to_owned())
}

/// The uploads of one message's attachments (the Rocket.Chat shape every
/// provider stores), quotes and cards left out.
pub fn of_attachments(message_id: &str, ts: i64, author: &str, attachments: Option<&str>) -> Vec<RoomFile> {
    let Some(list) = attachments.and_then(|j| serde_json::from_str::<Vec<Value>>(j).ok()) else { return Vec::new() };
    list.iter()
        .enumerate()
        .filter(|(_, a)| text(a, "message_link").is_none())
        .filter_map(|(index, a)| {
            let title_link = text(a, "title_link");
            let upload = title_link.as_deref().is_some_and(|link| {
                link.starts_with('/')
                    || a.get("title_link_download").and_then(Value::as_bool) == Some(true)
                    || text(a, "type").as_deref() == Some("file")
            });
            let (kind, source, thumbnail, mime, size) = if let Some(image) = text(a, "image_url") {
                let source = match &title_link {
                    Some(link) if link.starts_with('/') => link.clone(),
                    _ => image.clone(),
                };
                let thumbnail = (image != source).then_some(image);
                (RoomFileKind::Image, source, thumbnail, text(a, "image_type"), a.get("image_size"))
            } else if let Some(url) = text(a, "video_url") {
                (RoomFileKind::Video, url, None, text(a, "video_type"), a.get("video_size"))
            } else if let Some(url) = text(a, "audio_url") {
                (RoomFileKind::Audio, url, None, text(a, "audio_type"), a.get("audio_size"))
            } else if upload {
                let link = title_link.clone()?;
                let mime = text(a, "format");
                let kind = mime.as_deref().map_or(RoomFileKind::File, RoomFileKind::of_mime);
                let kind = if kind == RoomFileKind::Image { RoomFileKind::File } else { kind };
                (kind, link, None, mime, a.get("size"))
            } else {
                return None;
            };
            let name = text(a, "title").unwrap_or_else(|| last_segment(&source));
            Some(RoomFile {
                id: format!("{message_id}:{index}"),
                message_id: Some(message_id.to_owned()),
                name,
                mime: mime.unwrap_or_default(),
                kind,
                size: size.and_then(Value::as_i64).or_else(|| a.get("size").and_then(Value::as_i64)),
                ts,
                author: author.to_owned(),
                source,
                thumbnail,
            })
        })
        .collect()
}

/// Every upload of these stored messages, newest first.
pub fn of_rows<'a>(rows: impl IntoIterator<Item = &'a MessageRow>) -> Vec<RoomFile> {
    let mut files: Vec<RoomFile> = rows
        .into_iter()
        .filter(|row| row.system_type.is_none() || row.system_type.as_deref() == Some(crate::normalize::ENCRYPTED_TYPE))
        .flat_map(|row| {
            let author = row.alias.clone().or_else(|| row.author.clone()).unwrap_or_default();
            of_attachments(&row.id, row.ts, &author, row.attachments.as_deref())
        })
        .collect();
    files.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.id.cmp(&a.id)));
    files
}

/// A page of Rocket.Chat's `{channels|groups|im}.files`, read from `offset`.
pub(crate) fn rocketchat_page(response: &Value, offset: usize) -> RoomFilePage {
    let listed = response.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
    let files = listed
        .iter()
        .filter(|f| f.get("complete").and_then(Value::as_bool) != Some(false))
        .filter_map(|f| {
            let id = text(f, "_id")?;
            let source = text(f, "path").or_else(|| text(f, "url"))?;
            let mime = text(f, "type").unwrap_or_default();
            let kind = match text(f, "typeGroup").as_deref() {
                Some("image") => RoomFileKind::Image,
                Some("video") => RoomFileKind::Video,
                Some("audio") => RoomFileKind::Audio,
                Some(_) => RoomFileKind::File,
                None => RoomFileKind::of_mime(&mime),
            };
            let user = f.get("user").cloned().unwrap_or(Value::Null);
            let ts = text(f, "uploadedAt")
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
                .map(|t| t.timestamp_millis())
                .or_else(|| f.pointer("/uploadedAt/$date").and_then(Value::as_i64))
                .unwrap_or_default();
            Some(RoomFile {
                name: text(f, "name").unwrap_or_else(|| last_segment(&source)),
                message_id: None,
                mime,
                kind,
                size: f.get("size").and_then(Value::as_i64),
                ts,
                author: text(&user, "name").or_else(|| text(&user, "username")).unwrap_or_default(),
                source,
                thumbnail: None,
                id,
            })
        })
        .collect();
    let read = offset + listed.len();
    let total = response.get("total").and_then(Value::as_u64).map(|t| t as usize);
    let more = !listed.is_empty() && total.is_none_or(|total| read < total);
    RoomFilePage { files, next: more.then(|| read.to_string()) }
}

/// A page of Mattermost's `teams/<team>/files/search`, numbered `page`: the
/// room's files only, each in the attachment shape its posts get. Pages run
/// until one comes back empty.
pub(crate) fn mattermost_page(found: &Value, rid: &str, page: usize, author: impl Fn(&str) -> String) -> RoomFilePage {
    let infos = found.get("file_infos").cloned().unwrap_or(Value::Null);
    let order: Vec<String> = found
        .get("order")
        .and_then(Value::as_array)
        .map(|o| o.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let files = order
        .iter()
        .filter_map(|id| infos.get(id))
        .filter(|info| text(info, "channel_id").as_deref() == Some(rid))
        .filter(|info| info.get("delete_at").and_then(Value::as_i64).unwrap_or(0) == 0)
        .filter_map(|info| {
            let id = text(info, "id")?;
            let attachments = crate::mattermost::translate::attachments(Some(&Value::Array(vec![info.clone()])));
            let post = text(info, "post_id");
            let ts = info.get("create_at").and_then(Value::as_i64).unwrap_or_default();
            let who = text(info, "user_id").map(|u| author(&u)).unwrap_or_default();
            let mut file = of_attachments(post.as_deref().unwrap_or(&id), ts, &who, attachments.as_deref()).pop()?;
            file.mime = text(info, "mime_type").unwrap_or(file.mime);
            if file.kind == RoomFileKind::Image {
                file.thumbnail = Some(format!("/api/v4/files/{id}/thumbnail"));
            }
            file.id = id;
            file.message_id = post;
            Some(file)
        })
        .collect();
    RoomFilePage { files, next: (!order.is_empty()).then(|| (page + 1).to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rocket_chat_files_map_and_page_by_offset() {
        let response = json!({"files": [
            {"_id": "f1", "name": "stripes.jpg", "type": "image/jpeg", "typeGroup": "image", "size": 2048,
             "uploadedAt": "2026-09-24T19:06:58.000Z", "path": "/file-upload/f1/stripes.jpg",
             "user": {"_id": "u1", "username": "alice", "name": "Alice Martin"}},
            {"_id": "f2", "name": "notes.pdf", "type": "application/pdf", "typeGroup": "application",
             "uploadedAt": "2026-09-23T10:00:00.000Z", "path": "/file-upload/f2/notes.pdf", "user": {"username": "bob"}},
            {"_id": "f3", "name": "half.bin", "complete": false, "path": "/file-upload/f3/half.bin"}
        ], "count": 3, "offset": 0, "total": 5});
        let page = rocketchat_page(&response, 0);
        assert_eq!(page.files.len(), 2);
        let image = &page.files[0];
        assert_eq!((image.id.as_str(), image.kind, image.size), ("f1", RoomFileKind::Image, Some(2048)));
        assert_eq!((image.author.as_str(), image.source.as_str()), ("Alice Martin", "/file-upload/f1/stripes.jpg"));
        assert_eq!(image.message_id, None);
        assert_eq!(image.ts, 1_790_276_818_000);
        assert!(image.is_media());
        assert_eq!((page.files[1].kind, page.files[1].author.as_str()), (RoomFileKind::File, "bob"));
        assert_eq!(page.next.as_deref(), Some("3"));
        let last = rocketchat_page(&json!({"files": [{"_id": "f4", "path": "/file-upload/f4/a.txt"}], "total": 5}), 4);
        assert_eq!(last.next, None);
        assert_eq!(last.files[0].name, "a.txt");
        assert_eq!(rocketchat_page(&json!({"files": [], "total": 9}), 9).next, None);
    }

    #[test]
    fn mattermost_search_keeps_the_room_and_pages_until_empty() {
        let found = json!({"order": ["a", "b", "c", "d"], "file_infos": {
            "a": {"id": "a", "user_id": "u1", "post_id": "p1", "channel_id": "room", "create_at": 300,
                  "name": "cat.png", "extension": "png", "size": 10, "mime_type": "image/png", "delete_at": 0},
            "b": {"id": "b", "user_id": "u2", "post_id": "p2", "channel_id": "room", "create_at": 200,
                  "name": "talk.mp3", "size": 20, "mime_type": "audio/mpeg", "delete_at": 0},
            "c": {"id": "c", "user_id": "u1", "post_id": "p3", "channel_id": "other", "create_at": 100,
                  "name": "elsewhere.txt", "mime_type": "text/plain"},
            "d": {"id": "d", "user_id": "u1", "post_id": "p4", "channel_id": "room", "create_at": 50,
                  "name": "gone.txt", "mime_type": "text/plain", "delete_at": 9}
        }});
        let page = mattermost_page(&found, "room", 0, |id| if id == "u1" { "Ann".into() } else { id.into() });
        assert_eq!(page.files.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        let image = &page.files[0];
        assert_eq!(
            (image.kind, image.message_id.as_deref(), image.author.as_str()),
            (RoomFileKind::Image, Some("p1"), "Ann")
        );
        assert_eq!(image.source, "/api/v4/files/a");
        assert_eq!(image.thumbnail.as_deref(), Some("/api/v4/files/a/thumbnail"));
        assert_eq!((image.name.as_str(), image.mime.as_str(), image.ts), ("cat.png", "image/png", 300));
        assert_eq!((page.files[1].kind, page.files[1].size), (RoomFileKind::Audio, Some(20)));
        assert_eq!(page.next.as_deref(), Some("1"));
        assert_eq!(mattermost_page(&json!({"order": [], "file_infos": {}}), "room", 3, |id| id.into()).next, None);
    }

    #[test]
    fn stored_messages_give_their_uploads_newest_first() {
        let row = |id: &str, ts: i64, attachments: serde_json::Value| MessageRow {
            id: id.into(),
            ts,
            author: Some("ann".into()),
            attachments: Some(attachments.to_string()),
            ..Default::default()
        };
        let rows = [
            row(
                "m1",
                10,
                json!([{"title": "a.png", "title_link": "/file-upload/1/a.png", "image_url": "/file-upload/1/thumb.png",
                    "image_type": "image/png", "image_size": 5}]),
            ),
            row(
                "m2",
                20,
                json!([
                    {"message_link": "http://x/c?msg=1", "text": "quoted", "attachments": [{"image_url": "/q.png"}]},
                    {"title": "clip", "video_url": "rv-file:v", "video_type": "video/mp4", "video_size": 9},
                    {"title": "voice", "audio_url": "wa-media:a", "audio_type": "audio/ogg"},
                    {"title": "doc.pdf", "title_link": "rv-file:d", "title_link_download": true, "format": "application/pdf", "size": 3},
                    {"title": "A page", "title_link": "https://example.com", "text": "a card"}
                ]),
            ),
            MessageRow { system_type: Some("uj".into()), ..row("m3", 30, json!([{"image_url": "/x.png"}])) },
        ];
        let files = of_rows(&rows);
        let kinds: Vec<_> = files.iter().map(|f| (f.message_id.as_deref().unwrap(), f.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("m2", RoomFileKind::File),
                ("m2", RoomFileKind::Audio),
                ("m2", RoomFileKind::Video),
                ("m1", RoomFileKind::Image)
            ]
        );
        let image = files.last().unwrap();
        assert_eq!(image.source, "/file-upload/1/a.png");
        assert_eq!(image.thumbnail.as_deref(), Some("/file-upload/1/thumb.png"));
        assert_eq!((image.mime.as_str(), image.size, image.author.as_str()), ("image/png", Some(5), "ann"));
        let doc = &files[0];
        assert_eq!((doc.name.as_str(), doc.source.as_str(), doc.size), ("doc.pdf", "rv-file:d", Some(3)));
        assert_eq!(doc.attachment().kind, FileKind::Pdf);
        assert_eq!(files[2].attachment().kind, FileKind::Video);
        assert!(files.iter().all(|f| f.id.starts_with(f.message_id.as_deref().unwrap())));
    }
}
