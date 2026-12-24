//! Files on their way into a room: picked, dropped or pasted, then shown in a
//! staged in the composer (caption, image quality) before they are queued for upload.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::{gdk, gdk_pixbuf, gio, glib};
use rv_core::uploads::Refusal;

use crate::i18n::{t, tf};
use crate::on_tokio;

/// A reduced image is at most this wide or tall.
const REDUCED_SIDE: i32 = 1920;

#[derive(Debug, Clone)]
pub struct Picked {
    pub path: PathBuf,
    /// The name the room sees.
    pub name: String,
    /// Our own copy (a pasted picture): deleted once uploaded.
    pub temporary: bool,
}

pub fn scratch_dir() -> PathBuf {
    let dir = glib::user_cache_dir().join("rocket-vibe-rs").join("outgoing");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn scratch_file(name: &str) -> PathBuf {
    scratch_dir().join(format!("{:08x}-{name}", glib::random_int()))
}

pub fn mime_of(path: &Path) -> String {
    let data = std::fs::read(path).ok().map(|b| b.into_iter().take(4096).collect::<Vec<u8>>());
    let (content_type, _) = gio::content_type_guess(Some(path), data.as_deref());
    let mime = gio::content_type_get_mime_type(&content_type)
        .map_or_else(|| "application/octet-stream".to_owned(), |m| m.to_string());
    // Shared MIME info names Ogg by its codec (`audio/x-opus+ogg`): servers
    // and the other apps know `audio/ogg`, which plays as audio everywhere.
    if mime.starts_with("audio/x-") && mime.ends_with("+ogg") { "audio/ogg".to_owned() } else { mime }
}

fn reducible(mime: &str) -> bool {
    matches!(mime, "image/jpeg" | "image/png" | "image/webp" | "image/bmp" | "image/tiff")
}

/// A pasted picture, saved as PNG so it can travel like any file.
pub fn save_texture(texture: &gdk::Texture) -> Option<Picked> {
    let path = scratch_file("pasted.png");
    texture.save_to_png(&path).ok()?;
    let name = format!("{}-{}.png", t("attach.pasted_name"), glib::uuid_string_random());
    Some(Picked { path, name, temporary: true })
}

/// The words of a text too long for a message, saved so they can travel as a file.
pub fn save_text(words: &str) -> Option<Picked> {
    let path = rv_core::long_text::write(&scratch_dir(), words).ok()?;
    Some(Picked { path, name: rv_core::long_text::FILE_NAME.to_owned(), temporary: true })
}

/// Says a text is over the server's limit, and runs `send` when it is to go as
/// a file, where the server takes one.
pub fn offer_file(parent: &gtk::Widget, limit: rv_core::long_text::MessageLimit, send: impl Fn() + 'static) {
    let body = if limit.as_file { "long.as_file" } else { "long.shorten" };
    let dialog = adw::AlertDialog::builder()
        .heading(t("long.title"))
        .body(tf(body, &[("max", &limit.units.to_string())]))
        .close_response("cancel")
        .prefer_wide_layout(true)
        .build();
    dialog.add_responses(&[("cancel", t(if limit.as_file { "actions.cancel" } else { "long.close" }))]);
    if limit.as_file {
        dialog.add_responses(&[("send", t("long.send_file"))]);
        dialog.set_response_appearance("send", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("send"));
        dialog.connect_response(Some("send"), move |_, _| send());
    }
    crate::widgets::present(&dialog, Some(parent));
}

pub fn from_files(files: &[gio::File]) -> Vec<Picked> {
    files
        .iter()
        .filter_map(|f| f.path())
        .filter(|p| p.is_file())
        .map(|path| Picked {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path,
            temporary: false,
        })
        .collect()
}

/// The desktop's file chooser; several files at once.
pub fn choose(parent: &impl IsA<gtk::Widget>, done: impl Fn(Vec<Picked>) + 'static) {
    let window = parent.root().and_downcast::<gtk::Window>();
    let dialog = gtk::FileDialog::builder().title(t("attach.choose")).modal(true).build();
    dialog.open_multiple(window.as_ref(), None::<&gio::Cancellable>, move |result| {
        let Ok(model) = result else { return };
        let files: Vec<gio::File> = (0..model.n_items()).filter_map(|i| model.item(i).and_downcast()).collect();
        let picked = from_files(&files);
        if !picked.is_empty() {
            done(picked);
        }
    });
}

/// A copy scaled to fit `REDUCED_SIDE`, as JPEG; None when it would not be smaller.
fn reduce(path: &Path) -> Option<PathBuf> {
    let (_, width, height) = gdk_pixbuf::Pixbuf::file_info(path)?;
    if width <= REDUCED_SIDE && height <= REDUCED_SIDE && std::fs::metadata(path).ok()?.len() < 1024 * 1024 {
        return None;
    }
    let stem = path.file_stem().map_or_else(|| "image".to_owned(), |s| s.to_string_lossy().into_owned());
    let out = scratch_file(&format!("{stem}.jpg"));
    save_reduced(path, &out)?;
    Some(out)
}

/// gdk-pixbuf writes a JPEG in grayscale (glycin 2.2) or not at all (2.1) from a picture with alpha.
fn on_white(pixbuf: &gdk_pixbuf::Pixbuf) -> Option<gdk_pixbuf::Pixbuf> {
    let (width, height) = (pixbuf.width(), pixbuf.height());
    let flat = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, width, height)?;
    flat.fill(0xffff_ffff);
    pixbuf.composite(&flat, 0, 0, width, height, 0.0, 0.0, 1.0, 1.0, gdk_pixbuf::InterpType::Nearest, 255);
    Some(flat)
}

