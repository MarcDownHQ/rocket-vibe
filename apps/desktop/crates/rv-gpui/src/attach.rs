//! Files picked, dropped, pasted or recorded, on their way to a message.

use std::io::{BufWriter, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use rv_core::long_text::MessageLimit;
use rv_core::provider::Chat;
use rv_core::uploads::Refusal;
use rv_core::whatsapp::OutgoingFile;
use rv_core::whatsapp_session::WaSession;
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;

use crate::chat::ChatPage;
use crate::composer::Outgoing;
use crate::ui;

/// A reduced picture is at most this wide or tall.
const REDUCED_SIDE: u32 = 1920;
/// A smaller file that fits `REDUCED_SIDE` goes as it is.
const REDUCED_FROM: u64 = 1024 * 1024;

/// A file to send. `temporary` ones (a paste, a recording) are ours to delete.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub path: PathBuf,
    pub name: String,
    pub temporary: bool,
}

impl Picked {
    /// Deletes our own copy, once it is sent or given up.
    pub fn discard(&self) {
        if self.temporary {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub fn from_paths(paths: &[PathBuf]) -> Vec<Picked> {
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    paths
        .iter()
        .filter(|path| path.is_file())
        .map(|path| Picked { path: path.clone(), name: name(path), temporary: false })
        .collect()
}

/// The files a text names by their addresses and nothing else: how copied files
/// come on Wayland, where the toolkit reads the clipboard's text only.
pub fn from_uris(text: &str) -> Vec<Picked> {
    let path = |line: &str| url::Url::parse(line).ok().filter(|url| url.scheme() == "file")?.to_file_path().ok();
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let paths: Option<Vec<PathBuf>> = lines.map(|line| path(line).filter(|path| path.is_file())).collect();
    from_paths(&paths.unwrap_or_default())
}

/// Whether a text is only the paths of files: a file manager gives them beside
/// the files themselves, but they can also be copied as words.
#[cfg(target_os = "linux")]
pub fn only_paths(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.is_empty()).peekable();
    lines.peek().is_some() && lines.all(|line| line.starts_with('/') && std::path::Path::new(line).is_file())
}

/// Where pasted and recorded files wait until they are sent.
pub fn scratch_dir() -> PathBuf {
    rv_desktop::recorder::outgoing_dir().unwrap_or_else(|_| std::env::temp_dir())
}

fn scratch_file(name: &str) -> PathBuf {
    scratch_dir().join(format!("{}-{name}", rv_core::native::room_operation_id()))
}

/// What a file is, by its first bytes where its name says nothing or
/// something else. Reads the disk.
pub fn mime_of(path: &Path) -> String {
    let named = mime_guess::from_path(path).first();
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(4096).read_to_end(&mut head));
    let picture = image::guess_format(&head).ok().map(|format| format.to_mime_type());
    let text = read.is_ok() && !head.is_empty() && !head.contains(&0) && starts_as_text(&head);
    match (named, picture) {
        (Some(named), Some(picture)) if named.type_() == "image" => picture.to_owned(),
        // TypeScript shares its extension with a video format.
        (Some(named), _) if named.type_() == "video" && text => "text/plain".to_owned(),
        (Some(named), _) => named.essence_str().to_owned(),
        (None, Some(picture)) => picture.to_owned(),
        (None, None) if text => "text/plain".to_owned(),
        (None, None) => "application/octet-stream".to_owned(),
    }
}

/// Whether `head` is UTF-8, its last letter possibly cut.
fn starts_as_text(head: &[u8]) -> bool {
    std::str::from_utf8(head).map_or_else(|error| error.error_len().is_none(), |_| true)
}

/// A pasted picture, saved as PNG so it can travel like any file.
pub fn save_picture(picture: &Image) -> Option<Picked> {
    let path = scratch_file("pasted.png");
    match picture.format() {
        gpui_kit::ImageFormat::Png => std::fs::write(&path, picture.bytes()).ok()?,
        _ => image::load_from_memory(picture.bytes()).ok()?.save_with_format(&path, ImageFormat::Png).ok()?,
    }
    let name = format!("{}-{}.png", t("attach.pasted_name"), rv_core::native::room_operation_id());
    Some(Picked { path, name, temporary: true })
}

/// The words of a text too long for a message, saved so they can travel as a file.
pub fn save_text(words: &str) -> Option<Picked> {
    let path = rv_core::long_text::write(&scratch_dir(), words).ok()?;
    Some(Picked { path, name: rv_core::long_text::FILE_NAME.to_owned(), temporary: true })
}

/// The desktop's file chooser; several files at once.
pub fn choose(done: impl FnOnce(Vec<Picked>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let options =
        PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t("attach.choose").into()) };
    let chosen = cx.prompt_for_paths(options);
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let _ = cx.update(|window, cx| done(from_paths(&paths), window, cx));
        })
        .detach();
}

