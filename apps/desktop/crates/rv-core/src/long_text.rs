//! A text over the Rocket.Chat server's limit (`Message_MaxAllowedSize`): every
//! send of it is refused, so the apps offer it as a text file instead, as the
//! server's own client does (`Message_AllowConvertLongMessagesToAttachment`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use crate::actions::strip_quote_prefix;
use crate::session::Session;
use crate::sync::Backend;
use crate::uploads::Refusal;

pub const FILE_NAME: &str = "message.txt";
pub const FILE_TYPE: &str = "text/plain";
pub const SETTINGS: &str = "Message_MaxAllowedSize,Message_AllowConvertLongMessagesToAttachment,FileUpload_Enabled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageLimit {
    /// UTF-16 units, as the server counts.
    pub units: usize,
    /// Whether a longer text may go as a file.
    pub as_file: bool,
}

impl MessageLimit {
    /// None when the server limits nothing.
    pub fn from_settings(settings: &[Value]) -> Option<MessageLimit> {
        let get = |id: &str| {
            settings.iter().find(|s| s.get("_id").and_then(Value::as_str) == Some(id)).and_then(|s| s.get("value"))
        };
        let units = get("Message_MaxAllowedSize").and_then(Value::as_u64).filter(|n| *n > 0)?;
        let on = |id: &str| get(id).and_then(Value::as_bool) != Some(false);
        Some(MessageLimit {
            units: units as usize,
            as_file: on("Message_AllowConvertLongMessagesToAttachment") && on("FileUpload_Enabled"),
        })
    }
}

/// `text` cut for a file: its quote links, which stay the message, and the words.
pub fn split(text: &str) -> (Option<&str>, &str) {
    let words = strip_quote_prefix(text);
    let links = text[..text.len() - words.len()].trim();
    ((!links.is_empty()).then_some(links), words.trim())
}

/// Writes `words` under `dir`, in a file of its own.
pub fn write(dir: &Path, words: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{:016x}-{FILE_NAME}", fastrand::u64(..)));
    std::fs::write(&path, words)?;
    Ok(path)
}

impl Session {
    /// The server's limit when `text` is over it; None when it can go as it
    /// is. An encrypted room has none: the server cannot read the text.
    pub fn too_long(&self, rid: &str, text: &str) -> Option<MessageLimit> {
        if !matches!(self.backend(), Backend::RocketChat) || self.store.room_encrypted(rid) {
            return None;
        }
        let limit = self.store.message_limit()?;
        let sent = crate::compose::fenced(text.trim());
        (sent.encode_utf16().count() > limit.units).then_some(limit)
    }

    /// The limit a failed send is over: sending it again cannot succeed.
    pub fn failed_too_long(&self, id: &str) -> Option<MessageLimit> {
        let entry = self.store.failed_outbox(id)?;
        self.too_long(&entry.rid, &entry.text)
    }

    /// Sends the failed message `id` as a text file, written under `dir`. The
    /// message goes once the file is queued; refused, it stays.
    pub async fn resend_as_file(self: &Arc<Self>, id: &str, dir: &Path) -> Result<(), Refusal> {
        let Some(entry) = self.store.failed_outbox(id) else { return Ok(()) };
        let (links, words) = split(&entry.text);
        let path = write(dir, words).map_err(|_| Refusal::Unwritable)?;
        let sent =
            self.attach_in(&entry.rid, entry.thread_id.as_deref(), &path, FILE_NAME, FILE_TYPE, links, true).await;
        match sent {
            Ok(()) => {
                self.outbox.discard(id);
            }
            Err(_) => {
                let _ = std::fs::remove_file(&path);
            }
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_limit_and_the_file_come_from_the_public_settings() {
        let settings = |max: Value, convert: bool, uploads: bool| {
            MessageLimit::from_settings(&[
                json!({"_id": "Message_MaxAllowedSize", "value": max}),
                json!({"_id": "Message_AllowConvertLongMessagesToAttachment", "value": convert}),
                json!({"_id": "FileUpload_Enabled", "value": uploads}),
            ])
        };
        assert_eq!(settings(json!(5000), true, true), Some(MessageLimit { units: 5000, as_file: true }));
        assert_eq!(settings(json!(5000), false, true), Some(MessageLimit { units: 5000, as_file: false }));
        assert_eq!(settings(json!(5000), true, false), Some(MessageLimit { units: 5000, as_file: false }));
        assert_eq!(settings(json!(0), true, true), None);
        assert_eq!(MessageLimit::from_settings(&[]), None);
    }

    #[test]
    fn a_quote_stays_the_message_and_the_words_go_in_the_file() {
        let link = "https://chat.example.org/channel/general?msg=abc";
        assert_eq!(split(&format!("[ ]({link}) long words")), (Some(format!("[ ]({link})").as_str()), "long words"));
        assert_eq!(split(" long words "), (None, "long words"));
    }
}
