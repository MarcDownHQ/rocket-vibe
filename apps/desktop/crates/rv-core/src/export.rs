//! "Export chat": a room's whole history, from its first message, in
//! WhatsApp's own export format (a `.txt`, or a `.zip` holding it and the
//! media). Every provider but WhatsApp pages its server here; a WhatsApp
//! account hands the whole job to its engine, which writes the same format.
//! An export that cannot reach the start ends incomplete with its reason,
//! never passed off as complete.

mod archive;
mod history;

use std::collections::HashSet;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{Local, TimeZone};
use tokio::sync::watch;

use crate::provider::Chat;
use crate::room_files::RoomFileKind;
use crate::store::MessageRow;

pub use history::PrivateRoom;

pub const MEDIA_OMITTED: &str = "<Media omitted>";
pub const DELETED: &str = "This message was deleted";
pub const ENCRYPTED: &str = "<Encrypted message>";

pub const CANCELLED: &str = "cancelled";
pub const WRITE_FAILED: &str = "write_failed";
pub const NOT_CONNECTED: &str = "not_connected";
pub const HISTORY_UNAVAILABLE: &str = "history_unavailable";
pub const PRIVATE_HISTORY: &str = "private_history";

/// An attachment of one exported message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    /// WhatsApp's kinds: `image`, `video`, `audio`, `document`.
    pub kind: &'static str,
    pub mime: String,
    /// The original file name; a document keeps it in the archive.
    pub name: String,
    /// Where the timeline loads it from.
    pub source: String,
}

/// One message as the export writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub ts: i64,
    /// Empty for a system line, whose text names whoever it is about.
    pub author: String,
    pub text: String,
    pub deleted: bool,
    pub media: Option<Media>,
}

/// `DD/MM/YYYY, HH:MM` in `tz`.
pub fn stamp<Tz: TimeZone>(tz: &Tz, ts: i64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    tz.timestamp_millis_opt(ts).earliest().map(|d| d.format("%d/%m/%Y, %H:%M").to_string()).unwrap_or_default()
}

fn day<Tz: TimeZone>(tz: &Tz, ts: i64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    tz.timestamp_millis_opt(ts).earliest().map(|d| d.format("%Y%m%d").to_string()).unwrap_or_default()
}

/// One message in WhatsApp's export format, its last line ended; none for
/// what shows nothing. `file`: its attachment's name in the archive.
pub fn render(line: &Line, when: &str, file: Option<&str>) -> Option<String> {
    let body = if line.author.is_empty() {
        if line.text.is_empty() {
            return None;
        }
        return Some(format!("{when} - {}\n", line.text.replace("\r\n", "\n").replace('\r', "\n")));
    } else if line.deleted {
        DELETED.to_owned()
    } else if line.media.is_some() {
        let shown = match file {
            Some(f) => format!("{f} (file attached)"),
            None => MEDIA_OMITTED.to_owned(),
        };
        if line.text.is_empty() { shown } else { format!("{shown}\n{}", line.text) }
    } else if line.text.is_empty() {
        return None;
    } else {
        line.text.clone()
    };
    let body = body.replace("\r\n", "\n").replace('\r', "\n");
    Some(format!("{when} - {}: {body}\n", line.author))
}

/// A name the file systems the export lands on all accept.
pub fn safe_name(name: &str) -> String {
    let cleaned: String =
        name.chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '_'
                } else {
                    c
                }
            })
            .take(120)
            .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() { "chat".to_owned() } else { trimmed.to_owned() }
}

/// `WhatsApp Chat with <room>.txt`, or `.zip` with the media.
pub fn file_name(title: &str, media: bool) -> String {
    format!("WhatsApp Chat with {}.{}", safe_name(title), if media { "zip" } else { "txt" })
}

/// The name an incomplete export is kept under: `... (partial).txt`.
pub fn partial_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = match path.extension() {
        Some(ext) => format!("{stem} (partial).{}", ext.to_string_lossy()),
        None => format!("{stem} (partial)"),
    };
    path.with_file_name(name)
}