/// Says a text is over the server's limit, and runs `send` when it is to go as
/// a file, where the server takes one.
pub fn offer_file(
    limit: MessageLimit,
    send: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let max = limit.units.to_string();
    if limit.as_file {
        let body = tf("long.as_file", &[("max", &max)]);
        ui::confirm(t("long.title"), body, t("long.send_file"), false, send, window, cx);
    } else {
        ui::notice(t("long.title"), tf("long.shorten", &[("max", &max)]), t("long.close"), window, cx);
    }
}

pub fn refusal_text(refusal: &Refusal, name: &str) -> String {
    match refusal {
        Refusal::TooLarge { max_mb } => tf("attach.too_large", &[("name", name), ("max", max_mb)]),
        Refusal::TypeNotAllowed { mime } => tf("attach.type_refused", &[("name", name), ("type", mime)]),
        Refusal::EncryptedFilesOff => tf("attach.encrypted_off", &[("name", name)]),
        Refusal::Unwritable => t("upload.failed").to_owned(),
    }
}

fn reducible(mime: &str) -> bool {
    matches!(mime, "image/jpeg" | "image/png" | "image/webp" | "image/bmp" | "image/tiff")
}

/// JPEG has no transparency: what shows through is white.
fn on_white(picture: &DynamicImage) -> RgbImage {
    let picture = picture.to_rgba8();
    let mut flat = RgbImage::new(picture.width(), picture.height());
    for (pixel, below) in picture.pixels().zip(flat.pixels_mut()) {
        let [red, green, blue, alpha] = pixel.0.map(u32::from);
        below.0 = [red, green, blue].map(|channel| ((channel * alpha + 255 * (255 - alpha)) / 255) as u8);
    }
    flat
}

/// A copy scaled to fit `REDUCED_SIDE`, as JPEG; None when it would not be smaller.
fn reduce(path: &Path, out: &Path) -> Option<()> {
    let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let fits = width <= REDUCED_SIDE && height <= REDUCED_SIDE;
    if fits && std::fs::metadata(path).ok()?.len() < REDUCED_FROM {
        return None;
    }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    if !fits {
        picture = picture.resize(REDUCED_SIDE, REDUCED_SIDE, image::imageops::FilterType::CatmullRom);
    }
    let file = BufWriter::new(std::fs::File::create(out).ok()?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, 82).encode_image(&on_white(&picture)).ok()
}

/// The file as it goes: a picture reduced when asked. Slow, never on the main thread.
fn prepared(item: Picked, mime: String, smaller: bool) -> (Picked, String) {
    if !smaller || !reducible(&mime) {
        return (item, mime);
    }
    let stem = Path::new(&item.name).file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let copy = scratch_file("reduced.jpg");
    if reduce(&item.path, &copy).is_none() {
        let _ = std::fs::remove_file(&copy);
        return (item, mime);
    }
    item.discard();
    (Picked { path: copy, name: format!("{stem}.jpg"), temporary: true }, "image/jpeg".to_owned())
}

/// Where a batch of files goes.
#[derive(Clone)]
struct Route {
    chat: Chat,
    rid: String,
    thread: Option<String>,
    membership: Option<String>,
}

impl Route {
    /// Queues one file, or says why it does not go.
    async fn send(&self, item: &Picked, mime: String, caption: Option<String>) -> Result<(), String> {
        let (name, caption) = (item.name.as_str(), caption.as_deref());
        let thread = self.thread.as_deref();
        match &self.chat {
            Chat::Legacy(session) => session
                .attach_in(&self.rid, thread, &item.path, name, &mime, caption, item.temporary)
                .await
                .map_err(|refusal| refusal_text(&refusal, name)),
            Chat::Native(session) => session
                .attach_file_in(
                    &self.rid,
                    thread,
                    &item.path,
                    name,
                    &mime,
                    caption,
                    item.temporary,
                    self.membership.as_deref().unwrap_or_default(),
                )
                .await
                .map(drop)
                .map_err(|error| match error.code() {
                    "too-large:100" => refusal_text(&Refusal::TooLarge { max_mb: "100".into() }, name),
                    "type-not-allowed" => refusal_text(&Refusal::TypeNotAllowed { mime }, name),
                    _ => t("file.failed").into(),
                }),
            Chat::WhatsApp(session) => send_whatsapp_file(session, &self.rid, item, mime, caption).await,
        }
    }
}