fn save_reduced(path: &Path, out: &Path) -> Option<()> {
    let pixbuf = gdk_pixbuf::Pixbuf::from_file_at_scale(path, REDUCED_SIDE, REDUCED_SIDE, true).ok()?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let pixbuf = if pixbuf.has_alpha() { on_white(&pixbuf)? } else { pixbuf };
    pixbuf.savev(out, "jpeg", &[("quality", "82")]).ok()
}

pub fn refusal_text(refusal: &Refusal, name: &str) -> String {
    match refusal {
        Refusal::TooLarge { max_mb } => tf("attach.too_large", &[("name", name), ("max", max_mb)]),
        Refusal::TypeNotAllowed { mime } => tf("attach.type_refused", &[("name", name), ("type", mime)]),
        Refusal::EncryptedFilesOff => tf("attach.encrypted_off", &[("name", name)]),
        Refusal::Unwritable => t("upload.failed").to_owned(),
    }
}

/// Files to a WhatsApp chat, one after the other (WhatsApp takes one send at a
/// time per chat here): pictures reduced like elsewhere unless the original
/// was asked for, a recording made here sent as a voice note, the caption on
/// the first file that can carry one (a voice note cannot: it then follows as
/// a text).
pub fn send_all_whatsapp(
    session: Arc<rv_core::whatsapp_session::WaSession>,
    rid: String,
    items: Vec<(Picked, String)>,
    caption: String,
    reduce_images: bool,
    toast: Rc<dyn Fn(String)>,
) {
    glib::spawn_future_local(async move {
        let mut caption = Some(caption).filter(|c| !c.trim().is_empty());
        for (item, mime) in items {
            let reduced = if reduce_images && reducible(&mime) { reduce(&item.path) } else { None };
            let (path, name, mime, temporary) = match reduced {
                Some(copy) => {
                    if item.temporary {
                        let _ = std::fs::remove_file(&item.path);
                    }
                    let stem = Path::new(&item.name)
                        .file_stem()
                        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                    (copy, format!("{stem}.jpg"), "image/jpeg".to_owned(), true)
                }
                None => (item.path.clone(), item.name.clone(), mime, item.temporary),
            };
            let voice = mime.starts_with("audio/ogg") && name.starts_with(t("voice.file_name"));
            let file = rv_core::whatsapp::OutgoingFile {
                chat: rid.clone(),
                path: path.to_string_lossy().into_owned(),
                name: name.clone(),
                mime,
                caption: if voice { String::new() } else { caption.take().unwrap_or_default() },
                reply: None,
                voice,
            };
            if !settled(&session, &rid).await || session.send_file(file).is_err() {
                toast(tf("attach.failed", &[("name", &name)]));
            } else if !settled(&session, &rid).await {
                toast(t("wa.send_uncertain").to_owned());
            }
            if temporary {
                let _ = std::fs::remove_file(&path);
            }
        }
        if let Some(text) = caption
            && settled(&session, &rid).await
            && session.send(&rid, &text, None).is_err()
        {
            toast(t("wa.send_failed").to_owned());
        }
    });
}

