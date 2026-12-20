//! A file card's look inside the file: a PDF's first page, a text's first
//! lines, fetched unasked only while small (`FileAttachment::previews_unasked`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{gdk, glib};
use rv_core::content::{FileAttachment, FileKind, TEXT_PREVIEW_MAX_BYTES, TextPreview, text_preview};

use crate::cards::{cache_path, local_copy, open_file};
use crate::i18n::t;
use crate::{media, on_tokio};

const PAGE_WIDTH: i32 = 360;
const PAGE_MAX_HEIGHT: i32 = 300;
const KEPT: usize = 32;

thread_local! {
    static PAGES: RefCell<HashMap<PathBuf, Option<gdk::Texture>>> = RefCell::default();
    static TEXTS: RefCell<HashMap<PathBuf, Option<TextPreview>>> = RefCell::default();
}

fn remember<T>(map: &mut HashMap<PathBuf, T>, path: PathBuf, value: T) {
    if map.len() >= KEPT {
        map.clear();
    }
    map.insert(path, value);
}

/// Forgets what was rendered: a new session may see other files.
pub fn clear() {
    PAGES.with_borrow_mut(HashMap::clear);
    TEXTS.with_borrow_mut(HashMap::clear);
}

fn cached(provider: &media::Provider, file: &FileAttachment) -> bool {
    match provider {
        media::Provider::RocketChat(s) => !s.is_closed() && cache_path(s, file).exists(),
        media::Provider::Vibez(_) | media::Provider::WhatsApp(_) => false,
    }
}

/// Adds the preview of `file` to its `card` once fetched, when its kind has
/// one and it is small enough or already here.
pub fn attach(card: &gtk::Box, provider: &media::Provider, file: &FileAttachment) {
    if !matches!(file.kind, FileKind::Pdf | FileKind::Text) || !(file.previews_unasked() || cached(provider, file)) {
        return;
    }
    let (weak, provider, file) = (card.downgrade(), provider.clone(), file.clone());
    glib::spawn_future_local(async move {
        let Some(path) = local_copy(provider, file.clone()).await else { return };
        match file.kind {
            FileKind::Pdf => {
                if let Some(texture) = first_page(&path).await
                    && let Some(card) = weak.upgrade()
                {
                    card.prepend(&page_widget(&texture, &path));
                }
            }
            FileKind::Text => {
                if let Some(preview) = first_lines(&path).await
                    && let Some(card) = weak.upgrade()
                {
                    card.append(&text_widget(preview));
                }
            }
            _ => {}
        }
    });
}

fn page_widget(texture: &gdk::Texture, path: &Path) -> gtk::Widget {
    let (w, h) = rv_core::media::display_size(
        Some(texture.width().into()),
        Some(texture.height().into()),
        120,
        PAGE_WIDTH.into(),
        PAGE_MAX_HEIGHT.into(),
    );
    let frame = crate::widgets::media_frame(w, h, &["pdf-page"]);
    frame.add_overlay(
        &gtk::Picture::builder()
            .paintable(texture)
            .content_fit(gtk::ContentFit::Cover)
            .can_shrink(true)
            .valign(gtk::Align::Start)
            .build(),
    );
    frame.set_cursor(gdk::Cursor::from_name("pointer", None).as_ref());
    frame.set_tooltip_text(Some(t("file.open")));
    let click = gtk::GestureClick::new();
    let path = path.to_owned();
    click.connect_released(move |gesture, _, _, _| {
        if let Some(widget) = gesture.widget() {
            open_file(&widget, &path, || {});
        }
    });
    frame.add_controller(click);
    frame.upcast()
}

fn text_widget(preview: TextPreview) -> gtk::Widget {
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    let text = gtk::Label::builder()
        .label(preview.shown(false))
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::Char)
        .selectable(true)
        .css_classes(["text-preview"])
        .build();
    column.append(&text);
    if preview.folds() {
        let toggle = gtk::Button::builder()
            .label(t("file.show_more"))
            .halign(gtk::Align::Start)
            .css_classes(["flat", "text-preview-toggle"])
            .build();
        let expanded = std::cell::Cell::new(false);
        toggle.connect_clicked(move |button| {
            let open = !expanded.get();
            expanded.set(open);
            text.set_label(&preview.shown(open));
            button.set_label(if open { t("file.show_less") } else { t("file.show_more") });
        });
        column.append(&toggle);
    }
    column.upcast()
}