/// Keeps an incomplete export under its partial name, which is returned.
pub fn keep_partial(path: &Path) -> std::io::Result<PathBuf> {
    let kept = partial_path(path);
    std::fs::rename(path, &kept)?;
    Ok(kept)
}

/// Media file names within one archive: `<KIND>-<day>-WA<NNNN>`, a document
/// under its own name, each name once.
#[derive(Default)]
pub struct MediaNames {
    counter: u32,
    used: HashSet<String>,
    last_counted: bool,
}

impl MediaNames {
    pub fn next(&mut self, kind: &str, mime: &str, file_name: &str, day: &str) -> String {
        let ext = rv_whatsapp_engine::content::media_extension(kind, mime, file_name);
        let own = kind == "document" && !file_name.is_empty();
        let name = if own {
            safe_name(file_name)
        } else {
            let prefix = match kind {
                "image" => "IMG",
                "video" | "gif" => "VID",
                "audio" => "AUD",
                "voice" => "PTT",
                "sticker" => "STK",
                _ => "DOC",
            };
            self.counter += 1;
            format!("{prefix}-{day}-WA{:04}{ext}", self.counter)
        };
        self.last_counted = !own;
        let (stem, tail) = match name.rfind('.') {
            Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
            _ => (name.as_str(), ""),
        };
        let mut unique = name.clone();
        let mut n = 2;
        while !self.used.insert(unique.clone()) {
            unique = format!("{stem} ({n}){tail}");
            n += 1;
        }
        unique
    }

    /// Gives back the last name, its attachment not written.
    pub fn undo(&mut self, name: &str) {
        self.used.remove(name);
        if self.last_counted {
            self.counter -= 1;
            self.last_counted = false;
        }
    }
}

fn kind_of(kind: RoomFileKind) -> &'static str {
    match kind {
        RoomFileKind::Image => "image",
        RoomFileKind::Video => "video",
        RoomFileKind::Audio => "audio",
        RoomFileKind::File => "document",
    }
}

fn caption(attachments: Option<&str>) -> String {
    attachments
        .and_then(|j| serde_json::from_str::<Vec<serde_json::Value>>(j).ok())
        .and_then(|list| {
            list.iter().find_map(|a| a.get("description").and_then(|d| d.as_str()).map(str::trim).map(str::to_owned))
        })
        .unwrap_or_default()
}