/// Waits, up to three minutes, for the chat's send in flight to settle.
async fn settled(session: &rv_core::whatsapp_session::WaSession, rid: &str) -> bool {
    for _ in 0..1800 {
        if !session.sending(rid) {
            return true;
        }
        glib::timeout_future(std::time::Duration::from_millis(100)).await;
    }
    false
}

#[allow(clippy::too_many_arguments)] // The batch, where it goes, and how to report.
pub fn send_all_provider(
    session: crate::media::Provider,
    rid: String,
    thread: Option<String>,
    items: Vec<(Picked, String)>,
    caption: String,
    reduce_images: bool,
    toast: Rc<dyn Fn(String)>,
    membership: Option<String>,
) {
    glib::spawn_future_local(async move {
        for (i, (item, mime)) in items.into_iter().enumerate() {
            let reduced = if reduce_images && reducible(&mime) { reduce(&item.path) } else { None };
            let (path, name, mime, temporary) = match reduced {
                Some(copy) => {
                    if item.temporary {
                        let _ = std::fs::remove_file(&item.path);
                    }
                    let stem = Path::new(&item.name)
                        .file_stem()
                        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                    (copy, format!("{stem}.jpg"), "image/jpeg".to_owned(), true)
                }
                None => (item.path.clone(), item.name.clone(), mime, item.temporary),
            };
            let caption = (i == 0 && !caption.trim().is_empty()).then(|| caption.clone());
            let (s, r, p, n) = (session.clone(), rid.clone(), path.clone(), name.clone());
            let membership = membership.clone();
            let thread = thread.clone();
            let result = on_tokio(async move {
                match s {
                    crate::media::Provider::RocketChat(s) => s
                        .attach_in(&r, thread.as_deref(), &p, &n, &mime, caption.as_deref(), temporary)
                        .await
                        .map_err(|e| refusal_text(&e, &n)),
                    crate::media::Provider::Vibez(s) => s
                        .attach_file_in(
                            &r,
                            thread.as_deref(),
                            &p,
                            &n,
                            &mime,
                            caption.as_deref(),
                            temporary,
                            membership.as_deref().unwrap_or(""),
                        )
                        .await
                        .map_err(|e| match e.code() {
                            "too-large:100" => refusal_text(&Refusal::TooLarge { max_mb: "100".into() }, &n),
                            "type-not-allowed" => refusal_text(&Refusal::TypeNotAllowed { mime }, &n),
                            _ => t("file.failed").into(),
                        }),
                    // Files are not sent to WhatsApp yet; its composer hides the button.
                    crate::media::Provider::WhatsApp(_) => Err(t("file.failed").into()),
                }
            })
            .await;
            if let Err(text) = result {
                if temporary {
                    let _ = std::fs::remove_file(&path);
                }
                toast(text);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reduced_picture_with_alpha_keeps_its_colours() {
        let file = |kind: &str| std::env::temp_dir().join(format!("rv-alpha-{}.{kind}", std::process::id()));
        let (source, reduced) = (file("png"), file("jpg"));
        let picture = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, REDUCED_SIDE + 480, 600).unwrap();
        picture.fill(0xff00_00ff);
        picture.new_subpixbuf(0, 0, 1200, 600).fill(0x0000_0000);
        picture.savev(&source, "png", &[]).unwrap();

        let saved = save_reduced(&source, &reduced);
        std::fs::remove_file(&source).unwrap();
        saved.expect("the picture is scaled and saved");
        let sent = gdk_pixbuf::Pixbuf::from_file(&reduced).unwrap();
        std::fs::remove_file(&reduced).unwrap();

        assert_eq!((sent.width(), sent.height()), (REDUCED_SIDE, 480));
        let bytes = sent.read_pixel_bytes();
        let pixel = |x: i32| {
            let at = (240 * sent.rowstride() + x * sent.n_channels()) as usize;
            [bytes[at], bytes[at + 1], bytes[at + 2]]
        };
        let [red, green, blue] = pixel(REDUCED_SIDE - 100);
        assert!(red > 240 && green < 15 && blue < 15, "opaque red became {red},{green},{blue}");
        assert!(pixel(100).iter().all(|c| *c > 240), "transparency became {:?}, not white", pixel(100));
    }
}
