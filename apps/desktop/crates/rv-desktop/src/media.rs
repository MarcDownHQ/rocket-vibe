//! Where an account's pictures and files come from, whichever kind of server
//! it speaks to, and where they are kept once fetched.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rv_core::content::{FileAttachment, human_size};
use rv_core::session::Session;

use crate::i18n::{t, tf};
use crate::on_tokio;

#[derive(Clone)]
pub enum Provider {
    RocketChat(Arc<Session>),
    Vibez(Arc<rv_core::native::NativeSession>),
    /// Attachments the helper fetches and decrypts on demand (`wa-media:<id>`).
    WhatsApp(Arc<rv_core::whatsapp_session::WaSession>),
}

/// A WhatsApp attachment's file, fetched by the helper on first use.
async fn whatsapp_file(s: &Arc<rv_core::whatsapp_session::WaSession>, path: &str) -> Option<std::path::PathBuf> {
    let id = path.strip_prefix(rv_core::whatsapp::MEDIA_LINK)?.to_owned();
    let s = s.clone();
    on_tokio(async move { s.download(&id).await.ok() }).await
}
impl From<Arc<Session>> for Provider {
    fn from(s: Arc<Session>) -> Self {
        Self::RocketChat(s)
    }
}
impl Provider {
    pub fn key(&self, path: &str) -> String {
        match self {
            Self::RocketChat(s) => {
                format!("{}:{path}", rv_core::media::account_cache_key(&s.info.base_url, &s.info.user_id))
            }
            Self::Vibez(s) if path.starts_with("rv-preview:") => {
                format!("{}:{}:{}:{path}", s.info.base_url, s.info.user_id, s.preview_scope(path).unwrap_or_default())
            }
            Self::WhatsApp(s) => format!("{}:{}:{path}", s.info.base_url, s.info.user_id),
            Self::Vibez(s) => format!(
                "{}:{}:{:?}:{}:{}:{}:{path}",
                s.info.base_url,
                s.info.user_id,
                s.info.native,
                s.store.projection_token(),
                s.store.search_token(),
                s.emoji_version()
            ),
        }
    }
    pub fn current(&self, path: &str) -> bool {
        match self {
            Self::RocketChat(s) => !s.is_closed(),
            Self::WhatsApp(s) => !s.is_closed(),
            Self::Vibez(s) => {
                if path.starts_with("rv-preview:") {
                    s.preview_current(path)
                } else if path.starts_with("rv-emoji:") {
                    s.emoji_current(path)
                } else {
                    s.file_current(path)
                }
            }
        }
    }
    /// The media at `path`, or whether its failure is worth trying again: a
    /// server refusal (no photo, no such file) is not.
    pub async fn fetch(&self, path: &str) -> Result<Arc<rv_core::media::Media>, bool> {
        match self {
            Self::RocketChat(s) => s.media.fetch(path).await.map_err(|e| matches!(e.status, 0 | 408 | 429 | 500..)),
            Self::WhatsApp(s) => {
                let id = path.strip_prefix(rv_core::whatsapp::MEDIA_LINK).ok_or(false)?;
                let file = s.download(id).await.map_err(|_| true)?;
                let bytes = tokio::fs::read(file).await.map_err(|_| true)?;
                Ok(Arc::new(rv_core::media::Media { bytes, content_type: String::new() }))
            }
            Self::Vibez(s) => {
                let media = if path.starts_with("rv-preview:") {
                    s.preview_media(path).await
                } else if path.starts_with("rv-emoji:") {
                    s.emoji_media(path).await
                } else {
                    s.file_media(path).await
                };
                media.map(Arc::new).map_err(|_| true)
            }
        }
    }
    pub async fn download(&self, path: &str, dest: &std::path::Path) -> bool {
        match self {
            Self::RocketChat(s) => s.download_to(path, dest).await.is_ok(),
            Self::WhatsApp(s) => {
                let Some(id) = path.strip_prefix(rv_core::whatsapp::MEDIA_LINK) else { return false };
                match s.download(id).await {
                    Ok(file) => tokio::fs::copy(file, dest).await.is_ok(),
                    Err(_) => false,
                }
            }
            Self::Vibez(s) => {
                if path.starts_with("rv-preview:") {
                    s.download_preview(path, dest).await.is_ok()
                } else {
                    s.download_file(path, dest).await.is_ok()
                }
            }
        }
    }
    pub async fn local(&self, file: &rv_core::content::FileAttachment) -> Option<std::path::PathBuf> {
        match self {
            Self::RocketChat(s) => legacy_local_copy(s.clone(), file.clone(), |_| {}).await,
            Self::WhatsApp(s) => whatsapp_file(s, &file.url).await,
            Self::Vibez(s) => {
                let (s, path) = (s.clone(), file.url.clone());
                on_tokio(async move { s.local_file(&path).await.ok() }).await
            }
        }
    }
}

