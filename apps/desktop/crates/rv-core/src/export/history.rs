//! A room's whole history, paged from its server back to its first message.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use super::{HISTORY_UNAVAILABLE, Line, NOT_CONNECTED, PRIVATE_HISTORY, Progress, lines_of};
use crate::native::NativeSession;
use crate::provider::Chat;
use crate::session::Session;
use crate::store::MessageRow;

/// A Vibez private room's open view: its messages exist only there.
pub type PrivateRoom = crate::native::crypto::enrollment::rooms::messages::Access;

const TRIES: u32 = 3;
const RATE_LIMIT_WAIT: u64 = 30;
const PRIVATE_PAGE: usize = 200;

pub(super) struct Gathered {
    pub lines: Vec<Line>,
    pub reason: Option<String>,
}

#[derive(Default)]
struct Collected {
    by_message: HashMap<String, Vec<Line>>,
    oldest: i64,
}

impl Collected {
    /// Keeps a message's lines, the later copy over an earlier one; whether it was new.
    fn add(&mut self, id: &str, lines: Vec<Line>) -> bool {
        if let Some(ts) = lines.iter().map(|l| l.ts).filter(|ts| *ts > 0).min()
            && (self.oldest == 0 || ts < self.oldest)
        {
            self.oldest = ts;
        }
        self.by_message.insert(id.to_owned(), lines).is_none()
    }

    fn tell(&self, progress: &watch::Sender<Progress>) {
        progress.send_replace(Progress { messages: self.by_message.len() as u64, oldest_ts: self.oldest });
    }

    fn end(self, reason: Option<&str>) -> Gathered {
        Gathered { lines: self.by_message.into_values().flatten().collect(), reason: reason.map(str::to_owned) }
    }
}

async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|c| *c).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Waits `seconds`; false when cancelled meanwhile.
async fn wait(seconds: u64, cancel: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(seconds)) => true,
        _ = cancelled(cancel) => false,
    }
}

pub(super) async fn gather(
    chat: &Chat,
    rid: &str,
    private: Option<PrivateRoom>,
    progress: &watch::Sender<Progress>,
    cancel: &mut watch::Receiver<bool>,
) -> Gathered {
    match (chat, private) {
        (Chat::Legacy(session), _) => legacy(session, rid, progress, cancel).await,
        (Chat::Native(_), Some(access)) => private_room(&access, progress, cancel).await,
        (Chat::Native(session), None) => native(session, rid, progress, cancel).await,
        (Chat::WhatsApp(_), _) => Collected::default().end(Some(NOT_CONNECTED)),
    }
}

fn legacy_author(session: &Session, row: &MessageRow) -> String {
    row.alias
        .clone()
        .or_else(|| session.person_label(&row.author_id))
        .or_else(|| row.author.clone())
        .unwrap_or_default()
}

/// Rocket.Chat, Mattermost, kChat, Slack and Teams: pages from the newest
/// back until the server has no older one. A rate limit is waited out.
async fn legacy(
    session: &Arc<Session>,
    rid: &str,
    progress: &watch::Sender<Progress>,
    cancel: &mut watch::Receiver<bool>,
) -> Gathered {
    let mut collected = Collected::default();
    collected.tell(progress);
    let (mut cursor, mut failures) = (None::<String>, 0);
    loop {
        let page = tokio::select! {
            page = session.export_page(rid, cursor.as_deref()) => page,
            _ = cancelled(cancel) => return collected.end(None),
        };
        match page {
            Ok((messages, next)) => {
                failures = 0;
                let mut added = 0;
                for message in &messages {
                    let row = session.open_row(MessageRow::from(message));
                    let author = legacy_author(session, &row);
                    added += usize::from(collected.add(&row.id, lines_of(&row, &author)));
                }
                collected.tell(progress);
                match next {
                    Some(next) if added > 0 || messages.is_empty() => cursor = Some(next),
                    _ => return collected.end(None),
                }
            }
            Err(e) if e.status == 429 => {
                if !wait(e.retry_after.unwrap_or(RATE_LIMIT_WAIT).clamp(1, 60), cancel).await {
                    return collected.end(None);
                }
            }
            Err(_) => {
                failures += 1;
                if failures >= TRIES {
                    return collected.end(Some(HISTORY_UNAVAILABLE));
                }
                if !wait(5 * u64::from(failures), cancel).await {
                    return collected.end(None);
                }
            }
        }
    }
}

fn native_rows(session: &NativeSession, rows: Vec<crate::native::store::MessageRow>, rid: &str) -> Vec<MessageRow> {
    rows.into_iter().map(|r| r.presentation(rid, &session.info.user_id)).collect()
}