async fn first_lines(path: &Path) -> Option<TextPreview> {
    if let Some(known) = TEXTS.with_borrow(|t| t.get(path).cloned()) {
        return known;
    }
    let source = path.to_owned();
    let preview = on_tokio(async move {
        tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let cap = TEXT_PREVIEW_MAX_BYTES as usize;
            let mut bytes = Vec::with_capacity(cap.min(64 * 1024));
            std::fs::File::open(&source).ok()?.take(cap as u64 + 1).read_to_end(&mut bytes).ok()?;
            let cut = bytes.len() > cap;
            bytes.truncate(cap);
            let mut preview = text_preview(&bytes)?;
            preview.more |= cut;
            Some(preview)
        })
        .await
        .ok()
        .flatten()
    })
    .await;
    TEXTS.with_borrow_mut(|t| remember(t, path.to_owned(), preview.clone()));
    preview
}

async fn first_page(path: &Path) -> Option<gdk::Texture> {
    if let Some(known) = PAGES.with_borrow(|p| p.get(path).cloned()) {
        return known;
    }
    let source = path.to_owned();
    let png = on_tokio(async move { tokio::task::spawn_blocking(move || render(&source)).await.ok().flatten() }).await;
    let texture = png.as_ref().and_then(|(_, png)| gdk::Texture::from_filename(png).ok()).map(|t| top_of(&t));
    if let Some((dir, _)) = png {
        let _ = std::fs::remove_dir_all(dir);
    }
    PAGES.with_borrow_mut(|p| remember(p, path.to_owned(), texture.clone()));
    texture
}

fn top_of(page: &gdk::Texture) -> gdk::Texture {
    let height = page.width() * PAGE_MAX_HEIGHT / PAGE_WIDTH;
    if page.height() <= height {
        return page.clone();
    }
    let mut downloader = gdk::TextureDownloader::new(page);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    let top = glib::Bytes::from_bytes(&bytes, ..stride * height as usize);
    gdk::MemoryTexture::new(page.width(), height, gdk::MemoryFormat::R8g8b8a8, &top, stride).upcast()
}

/// The first page as a PNG, drawn by the system's own tools (poppler's
/// `pdftoppm`, macOS Quick Look), in a directory of its own to remove after.
fn render(pdf: &Path) -> Option<(PathBuf, PathBuf)> {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rv-pdf-{}-{n}", std::process::id()));
    std::fs::create_dir(&dir).ok()?;
    let width = (PAGE_WIDTH * 2).to_string();
    let png = if cfg!(target_os = "macos") {
        let name = format!("{}.png", pdf.file_name()?.to_string_lossy());
        let mut command = std::process::Command::new("qlmanage");
        command.args(["-t", "-s", &width, "-o"]).arg(&dir).arg(pdf);
        run(command).then(|| dir.join(name))
    } else if cfg!(windows) {
        let png = dir.join("page.png");
        let mut command = std::process::Command::new("powershell.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command.env("RV_INPUT_PDF", pdf).env("RV_OUTPUT_PNG", &png).env("RV_PAGE_WIDTH", &width).args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("pdf-page.ps1"),
        ]);
        run(command).then_some(png)
    } else if cfg!(unix) {
        let prefix = dir.join("page");
        let mut command = std::process::Command::new("pdftoppm");
        command.args(["-png", "-f", "1", "-l", "1", "-singlefile", "-scale-to", &width]).arg(pdf).arg(&prefix);
        run(command).then(|| prefix.with_extension("png"))
    } else {
        None
    };
    match png.filter(|png| png.exists()) {
        Some(png) => Some((dir, png)),
        None => {
            let _ = std::fs::remove_dir_all(&dir);
            None
        }
    }
}

/// Runs `command` to its end, killed past 15 s: a hostile file must not hang it.
fn run(mut command: std::process::Command) -> bool {
    use std::process::Stdio;
    let Ok(mut child) = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
