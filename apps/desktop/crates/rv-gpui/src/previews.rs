//! A file card's look inside the file: a PDF's first page, a text's first
//! lines, fetched unasked only while small (`FileAttachment::previews_unasked`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::RenderImage;
use rv_core::content::{FileAttachment, FileKind, TEXT_PREVIEW_MAX_BYTES, TextPreview, text_preview};

use crate::media::{self, Provider, cache_path};

pub const PAGE_WIDTH: u32 = 360;
pub const PAGE_MAX_HEIGHT: u32 = 300;
const KEPT: usize = 32;

#[derive(Clone)]
pub enum Preview {
    /// The top of the first page, and the file to open.
    Page(Arc<RenderImage>, PathBuf),
    Text(TextPreview),
}

static DRAWN: LazyLock<Mutex<HashMap<PathBuf, Option<Preview>>>> = LazyLock::new(Mutex::default);

/// Forgets what was drawn: a new session may see other files.
pub fn clear() {
    DRAWN.lock().unwrap_or_else(|gone| gone.into_inner()).clear();
}

/// Whether the file is already on disk. Only a Rocket.Chat or Mattermost file is kept there.
pub fn cached(provider: &Provider, file: &FileAttachment) -> bool {
    match provider {
        Provider::RocketChat(session) => !session.is_closed() && cache_path(session, file).exists(),
        Provider::Vibez(_) | Provider::WhatsApp(_) => false,
    }
}

/// What to show of `file` in its card, when its kind has a preview and it is
/// small enough or already here.
pub async fn of(provider: Provider, file: FileAttachment) -> Option<Preview> {
    if !matches!(file.kind, FileKind::Pdf | FileKind::Text) || !(file.previews_unasked() || cached(&provider, &file)) {
        return None;
    }
    let path = media::local_copy(provider, file.clone(), |_| {}).await?;
    tokio::task::spawn_blocking(move || drawn(file.kind, path)).await.ok().flatten()
}

fn drawn(kind: FileKind, path: PathBuf) -> Option<Preview> {
    if let Some(known) = DRAWN.lock().unwrap_or_else(|gone| gone.into_inner()).get(&path) {
        return known.clone();
    }
    let preview = match kind {
        FileKind::Pdf => first_page(&path).map(|page| Preview::Page(page, path.clone())),
        _ => first_lines(&path).map(Preview::Text),
    };
    let mut known = DRAWN.lock().unwrap_or_else(|gone| gone.into_inner());
    if known.len() >= KEPT {
        known.clear();
    }
    known.insert(path, preview.clone());
    preview
}

fn first_lines(path: &Path) -> Option<TextPreview> {
    use std::io::Read;
    let cap = TEXT_PREVIEW_MAX_BYTES as usize;
    let mut bytes = Vec::with_capacity(cap.min(64 * 1024));
    std::fs::File::open(path).ok()?.take(cap as u64 + 1).read_to_end(&mut bytes).ok()?;
    let cut = bytes.len() > cap;
    bytes.truncate(cap);
    let mut preview = text_preview(&bytes)?;
    preview.more |= cut;
    Some(preview)
}

fn first_page(path: &Path) -> Option<Arc<RenderImage>> {
    let (folder, png) = render(path)?;
    let page = std::fs::read(png).ok().and_then(|png| image::load_from_memory(&png).ok());
    let _ = std::fs::remove_dir_all(folder);
    page.map(|page| media::render_image(top_of(page)))
}

fn top_of(page: image::DynamicImage) -> image::DynamicImage {
    let height = page.width() * PAGE_MAX_HEIGHT / PAGE_WIDTH;
    if page.height() <= height { page } else { page.crop_imm(0, 0, page.width(), height) }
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
            include_str!("../../rv-gtk/src/pdf-page.ps1"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_page_shows_its_top() {
        let page = |height| top_of(image::DynamicImage::new_rgba8(720, height));
        assert_eq!((page(1018).width(), page(1018).height()), (720, 600));
        assert_eq!(page(400).height(), 400);
    }
}
