//! Files picked, dropped, pasted or recorded, on their way to a message.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use rv_core::long_text::MessageLimit;
use rv_core::uploads::Refusal;
use rv_desktop::i18n::{t, tf};

use crate::chat::ChatPage;
use crate::composer::Outgoing;
use crate::ui;

/// A file to send. `temporary` ones (a paste, a recording) are ours to delete.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub path: PathBuf,
    pub name: String,
    pub temporary: bool,
}

pub fn from_paths(paths: &[PathBuf]) -> Vec<Picked> {
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    paths
        .iter()
        .filter(|path| path.is_file())
        .map(|path| Picked { path: path.clone(), name: name(path), temporary: false })
        .collect()
}

/// Where pasted and recorded files wait until they are sent.
pub fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("rocket-vibe");
    let _ = std::fs::create_dir_all(&dir);
    dir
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

impl ChatPage {
    pub fn send_files(&mut self, outgoing: Outgoing, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_private_room() {
            self.send_private_files(outgoing, in_thread, window, cx);
        }
    }
}