/// A stored message as export lines: one per attachment (the first carries
/// the text), a system line, or its text. `author`: its name as shown.
pub fn lines_of(row: &MessageRow, author: &str) -> Vec<Line> {
    let base = Line { id: row.id.clone(), ts: row.ts, author: author.to_owned(), ..Line::default() };
    let text = row.text.clone().unwrap_or_default();
    match row.system_type.as_deref() {
        Some(crate::normalize::ENCRYPTED_TYPE) if row.text.is_none() => {
            return vec![Line { text: ENCRYPTED.to_owned(), ..base }];
        }
        Some(crate::normalize::ENCRYPTED_TYPE) | None => {}
        Some("rm") => return vec![Line { deleted: true, ..base }],
        Some(kind) => {
            let said = format!("{author} {}", crate::i18n::system_message(kind, &text));
            return vec![Line { author: String::new(), text: said.trim().to_owned(), ..base }];
        }
    }
    let files = crate::room_files::of_attachments(&row.id, row.ts, author, row.attachments.as_deref());
    if files.is_empty() {
        return vec![Line { text, ..base }];
    }
    let text = if text.trim().is_empty() { caption(row.attachments.as_deref()) } else { text };
    files
        .into_iter()
        .enumerate()
        .map(|(i, f)| Line {
            id: format!("{}:{i}", row.id),
            text: if i == 0 { text.clone() } else { String::new() },
            media: Some(Media { kind: kind_of(f.kind), mime: f.mime, name: f.name, source: f.source }),
            ..base.clone()
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub messages: u64,
    /// The oldest message reached, in milliseconds; 0 while none.
    pub oldest_ts: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// Empty when nothing was written.
    pub path: String,
    pub messages: u64,
    pub complete: bool,
    /// Why it is incomplete: one of the reasons above, or the engine's.
    pub reason: Option<String>,
    /// Attachments that could not be fetched, left as `<Media omitted>`.
    pub missing_media: u64,
}

impl Done {
    fn failed(reason: &str) -> Self {
        Done { reason: Some(reason.to_owned()), ..Done::default() }
    }
}

/// What to export and where: `dest` is the exact file written.
#[derive(Clone, Debug)]
pub struct Request {
    pub rid: String,
    pub dest: PathBuf,
    pub media: bool,
}

/// An export under way: its progress, its end, and a way to stop it.
pub struct Job {
    cancel: watch::Sender<bool>,
    progress: watch::Receiver<Progress>,
    done: watch::Receiver<Option<Done>>,
    seen: tokio::sync::Mutex<(watch::Receiver<Progress>, watch::Receiver<Option<Done>>)>,
}

impl Job {
    pub fn cancel(&self) {
        self.cancel.send_replace(true);
    }

    pub fn progress(&self) -> Progress {
        *self.progress.borrow()
    }

    /// The end, once there; None while it runs.
    pub fn done(&self) -> Option<Done> {
        self.done.borrow().clone()
    }

    /// Returns once the progress or the end moved since the last call.
    pub async fn changed(&self) {
        let mut seen = self.seen.lock().await;
        let (progress, done) = &mut *seen;
        tokio::select! {
            moved = progress.changed() => {
                if moved.is_err() {
                    let _ = done.changed().await;
                }
            }
            _ = done.changed() => {}
        }
    }

    pub async fn finished(&self) -> Done {
        let mut done = self.done.clone();
        match done.wait_for(Option::is_some).await {
            Ok(d) => d.clone().unwrap_or_default(),
            Err(_) => Done::failed(WRITE_FAILED),
        }
    }
}

/// Starts exporting; must run inside a tokio runtime. `private`: a Vibez
/// private room's open view, whose messages are nowhere else.
pub fn start(chat: Chat, request: Request, private: Option<PrivateRoom>) -> Arc<Job> {
    let (cancel, cancel_rx) = watch::channel(false);
    let (progress_tx, progress) = watch::channel(Progress::default());
    let (done_tx, done) = watch::channel(None);
    tokio::spawn(async move {
        let end = run(chat, request, private, progress_tx, cancel_rx).await;
        done_tx.send_replace(Some(end));
    });
    let seen = tokio::sync::Mutex::new((progress.clone(), done.clone()));
    Arc::new(Job { cancel, progress, done, seen })
}

async fn run(
    chat: Chat,
    request: Request,
    private: Option<PrivateRoom>,
    progress: watch::Sender<Progress>,
    mut cancel: watch::Receiver<bool>,
) -> Done {
    if let Chat::WhatsApp(session) = &chat {
        return whatsapp(session, &request, progress, cancel).await;
    }
    let gathered = history::gather(&chat, &request.rid, private, &progress, &mut cancel).await;
    if *cancel.borrow() {
        return Done::failed(CANCELLED);
    }
    let mut lines = gathered.lines;
    lines.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    let messages = lines.len() as u64;
    let fetch = history::Fetcher(Some(chat));
    match write(&lines, &request.dest, request.media, &fetch, &cancel).await {
        Ok(missing_media) => Done {
            path: request.dest.to_string_lossy().into_owned(),
            messages,
            complete: gathered.reason.is_none(),
            reason: gathered.reason,
            missing_media,
        },
        Err(Stop::Cancelled) => Done::failed(CANCELLED),
        Err(Stop::Failed) => Done::failed(WRITE_FAILED),
    }
}

async fn whatsapp(
    session: &crate::whatsapp_session::WaSession,
    request: &Request,
    progress: watch::Sender<Progress>,
    mut cancel: watch::Receiver<bool>,
) -> Done {
    use crate::whatsapp::ExportFrame;
    let dest = request.dest.to_string_lossy();
    let (id, mut frames) = match session.export(&request.rid, &dest, request.media) {
        Ok(started) => started,
        Err(_) => return Done::failed(NOT_CONNECTED),
    };
    let mut asked = false;
    loop {
        tokio::select! {
            frame = frames.recv() => match frame {
                Some(ExportFrame::Progress { messages, oldest_ts }) => {
                    progress.send_replace(Progress { messages, oldest_ts });
                }
                Some(ExportFrame::Done { path, messages, complete, reason, missing_media }) => {
                    return Done { path, messages, complete, reason: if complete { None } else { reason }, missing_media };
                }
                None => return Done::failed(NOT_CONNECTED),
            },
            changed = cancel.changed(), if !asked => {
                if changed.is_err() || *cancel.borrow() {
                    asked = true;
                    session.export_cancel(&id);
                }
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Stop {
    Cancelled,
    Failed,
}

/// Writes `lines` to `dest` through a hidden sibling, renamed once whole:
/// the text alone, or a zip of it and the media. The media that could not
/// be fetched are counted and written as omitted.
async fn write(
    lines: &[Line],
    dest: &Path,
    media: bool,
    fetch: &history::Fetcher,
    cancel: &watch::Receiver<bool>,
) -> Result<u64, Stop> {
    let failed = |_| Stop::Failed;
    let (partial, file) = crate::partial::sibling(dest).map_err(failed)?;
    let result = async {
        let tz = Local;
        if !media {
            let mut out = BufWriter::new(file);
            for line in lines {
                if let Some(text) = render(line, &stamp(&tz, line.ts), None) {
                    out.write_all(text.as_bytes()).map_err(failed)?;
                }
            }
            out.flush().map_err(failed)?;
            return Ok(0);
        }
        let work = dest.with_file_name(format!(
            ".{}.{:016x}.media",
            dest.file_name().unwrap_or_default().to_string_lossy(),
            fastrand::u64(..)
        ));
        std::fs::create_dir(&work).map_err(failed)?;
        let result = async {
            let mut zip = archive::Zip::new(file);
            let mut text = BufWriter::new(std::fs::File::create(work.join("chat.txt")).map_err(failed)?);
            let (mut names, mut missing) = (MediaNames::default(), 0);
            for line in lines {
                let when = stamp(&tz, line.ts);
                let mut name = None;
                if let Some(m) = &line.media {
                    if *cancel.borrow() {
                        return Err(Stop::Cancelled);
                    }
                    let wanted = names.next(m.kind, &m.mime, &m.name, &day(&tz, line.ts));
                    let at = tz.timestamp_millis_opt(line.ts).earliest().map(|d| d.naive_local()).unwrap_or_default();
                    let local = work.join("media");
                    let added = fetch.download(&m.source, &local).await
                        && std::fs::File::open(&local)
                            .and_then(|mut f| {
                                let size = f.metadata()?.len();
                                zip.add(&wanted, &mut f, size, false, at)
                            })
                            .is_ok();
                    let _ = std::fs::remove_file(&local);
                    if added {
                        name = Some(wanted);
                    } else {
                        names.undo(&wanted);
                        missing += 1;
                    }
                }
                if let Some(rendered) = render(line, &when, name.as_deref()) {
                    text.write_all(rendered.as_bytes()).map_err(failed)?;
                }
            }
            text.flush().map_err(failed)?;
            drop(text);
            let mut chat = std::fs::File::open(work.join("chat.txt")).map_err(failed)?;
            let size = chat.metadata().map_err(failed)?.len();
            let txt = dest.file_stem().map(|s| format!("{}.txt", s.to_string_lossy())).unwrap_or_default();
            zip.add(&txt, &mut chat, size, true, Local::now().naive_local()).map_err(failed)?;
            zip.finish().map_err(failed)?;
            Ok(missing)
        }
        .await;
        let _ = std::fs::remove_dir_all(&work);
        result
    }
    .await;
    match result {
        Ok(missing) => match std::fs::rename(&partial, dest) {
            Ok(()) => Ok(missing),
            Err(_) => {
                let _ = std::fs::remove_file(&partial);
                Err(Stop::Failed)
            }
        },
        Err(stop) => {
            let _ = std::fs::remove_file(&partial);
            Err(stop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, ts: i64, author: &str, text: &str) -> Line {
        Line { id: id.into(), ts, author: author.into(), text: text.into(), ..Line::default() }
    }

    #[test]
    fn the_golden_export() {
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        let at = |h: u32, m: u32| tz.with_ymd_and_hms(2026, 12, 5, h, m, 0).unwrap().timestamp_millis();
        let image = Media { kind: "image", mime: "image/jpeg".into(), ..Media::default() };
        let mut files = MediaNames::default();
        let photo =
            Line { media: Some(image.clone()), ..line("3", at(14, 5), "Alice Martin", "caption of the picture") };
        let photo_name = files.next(image.kind, &image.mime, "", &day(&tz, photo.ts));
        let video = Media { kind: "video", mime: "video/mp4".into(), ..Media::default() };
        let rows: Vec<(Line, Option<String>)> = vec![
            (line("1", at(14, 3), "Alice Martin", "Hello"), None),
            (line("2", at(14, 4), "Bob", "first line\r\nsecond line of the same message"), None),
            (photo, Some(photo_name)),
            (Line { media: Some(video), ..line("4", at(14, 6), "Bob", "") }, None),
            (Line { deleted: true, ..line("5", at(14, 7), "Alice Martin", "") }, None),
            (line("6", at(14, 8), "", "Bob created the group \"Team\""), None),
            (line("7", at(14, 9), "", "Bob added Alice Martin"), None),
            (line("8", at(14, 10), "Bob", ""), None),
            (line("9", at(14, 11), "Me Myself", "mine"), None),
        ];
        let text: String = rows.iter().filter_map(|(l, file)| render(l, &stamp(&tz, l.ts), file.as_deref())).collect();
        assert_eq!(
            text,
            "05/12/2026, 14:03 - Alice Martin: Hello\n\
             05/12/2026, 14:04 - Bob: first line\n\
             second line of the same message\n\
             05/12/2026, 14:05 - Alice Martin: IMG-20261205-WA0001.jpg (file attached)\n\
             caption of the picture\n\
             05/12/2026, 14:06 - Bob: <Media omitted>\n\
             05/12/2026, 14:07 - Alice Martin: This message was deleted\n\
             05/12/2026, 14:08 - Bob created the group \"Team\"\n\
             05/12/2026, 14:09 - Bob added Alice Martin\n\
             05/12/2026, 14:11 - Me Myself: mine\n"
        );
    }

    #[test]
    fn media_names_count_in_order_and_never_repeat() {
        let mut files = MediaNames::default();
        assert_eq!(files.next("image", "image/jpeg", "", "20261205"), "IMG-20261205-WA0001.jpg");
        assert_eq!(files.next("document", "application/pdf", "report.pdf", "20261205"), "report.pdf");
        assert_eq!(files.next("document", "application/pdf", "report.pdf", "20261206"), "report (2).pdf");
        assert_eq!(files.next("document", "application/pdf", "", "20261206"), "DOC-20261206-WA0002.pdf");
        assert_eq!(files.next("audio", "audio/mpeg", "", "20261206"), "AUD-20261206-WA0003.mp3");
        let gone = files.next("video", "video/mp4", "", "20261207");
        files.undo(&gone);
        assert_eq!(files.next("video", "video/mp4", "", "20261207"), "VID-20261207-WA0004.mp4");
    }

    #[test]
    fn names_are_safe_and_partial_names_say_so() {
        assert_eq!(safe_name("Team: \"A/B\"?"), "Team_ _A_B__");
        assert_eq!(safe_name("..."), "chat");
        assert_eq!(file_name("général", false), "WhatsApp Chat with général.txt");
        assert_eq!(file_name("a/b", true), "WhatsApp Chat with a_b.zip");
        assert_eq!(
            partial_path(Path::new("/x/WhatsApp Chat with a.zip")),
            Path::new("/x/WhatsApp Chat with a (partial).zip")
        );
    }

    fn row(id: &str, ts: i64) -> MessageRow {
        MessageRow { id: id.into(), rid: "r".into(), ts, author_id: "u".into(), ..MessageRow::default() }
    }

    #[test]
    fn stored_messages_become_lines() {
        let text = MessageRow { text: Some("hi".into()), ..row("a", 1) };
        assert_eq!(lines_of(&text, "Alice"), vec![line("a", 1, "Alice", "hi")]);

        let removed = MessageRow { system_type: Some("rm".into()), ..row("b", 2) };
        assert!(lines_of(&removed, "Alice")[0].deleted);

        let locked = MessageRow { system_type: Some("e2e".into()), ..row("c", 3) };
        assert_eq!(lines_of(&locked, "Alice")[0].text, ENCRYPTED);
        let opened = MessageRow { text: Some("secret".into()), ..locked };
        assert_eq!(lines_of(&opened, "Alice")[0].text, "secret");

        let joined = MessageRow { system_type: Some("uj".into()), ..row("d", 4) };
        let system = &lines_of(&joined, "alice")[0];
        assert!(system.author.is_empty() && system.text.starts_with("alice "));

        let attachments = serde_json::json!([
            {"title": "photo.jpg", "title_link": "/file-upload/1/photo.jpg", "image_url": "/file-upload/1/photo.jpg",
             "image_type": "image/jpeg", "description": "look"},
            {"title": "notes.pdf", "title_link": "/file-upload/2/notes.pdf", "type": "file", "format": "application/pdf"}
        ]);
        let upload = MessageRow { attachments: Some(attachments.to_string()), ..row("e", 5) };
        let lines = lines_of(&upload, "Bob");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "look");
        assert_eq!(lines[0].media.as_ref().unwrap().kind, "image");
        assert_eq!(lines[1].media.as_ref().unwrap().kind, "document");
        assert_eq!(lines[1].media.as_ref().unwrap().name, "notes.pdf");
        assert!(lines[1].text.is_empty());
    }

    #[tokio::test]
    async fn a_text_export_lands_whole_at_its_destination() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(file_name("Team", false));
        let lines = vec![line("1", 1_700_000_000_000, "Alice", "Hello"), line("2", 1_700_000_060_000, "Bob", "")];
        let (_tx, cancel) = watch::channel(false);
        let fetch = history::Fetcher::none();
        assert_eq!(write(&lines, &dest, false, &fetch, &cancel).await, Ok(0));
        let text = std::fs::read_to_string(&dest).unwrap();
        assert!(text.ends_with(" - Alice: Hello\n") && text.lines().count() == 1, "{text}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no hidden leftovers");
    }

    #[tokio::test]
    async fn media_that_cannot_be_had_is_omitted_and_counted() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(file_name("Team", true));
        let photo = Media { kind: "image", mime: "image/jpeg".into(), source: "/nowhere".into(), ..Media::default() };
        let lines = vec![Line { media: Some(photo), ..line("1", 1_700_000_000_000, "Alice", "") }];
        let (_tx, cancel) = watch::channel(false);
        let fetch = history::Fetcher::none();
        assert_eq!(write(&lines, &dest, true, &fetch, &cancel).await, Ok(1));
        let bytes = std::fs::read(&dest).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(bytes.windows(26).any(|w| w == b"WhatsApp Chat with Team.tx"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no hidden leftovers");
    }
}