/// Waits, up to three minutes, for the chat's send in flight to settle.
async fn settled(session: &WaSession, rid: &str) -> bool {
    for _ in 0..1800 {
        if !session.sending(rid) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    false
}

/// A recording made here goes as a voice note.
fn is_voice_note(item: &Picked, mime: &str) -> bool {
    mime.starts_with("audio/ogg") && item.name.starts_with(t("voice.file_name"))
}

/// Which file the caption goes with: the first, on WhatsApp the first that can carry one.
fn described(items: &[(Picked, String)], whatsapp: bool) -> usize {
    let carries = |(item, mime): &(Picked, String)| !whatsapp || !is_voice_note(item, mime);
    items.iter().position(carries).unwrap_or(items.len().saturating_sub(1))
}

/// WhatsApp takes one send at a time per chat here. A voice note carries no
/// caption: it follows as a text.
async fn send_whatsapp_file(
    session: &Arc<WaSession>,
    rid: &str,
    item: &Picked,
    mime: String,
    caption: Option<&str>,
) -> Result<(), String> {
    let voice = is_voice_note(item, &mime);
    let file = OutgoingFile {
        chat: rid.to_owned(),
        path: item.path.to_string_lossy().into_owned(),
        name: item.name.clone(),
        mime,
        caption: caption.filter(|_| !voice).unwrap_or_default().to_owned(),
        reply: None,
        voice,
    };
    let sent = settled(session, rid).await && session.send_file(file).is_ok();
    let sure = sent && settled(session, rid).await;
    item.discard();
    if !sent {
        return Err(tf("attach.failed", &[("name", &item.name)]));
    }
    if !sure {
        return Err(t("wa.send_uncertain").into());
    }
    match caption.filter(|_| voice) {
        Some(text) if session.send(rid, text, None).is_err() => Err(t("wa.send_failed").into()),
        _ => Ok(()),
    }
}

impl ChatPage {
    /// Files of the room's composer, or of its thread's, in order.
    pub fn send_files(&mut self, outgoing: Outgoing, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(chat), Some(open)) = (self.chat.clone(), self.current.clone()) else { return };
        // Rocket.Chat encrypts in `attach_in`.
        if open.encrypted && chat.native().is_some() {
            return self.send_private_files(outgoing, in_thread, window, cx);
        }
        let thread = self.thread.as_ref().filter(|_| in_thread).map(|thread| thread.read(cx));
        let route = Route {
            chat,
            rid: open.rid,
            thread: thread.map(|thread| thread.root_id.clone()),
            membership: outgoing.membership,
        };
        let smaller = !outgoing.original;
        let described = described(&outgoing.items, route.chat.whatsapp().is_some());
        let caption = Some(outgoing.caption).filter(|caption| !caption.trim().is_empty());
        cx.spawn(async move |this, cx| {
            for (at, (item, mime)) in outgoing.items.into_iter().enumerate() {
                let (route, caption) = (route.clone(), caption.clone().filter(|_| at == described));
                let sent = on_tokio(async move {
                    let ready = tokio::task::spawn_blocking(move || prepared(item, mime, smaller)).await;
                    let Ok((item, mime)) = ready else { return Err(t("file.failed").to_owned()) };
                    let sent = route.send(&item, mime, caption).await;
                    if sent.is_err() {
                        item.discard();
                    }
                    sent
                })
                .await;
                if let Err(text) = sent
                    && this.update(cx, |this, cx| this.toast(text, cx)).is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use image::{Rgba, RgbaImage};

    use super::*;

    fn file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rv-gpui-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_file_is_what_it_holds() {
        let png = file("picture");
        RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 255])).save_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!(mime_of(&png), "image/png");
        let named = file("picture.jpg");
        std::fs::rename(&png, &named).unwrap();
        assert_eq!(mime_of(&named), "image/png");
        let script = file("script.ts");
        std::fs::write(&script, "export const a = 1;\n").unwrap();
        assert_eq!(mime_of(&script), "text/plain");
        std::fs::write(&script, [0x47, 0x40, 0, 0x10]).unwrap();
        assert!(mime_of(&script).starts_with("video/"));
        let notes = file("notes");
        std::fs::write(&notes, "é".repeat(4096)).unwrap();
        assert_eq!(mime_of(&notes), "text/plain");
        std::fs::write(&notes, format!("a{}", "é".repeat(4096))).unwrap();
        assert_eq!(mime_of(&notes), "text/plain");
        for path in [named, script, notes] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn only_a_text_made_of_file_addresses_names_files() {
        let path = std::env::temp_dir().join(format!("rv a file {}", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        let uri = url::Url::from_file_path(&path).unwrap().to_string();
        assert_eq!(from_uris(&format!("{uri}\n{uri}\n")).len(), 2);
        assert_eq!(from_uris(&uri)[0].path, path);
        assert!(from_uris(&format!("look at {uri}")).is_empty());
        assert!(from_uris(&format!("{uri}\nhello")).is_empty());
        assert!(from_uris(&path.to_string_lossy()).is_empty());
        std::fs::remove_file(&path).unwrap();
        assert!(from_uris(&uri).is_empty());
    }

    #[test]
    fn a_reduced_picture_with_alpha_keeps_its_colours() {
        let (source, reduced) = (file("alpha.png"), file("alpha.jpg"));
        RgbaImage::from_fn(
            REDUCED_SIDE + 480,
            600,
            |x, _| if x < 1200 { Rgba([0; 4]) } else { Rgba([255, 0, 0, 255]) },
        )
        .save(&source)
        .unwrap();
        let saved = reduce(&source, &reduced);
        std::fs::remove_file(&source).unwrap();
        saved.expect("the picture is scaled and saved");
        let sent = image::open(&reduced).unwrap().to_rgb8();
        std::fs::remove_file(&reduced).unwrap();

        assert_eq!((sent.width(), sent.height()), (REDUCED_SIDE, 480));
        let [red, green, blue] = sent.get_pixel(REDUCED_SIDE - 100, 240).0;
        assert!(red > 240 && green < 15 && blue < 15, "opaque red became {red},{green},{blue}");
        assert!(sent.get_pixel(100, 240).0.iter().all(|channel| *channel > 240));
    }

    #[test]
    fn a_small_picture_goes_as_it_is() {
        let (source, reduced) = (file("small.png"), file("small.jpg"));
        RgbaImage::from_pixel(40, 40, Rgba([1, 2, 3, 255])).save(&source).unwrap();
        let item = Picked { path: source.clone(), name: "small.png".into(), temporary: false };
        assert!(reduce(&source, &reduced).is_none());
        assert_eq!(prepared(item.clone(), "image/png".into(), true), (item, "image/png".to_owned()));
        std::fs::remove_file(&source).unwrap();
    }

    #[test]
    fn a_file_says_what_it_is_by_its_name_then_by_its_bytes() {
        assert_eq!(mime_of(Path::new("/none/voice.ogg")), "audio/ogg");
        assert_eq!(mime_of(Path::new("/none/photo.JPG")), "image/jpeg");
        let bare = file("bare");
        for (bytes, mime) in [
            (&b"\x89PNG\r\n\x1a\n\0"[..], "image/png"),
            (b"some words", "text/plain"),
            (b"\0\x01\x02", "application/octet-stream"),
        ] {
            std::fs::write(&bare, bytes).unwrap();
            assert_eq!(mime_of(&bare), mime);
        }
        std::fs::remove_file(&bare).unwrap();
    }

    #[test]
    fn on_whatsapp_a_voice_note_leaves_the_caption_to_the_next_file() {
        let item = |name: &str, mime: &str| {
            (Picked { path: PathBuf::new(), name: name.into(), temporary: false }, mime.to_owned())
        };
        let voice = || item(&format!("{}-1.ogg", t("voice.file_name")), "audio/ogg");
        let batch = [voice(), item("a.png", "image/png")];
        assert_eq!((described(&batch, true), described(&batch, false)), (1, 0));
        assert_eq!(described(&[voice(), voice()], true), 1);
    }

    #[test]
    fn a_folder_is_not_picked() {
        assert!(from_paths(&[std::env::temp_dir()]).is_empty());
    }
}