/// Where a server file is kept once fetched, so it opens again without a download.
fn cache_directory(session: &Session) -> PathBuf {
    static LEGACY_CLEANUP: std::sync::Once = std::sync::Once::new();
    LEGACY_CLEANUP.call_once(|| {
        // Old files have no provable owner and must never enter a new account.
        let _ = std::fs::remove_dir_all(glib::user_cache_dir().join("rocket-vibe-rs").join("files"));
    });
    glib::user_cache_dir()
        .join("rocket-vibe-rs")
        .join("files-v2")
        .join(rv_core::media::account_cache_key(&session.info.base_url, &session.info.user_id))
}

pub fn clear_file_cache(session: &Session) {
    let _ = std::fs::remove_dir_all(cache_directory(session));
}

pub fn cache_path(session: &Session, file: &FileAttachment) -> PathBuf {
    let dir = cache_directory(session);
    let _ = std::fs::create_dir_all(&dir);
    dir.join(rv_core::media::attachment_cache_name(&file.url, &file.title))
}

/// The file on disk, fetched the first time; `progress` hears the bytes
/// received, off the main thread.
pub async fn legacy_local_copy(
    session: Arc<Session>,
    file: FileAttachment,
    progress: impl Fn(u64) + Send + Sync + 'static,
) -> Option<PathBuf> {
    const STEP: u64 = 256 * 1024;
    if session.is_closed() {
        return None;
    }
    let path = cache_path(&session, &file);
    if path.exists() {
        return Some(path);
    }
    let dest = path.clone();
    let reported = AtomicU64::new(0);
    let report = move |received: u64| {
        if received >= reported.load(Ordering::Relaxed) + STEP {
            reported.store(received, Ordering::Relaxed);
            progress(received);
        }
    };
    let downloading = session.clone();
    on_tokio(async move { downloading.download_with_progress(&file.url, &dest, report).await.ok() }).await?;
    if session.is_closed() {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(path)
}

/// `legacy_local_copy` for any provider; a native file reports no progress.
pub async fn local_copy(
    provider: impl Into<Provider>,
    file: FileAttachment,
    progress: impl Fn(u64) + Send + Sync + 'static,
) -> Option<PathBuf> {
    match provider.into() {
        Provider::RocketChat(s) => legacy_local_copy(s, file, progress).await,
        other => other.local(&file).await,
    }
}

/// How far a download of `size` bytes has come.
pub fn progress_text(received: u64, size: Option<i64>) -> String {
    match size.filter(|s| *s > 0) {
        Some(size) => {
            let percent = (received.saturating_mul(100) / size as u64).min(100).to_string();
            tf("file.downloading", &[("percent", &percent)])
        }
        None => format!("{} {}", t("file.loading"), human_size(received as i64)),
    }
}

/// A free name for `name` in the Downloads folder: `n-name` when taken.
pub fn download_path(name: &str) -> PathBuf {
    let dir = glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(glib::home_dir);
    free_path_in(&dir, name)
}

fn safe_file_name(name: &str) -> String {
    let mapped: String =
        name.chars().map(|c| if c.is_control() || "/\\:<>\"|?*".contains(c) { '_' } else { c }).collect();
    let trimmed = mapped.trim_start_matches('.').trim_end_matches(['.', ' ']);
    if trimmed.is_empty() { "download".to_owned() } else { trimmed.to_owned() }
}

fn free_path_in(dir: &std::path::Path, name: &str) -> PathBuf {
    let mut safe = safe_file_name(name);
    if dir.join(&safe).parent() != Some(dir) {
        safe = "download".to_owned();
    }
    let mut path = dir.join(&safe);
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{n}-{safe}"));
        n += 1;
    }
    path
}

/// The server file `link` saved to Downloads as `name`.
pub async fn save_to_downloads(session: Arc<Session>, link: String, name: String) -> Option<PathBuf> {
    on_tokio(async move {
        let path = download_path(&name);
        session.download_to(&link, &path).await.ok()?;
        Some(path)
    })
    .await
}

/// Video drawn from CPU frames, not the GPU's: under NVIDIA's own driver,
/// whose GL driver crashed in GTK's renderer while drawing the GPU frames of
/// GTK's media backend, and under which WebKit's GPU path drew its video
/// black. `RV_SOFTWARE_VIDEO=1` asks for it anywhere.
pub fn video_on_cpu() -> bool {
    std::env::var("RV_SOFTWARE_VIDEO").as_deref() == Ok("1")
        || (cfg!(target_os = "linux") && std::path::Path::new("/proc/driver/nvidia/version").exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_stay_a_single_name_inside_the_folder() {
        assert_eq!(safe_file_name("report.pdf"), "report.pdf");
        assert_eq!(safe_file_name("C:evil.dll"), "C_evil.dll");
        assert_eq!(safe_file_name("../../a/b\\c"), "_.._a_b_c");
        assert_eq!(safe_file_name("a<b>\"c|d?e*\n"), "a_b__c_d_e__");
        assert_eq!(safe_file_name(".."), "download");
        assert_eq!(safe_file_name(".bashrc"), "bashrc");
        assert_eq!(safe_file_name("name. . "), "name");
        let dir = std::env::temp_dir().join(format!("rv-downloads-{}", std::process::id()));
        for name in ["..", ".", "", "C:evil.dll", "/etc/passwd"] {
            assert_eq!(free_path_in(&dir, name).parent(), Some(dir.as_path()), "{name}");
        }
    }
}
