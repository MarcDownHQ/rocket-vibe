//! What the desktop apps share beyond the protocol core: accounts in the
//! keychain, the language choice, spell checking, voice recording and logs.
//! No interface toolkit here.

pub mod accounts;
pub mod background;
pub mod badge;
pub mod bundle;
#[cfg(target_os = "linux")]
pub mod call_browser;
pub mod crashlog;
pub mod experimental;
pub mod i18n;
pub mod logs;
pub mod mcp;
pub mod media;
pub mod notifications;
pub mod playback;
pub mod recorder;
pub mod secrets;
pub mod server_rail;
pub mod sign_in;
pub mod sounds;
pub mod spell;
#[cfg(windows)]
pub mod std_streams;
pub mod updater;
pub mod voice;
#[cfg(target_os = "linux")]
pub mod web_helper;
pub mod whatsapp_link;

use std::future::Future;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const APP_ID: &str = "com.rocketvibe.app";

/// The protocol core runs on tokio; the interface owns the main thread and
/// hops over with `on_tokio(..).await`.
pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime")
    })
}

pub async fn on_tokio<F>(future: F) -> F::Output
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(future).await.expect("tokio task")
}

/// Where the settings are kept, shared with the SwiftUI app.
pub fn config_dir() -> PathBuf {
    glib::user_config_dir().join("rocket-vibe-rs")
}

const HIDE_FORMATTING: &str = "hide-composer-formatting";

pub fn show_formatting() -> bool {
    !config_dir().join(HIDE_FORMATTING).exists()
}

pub fn set_show_formatting(show: bool) {
    let dir = config_dir();
    let path = dir.join(HIDE_FORMATTING);
    if show {
        let _ = std::fs::remove_file(path);
    } else {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(path, []);
    }
}

pub fn install_credential_sink() {
    // Microsoft rotates a Teams account's refresh token: the newest one goes back to the keyring.
    rv_core::teams::set_credential_sink(|info| {
        let info = info.clone();
        runtime().spawn(async move { secrets::save(&info).await });
    });
}