/// A Vibez room: its pages stored back to the first, then each thread.
async fn native(
    session: &Arc<NativeSession>,
    rid: &str,
    progress: &watch::Sender<Progress>,
    cancel: &mut watch::Receiver<bool>,
) -> Gathered {
    let mut paged = Progress::default();
    progress.send_replace(paged);
    let mut failures = 0;
    let mut reason = None;
    loop {
        let page = tokio::select! {
            page = session.export_page(rid) => page,
            _ = cancelled(cancel) => return Collected::default().end(None),
        };
        match page {
            Ok(page) => {
                failures = 0;
                paged.messages += page.count as u64;
                if let Some(oldest) = page.oldest_ts.filter(|ts| *ts > 0) {
                    paged.oldest_ts = if paged.oldest_ts == 0 { oldest } else { paged.oldest_ts.min(oldest) };
                }
                progress.send_replace(paged);
                if !page.more {
                    break;
                }
                if !page.moved {
                    reason = Some(HISTORY_UNAVAILABLE);
                    break;
                }
            }
            Err(_) => {
                failures += 1;
                if failures >= TRIES {
                    reason = Some(HISTORY_UNAVAILABLE);
                    break;
                }
                if !wait(5 * u64::from(failures), cancel).await {
                    return Collected::default().end(None);
                }
            }
        }
    }
    let mut collected = Collected::default();
    let rows = native_rows(session, session.store.messages(rid, usize::MAX).unwrap_or_default(), rid);
    let roots: Vec<String> = rows.iter().filter(|r| r.thread_count > 0).map(|r| r.id.clone()).collect();
    for row in &rows {
        collected.add(&row.id, lines_of(row, row.author.as_deref().unwrap_or_default()));
    }
    collected.tell(progress);
    for root in roots {
        if *cancel.borrow() {
            return collected.end(None);
        }
        match session.load_thread(rid, &root).await {
            Ok(()) => {}
            Err(crate::native::Error::Protocol("unsupported_feature")) => break,
            Err(_) => reason = Some(HISTORY_UNAVAILABLE),
        }
        let replies = native_rows(session, session.store.thread_messages(rid, &root).unwrap_or_default(), rid);
        for row in &replies {
            collected.add(&row.id, lines_of(row, row.author.as_deref().unwrap_or_default()));
        }
        collected.tell(progress);
    }
    collected.end(reason)
}

/// A Vibez private room, from what its view retains on this device: whole
/// only when that reaches the room's creation.
async fn private_room(
    access: &PrivateRoom,
    progress: &watch::Sender<Progress>,
    cancel: &mut watch::Receiver<bool>,
) -> Gathered {
    let mut collected = Collected::default();
    collected.tell(progress);
    let (mut before, mut failures, mut first) = (None::<String>, 0, None::<MessageRow>);
    loop {
        let view = tokio::select! {
            view = access.refresh(before.clone(), PRIVATE_PAGE) => view,
            _ = cancelled(cancel) => return collected.end(None),
        };
        let view = match view {
            Ok(view) => view,
            Err(_) => {
                failures += 1;
                if failures >= TRIES {
                    return collected.end(Some(PRIVATE_HISTORY));
                }
                if !wait(2 * u64::from(failures), cancel).await {
                    return collected.end(None);
                }
                continue;
            }
        };
        failures = 0;
        let next = view
            .messages
            .iter()
            .filter_map(|m| m.position.as_deref())
            .filter_map(|p| p.parse::<u64>().ok())
            .min()
            .map(|p| p.to_string());
        for message in view.messages {
            let row = message.row;
            if first.as_ref().is_none_or(|f| row.ts < f.ts) {
                first = Some(row.clone());
            }
            collected.add(&row.id, lines_of(&row, row.author.as_deref().unwrap_or_default()));
        }
        collected.tell(progress);
        match next {
            Some(next) if view.has_older && before.as_ref() != Some(&next) => before = Some(next),
            _ => break,
        }
    }
    let whole = first.is_some_and(|f| f.system_type.as_deref() == Some("rv-room-created"));
    collected.end((!whole).then_some(PRIVATE_HISTORY))
}

/// Fetches attachments as the timeline does.
pub(super) struct Fetcher(pub Option<Chat>);

impl Fetcher {
    #[cfg(test)]
    pub fn none() -> Self {
        Fetcher(None)
    }

    pub async fn download(&self, source: &str, dest: &Path) -> bool {
        match &self.0 {
            Some(Chat::Legacy(session)) => {
                if session.download_to(source, dest).await.is_ok() {
                    return true;
                }
                match session.media.fetch(source).await {
                    Ok(media) if !media.bytes.is_empty() => std::fs::write(dest, &media.bytes).is_ok(),
                    _ => false,
                }
            }
            Some(Chat::Native(session)) => session.download_file(source, dest).await.is_ok(),
            Some(Chat::WhatsApp(_)) | None => false,
        }
    }
}
