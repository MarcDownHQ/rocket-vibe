//! "Export chat" for the Swift app: the same job rv-core runs for GTK,
//! followed by polling its progress and awaiting its end.

use std::sync::Arc;

use rv_core::export::{self, Job};
use rv_core::provider::Chat as Provider;

use crate::native::NativeChat;
use crate::native_crypto::messages::NativeCryptoMessages;
use crate::{Chat, on_tokio, runtime};

#[derive(uniffi::Record, Clone, Copy)]
pub struct ExportProgress {
    pub messages: u64,
    /// Milliseconds; 0 while nothing was read.
    pub oldest_ts: i64,
}

#[derive(uniffi::Record, Clone)]
pub struct ExportDone {
    /// Empty when nothing was written.
    pub path: String,
    pub messages: u64,
    pub complete: bool,
    pub reason: Option<String>,
    pub missing_media: u64,
}

impl From<export::Done> for ExportDone {
    fn from(d: export::Done) -> Self {
        ExportDone {
            path: d.path,
            messages: d.messages,
            complete: d.complete,
            reason: d.reason,
            missing_media: d.missing_media,
        }
    }
}

#[derive(uniffi::Object)]
pub struct ExportJob(Arc<Job>);

#[uniffi::export]
impl ExportJob {
    pub fn cancel(&self) {
        self.0.cancel();
    }

    pub fn progress(&self) -> ExportProgress {
        let p = self.0.progress();
        ExportProgress { messages: p.messages, oldest_ts: p.oldest_ts }
    }

    /// The end, once there.
    pub fn done(&self) -> Option<ExportDone> {
        self.0.done().map(Into::into)
    }

    /// Returns once the progress or the end moved, or after a second.
    pub async fn changed(&self) {
        let job = self.0.clone();
        on_tokio(async move {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), job.changed()).await;
        })
        .await;
    }
}

pub(crate) fn start(
    chat: Provider,
    rid: String,
    dest: String,
    media: bool,
    private: Option<export::PrivateRoom>,
) -> Arc<ExportJob> {
    let _runtime = runtime().enter();
    let request = export::Request { rid, dest: dest.into(), media };
    Arc::new(ExportJob(export::start(chat, request, private)))
}

/// `WhatsApp Chat with <room>.txt`, or `.zip` with the media.
#[uniffi::export]
pub fn export_file_name(title: String, media: bool) -> String {
    export::file_name(&title, media)
}

/// Keeps an incomplete export under its partial name; that name, or None when it could not be renamed.
#[uniffi::export]
pub fn export_keep_partial(path: String) -> Option<String> {
    export::keep_partial(std::path::Path::new(&path)).ok().map(|p| p.to_string_lossy().into_owned())
}

/// Why an export ended incomplete, as a sentence; `phone`: a WhatsApp account's.
#[uniffi::export]
pub fn export_reason(reason: String, phone: bool) -> String {
    rv_core::i18n::export_reason(&reason, phone)
}

#[uniffi::export]
impl Chat {
    /// Exports the whole room to the file `dest`.
    pub fn export_chat(&self, rid: String, dest: String, media: bool) -> Arc<ExportJob> {
        start(Provider::from(self.session.clone()), rid, dest, media, None)
    }
}

#[uniffi::export]
impl NativeChat {
    /// Exports the whole room to the file `dest`; a private room from its open view.
    pub fn export_chat(
        &self,
        room: String,
        dest: String,
        media: bool,
        private_view: Option<Arc<NativeCryptoMessages>>,
    ) -> Arc<ExportJob> {
        start(Provider::from(self.session.clone()), room, dest, media, private_view.map(|p| p.access()))
    }
}
