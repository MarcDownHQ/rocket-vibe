//! End-to-end encrypted rooms of a Vibez server, and their threads. What is
//! read of them lives here, in memory, until the room is left.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::rooms::messages::{Access, Delivery, SendMessage, View};
use rv_core::store::MessageRow;
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;

use crate::chat::ChatPage;
use crate::chat_native::Edit;
use crate::chat_quotes::Transfer;
use crate::composer::Outgoing;
use crate::native_crypto;
use crate::native_quote_cards::{QuoteCards, membership, version};
use crate::thread::ThreadPage;
use crate::ui::Tasks;

const PAGE: usize = 200;
/// A thread's private messages are read again this often while it shows.
const THREAD_REFRESH: std::time::Duration = std::time::Duration::from_secs(10);

/// A private view, closed when dropped.
pub(crate) struct Held(Access);

impl Held {
    pub fn new(access: Access) -> Self {
        Held(access)
    }

    pub fn get(&self) -> &Access {
        &self.0
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// A private message's id, the operation that sent it, and its place in the room.
#[derive(Debug, Clone, PartialEq)]
struct Meta {
    id: String,
    operation: String,
    position: Option<String>,
}

#[derive(Default)]
pub struct State {
    access: Option<Held>,
    ready: bool,
    restored: bool,
    /// A read asked while one was running: it runs again once that one ends.
    stale: bool,
    rows: Vec<MessageRow>,
    meta: Vec<Meta>,
    /// Moves as the room is left: an answer to an earlier one is dropped.
    pub(crate) generation: u64,
    /// A message quoted from another room, answered once this one is ready.
    pub(crate) transfer: Option<Transfer>,
}

impl State {
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// What the open private view reads its room with.
    pub fn access(&self) -> Option<Access> {
        self.access.as_ref().map(|held| held.0.clone())
    }

    pub fn rows(&self) -> Vec<MessageRow> {
        self.rows.clone()
    }

    /// The place before which the next older page is read.
    fn before(&self) -> Option<String> {
        let positions = self.meta.iter().filter_map(|meta| meta.position.as_ref()?.parse::<u64>().ok());
        positions.min().map(|position| position.to_string())
    }
}

/// An older page, followed by the newer one already on screen. A message may
/// be in both: still being sent on one, accepted on the other.
fn merge_older(mut older: Vec<(MessageRow, Meta)>, kept: Vec<(MessageRow, Meta)>) -> Vec<(MessageRow, Meta)> {
    let mut ids: HashSet<String> = older.iter().map(|(_, meta)| meta.id.clone()).collect();
    let mut operations: HashSet<String> = older.iter().map(|(_, meta)| meta.operation.clone()).collect();
    for (row, meta) in kept {
        if !ids.contains(&meta.id) && !operations.contains(&meta.operation) {
            ids.insert(meta.id.clone());
            operations.insert(meta.operation.clone());
            older.push((row, meta));
        }
    }
    older
}

type Read = Result<(Option<Held>, View), Error>;

/// Reads a private room or thread; the view is the one opened, unless `held`.
async fn read(
    session: Arc<NativeSession>,
    held: Option<Access>,
    room: String,
    root: Option<String>,
    before: Option<String>,
    catch_up: usize,
) -> Read {
    let opened = match held {
        Some(_) => None,
        None => Some(Held(native_crypto::access(&session).await?.messages(room, root).await?)),
    };
    let access = held.as_ref().or(opened.as_ref().map(|held| &held.0)).expect("held or just opened");
    let mut view = access.refresh(before.clone(), PAGE).await?;
    for _ in 0..catch_up {
        if !view.catching_up {
            break;
        }
        view = access.refresh(before.clone(), PAGE).await?;
    }
    Ok((opened, view))
}

fn failure_text(error: &Error, name: &str) -> String {
    match error {
        Error::Session(rv_core::native::Error::Protocol("too-large:100")) => {
            tf("attach.too_large", &[("name", name), ("max", "100")])
        }
        _ => t("crypto.failed").to_owned(),
    }
}

impl ThreadState {}

impl ChatPage {
    pub fn close_native_crypto(&mut self, cx: &mut Context<Self>) {
        self.close_room_quotes(cx);
        if let Some(thread) = self.thread.clone() {
            thread.update(cx, |thread, cx| thread.close_private(cx));
        }
        self.crypto = State { generation: self.crypto.generation + 1, ..Default::default() };
        self.composer.update(cx, |composer, cx| composer.clear_reply(cx));
    }

    pub(crate) fn show_private_rows(&mut self, session: &NativeSession, cx: &mut Context<Self>) {
        let rows = rv_core::timeline::group(self.crypto.rows.clone());
        let version = version(session);
        self.list.update(cx, |list, cx| list.set_ordered_rows(rows, version, cx));
    }

    /// Reads the open private room, its older messages when `older`.
    pub(crate) fn crypto_history(&mut self, older: bool, cx: &mut Context<Self>) -> Task<bool> {
        if self.loading {
            self.crypto.stale |= !older;
            return Task::ready(false);
        }
        let (Some(session), Some(rid)) = (self.native_session(), self.current_rid()) else {
            return Task::ready(false);
        };
        let before = if older { self.crypto.before() } else { None };
        if !session.crypto_settings_supported() || (older && (before.is_none() || !self.has_older)) {
            return Task::ready(false);
        }
        let generation = self.crypto.generation;
        let selected = self.composer.read(cx).private_reply();
        let access = self.crypto.access();
        let window = self.window;
        self.set_loading(true, cx);
        cx.spawn(async move |this, cx| {
            let result = on_tokio(read(session.clone(), access, rid, None, before, 0)).await;
            window
                .update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        if this.crypto.generation != generation || !this.shows_native(&session) {
                            return false;
                        }
                        let replied = selected.is_some() && this.composer.read(cx).private_reply() == selected;
                        this.private_page(&session, result, older, replied, window, cx)
                    })
                    .unwrap_or(false)
                })
                .unwrap_or(false)
        })
    }

    /// Asks for the room again in a moment, if it is still the open one.
    fn read_private_again(&mut self, millis: u64, cx: &mut Context<Self>) {
        let generation = self.crypto.generation;
        cx.later(millis, move |this, cx| {
            if this.crypto.generation == generation {
                this.crypto_history(false, cx).detach();
            }
        });
    }

    fn private_page(
        &mut self,
        session: &Arc<NativeSession>,
        result: Read,
        older: bool,
        replied: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.set_loading(false, cx);
        if std::mem::take(&mut self.crypto.stale) {
            self.read_private_again(0, cx);
        }
        let (opened, view) = match result {
            Ok(read) => read,
            Err(_) => {
                self.crypto.ready = false;
                if self.crypto.access.as_ref().is_some_and(|held| held.0.check().is_err()) {
                    self.close_native_crypto(cx);
                    self.composer.update(cx, |composer, cx| composer.wipe_native(window, cx));
                    self.list.update(cx, |list, cx| list.clear(cx));
                    // The session was renewed: the room opens again with new access.
                    self.read_private_again(0, cx);
                    return false;
                }
                self.toast(t("crypto.failed"), cx);
                return false;
            }
        };
        if opened.is_some() {
            self.crypto.access = opened;
        }
        if !std::mem::replace(&mut self.crypto.restored, true)
            && let (Some(access), Some(rid)) = (self.crypto.access(), self.current_rid())
        {
            self.composer.update(cx, |composer, cx| {
                composer.bind_private(access, &view.draft, window, cx);
                composer.load_native_commands(session, &rid, cx);
            });
        }
        if replied {
            self.composer.update(cx, |composer, cx| composer.refresh_private_reply(view.selected_quote, cx));
        }
        let mut page: Vec<_> = view
            .messages
            .into_iter()
            .map(|message| {
                let meta =
                    Meta { id: message.row.id.clone(), operation: message.operation, position: message.position };
                (message.row, meta)
            })
            .collect();
        if older {
            let rows = std::mem::take(&mut self.crypto.rows);
            page = merge_older(page, rows.into_iter().zip(std::mem::take(&mut self.crypto.meta)).collect());
        }
        (self.crypto.rows, self.crypto.meta) = page.into_iter().unzip();
        self.crypto.ready = view.can_send && !view.catching_up;
        self.has_older = view.has_older;
        self.reload_messages(cx);
        if view.catching_up {
            self.read_private_again(150, cx);
        } else if let Some(transfer) = self.crypto.transfer.take() {
            self.receive_quote(transfer, window, cx);
        }
        true
    }

    /// Runs an action on the open private room, then reads it again. `done`
    /// is told whether it worked, if the room is still open.
    fn private_action<F>(
        &mut self,
        action: F,
        window: &mut Window,
        done: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let generation = self.crypto.generation;
        cx.work_in(window, action, move |this, result, window, cx| {
            if this.crypto.generation != generation {
                return;
            }
            if result.is_err() {
                this.toast(t("crypto.failed"), cx);
            }
            done(this, result.is_ok(), window, cx);
            this.crypto_history(false, cx).detach();
        });
    }

    pub(crate) fn send_native_crypto(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(access) = self.crypto.access().filter(|_| self.crypto.ready) else {
            self.composer.update(cx, |composer, cx| composer.set_text(&text, window, cx));
            return;
        };
        let selected = self.composer.read(cx).private_reply();
        let send = send(access, text.clone(), None, selected.clone());
        self.private_action(
            send,
            window,
            move |this, sent, window, cx| {
                this.composer.update(cx, |composer, cx| {
                    if !sent {
                        composer.put_back(&text, window, cx);
                    } else if composer.private_reply() == selected {
                        composer.clear_reply(cx);
                    }
                });
            },
            cx,
        );
    }

    /// Encrypted files, one private message each, the caption on the first.
    /// Originals only: reducing a picture would need a plaintext copy here.
    pub fn send_private_files(
        &mut self,
        outgoing: Outgoing,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let thread = self.thread.clone().filter(|_| in_thread);
        let access = match &thread {
            Some(thread) => thread.read(cx).private_access(),
            None => self.crypto.access().filter(|_| self.crypto.ready),
        };
        let Some(access) = access else {
            let composer = thread.map_or_else(|| self.composer.clone(), |thread| thread.read(cx).composer.clone());
            composer.update(cx, |composer, cx| {
                composer.stage(outgoing.items.into_iter().map(|(item, _)| item).collect(), window, cx);
                composer.put_back(&outgoing.caption, window, cx);
            });
            return self.toast(t("crypto.failed"), cx);
        };
        let generation = self.crypto.generation;
        let thread = thread.map(|thread| thread.downgrade());
        cx.spawn_in(window, async move |this, cx| {
            let mut caption = Some(outgoing.caption);
            for (item, mime) in outgoing.items {
                let (access, path, name) = (access.clone(), item.path.clone(), item.name.clone());
                let caption = caption.take().unwrap_or_default();
                let result = on_tokio(async move {
                    let result = access.send_file(path, name, mime, caption).await;
                    if item.temporary {
                        let _ = tokio::fs::remove_file(&item.path).await;
                    }
                    (result, item.name)
                });
                let (result, name) = result.await;
                let here = this.update(cx, |this, cx| {
                    if let Err(error) = &result {
                        this.toast(failure_text(error, &name), cx);
                    }
                    if this.crypto.generation != generation {
                        return;
                    }
                    match thread.as_ref().and_then(WeakEntity::upgrade) {
                        Some(thread) => thread.update(cx, |thread, cx| thread.reload(cx)),
                        None => this.crypto_history(false, cx).detach(),
                    }
                });
                if here.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Answers a private message of the room, or of its open thread.
    pub(crate) fn quote_private(&mut self, id: &str, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(thread) = self.thread.clone().filter(|_| in_thread) {
            return thread.update(cx, |thread, cx| thread.quote_private(id, window, cx));
        }
        let Some(access) = self.crypto.access().filter(|_| self.crypto.ready) else { return };
        let (id, generation) = (id.to_owned(), self.crypto.generation);
        cx.work_in(window, async move { access.select_quote(id).await }, move |this, preview, window, cx| {
            if this.crypto.generation != generation {
                return;
            }
            match preview {
                Ok(preview) => {
                    this.composer.update(cx, |composer, cx| composer.set_private_reply(preview, window, cx));
                }
                Err(_) => this.toast(t("quote.unavailable"), cx),
            }
        });
    }

    /// Edits my private message in place; saving sends an encrypted edit.
    pub(crate) fn start_crypto_edit(
        &mut self,
        row: &MessageRow,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if row.outbox_status.is_some() {
            return;
        }
        let text = row.text.clone().unwrap_or_default();
        self.native.edit = Some(Edit { id: row.id.clone(), revision: String::new(), initial: text.clone() });
        self.list_of(in_thread, cx).update(cx, |list, cx| list.start_edit(row, &text, window, cx));
    }

    /// Sends an encrypted edit (`Some(text)`) or deletion (`None`).
    pub(crate) fn crypto_amend(
        &mut self,
        id: String,
        text: Option<String>,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(thread) = self.thread.clone().filter(|_| in_thread) {
            return thread.update(cx, |thread, cx| {
                thread.private_action(move |access| async move { access.amend(id, text).await }, cx);
            });
        }
        if let Some(access) = self.crypto.access() {
            self.private_action(async move { access.amend(id, text).await }, window, |_, _, _, _| {}, cx);
        }
    }

    /// Sends an encrypted reaction (`present`) or its withdrawal.
    pub(crate) fn crypto_react(
        &mut self,
        id: String,
        emoji: String,
        present: bool,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if present && let Some(session) = self.native_session() {
            crate::reactions::record(&session.info.base_url, &session.info.user_id, &emoji);
        }
        if let Some(thread) = self.thread.clone().filter(|_| in_thread) {
            return thread.update(cx, |thread, cx| {
                thread.private_action(move |access| async move { access.react(id, emoji, present).await }, cx);
            });
        }
        if let Some(access) = self.crypto.access() {
            self.private_action(async move { access.react(id, emoji, present).await }, window, |_, _, _, _| {}, cx);
        }
    }

    /// Sends a private message that has not left yet again, or gives it up.
    pub(crate) fn crypto_retry(
        &mut self,
        id: &str,
        cancel: bool,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(thread) = self.thread.clone().filter(|_| in_thread) {
            return thread.update(cx, |thread, cx| thread.retry_private(id, cancel, cx));
        }
        let operation = self.crypto.meta.iter().find(|meta| meta.id == id).map(|meta| meta.operation.clone());
        if let (Some(access), Some(operation)) = (self.crypto.access(), operation) {
            self.private_action(settle(access, operation, cancel), window, |_, _, _, _| {}, cx);
        }
    }
}

async fn settle(access: Access, operation: String, cancel: bool) -> Result<(), Error> {
    if cancel { access.cancel(operation).await } else { access.resume(operation).await }
}

async fn send(
    access: Access,
    text: String,
    root: Option<String>,
    quoted: Option<rv_core::native::crypto::enrollment::rooms::messages::QuoteSelection>,
) -> Result<(), Error> {
    access.set_draft(text.clone()).await?;
    let document = SendMessage {
        also_in_room: false,
        operation_id: rv_core::native::room_operation_id(),
        text,
        reply_to: root,
        quotes: quoted.iter().map(|quoted| quoted.reference.clone()).collect(),
        cards: vec![],
        files: vec![],
    };
    access.send_selected(document, quoted.into_iter().collect()).await
}

/// What a thread of a Vibez room keeps: the quotes of an ordinary one, or the
/// private view of an encrypted one.
#[derive(Default)]
pub struct ThreadState {
    private: bool,
    pub(crate) window: Option<AnyWindowHandle>,
    cards: Option<Entity<QuoteCards>>,
    access: Option<Held>,
    /// The operations of the messages still being sent, by message.
    meta: Vec<(String, String)>,
    loading: bool,
    stale: bool,
    restored: bool,
    generation: u64,
    /// Something to know about the thread, above its messages.
    pub(crate) note: Option<&'static str>,
    _refresh: Option<Task<()>>,
}

impl ThreadState {
    /// Only the messages this device kept are in the thread.
    pub(crate) fn retained(&self) -> bool {
        self.private && self.restored && self.note.is_none()
    }
}

impl ThreadState {
    pub fn is_private(&self) -> bool {
        self.private
    }

    pub(crate) fn cards(&self) -> Option<&Entity<QuoteCards>> {
        self.cards.as_ref()
    }

    pub(crate) fn open_ordinary(&mut self, cards: Entity<QuoteCards>) {
        self.cards = Some(cards);
    }
}

impl ThreadPage {
    pub(crate) fn open_private(&mut self, cx: &mut Context<Self>) {
        self.private.private = true;
        self.private._refresh = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(THREAD_REFRESH).await;
                if this.update(cx, |this, cx| this.reload(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    pub fn close_private(&mut self, cx: &mut Context<Self>) {
        if let Some(cards) = &self.private.cards {
            cards.update(cx, |cards, _| cards.close());
        }
        if !self.private.private {
            return;
        }
        self.private.generation += 1;
        self.private.loading = false;
        self.private.stale = false;
        self.private.restored = false;
        self.private.access = None;
        self.private.meta.clear();
        self.writable = false;
        self.wipe_composer(cx);
        self.list.update(cx, |list, cx| list.clear(cx));
        cx.notify();
    }

    /// The thread's private view, once loaded and still current.
    pub fn private_access(&self) -> Option<Access> {
        self.private.access.as_ref().map(|held| held.0.clone()).filter(|_| self.private_current())
    }

    fn private_current(&self) -> bool {
        self.chat.native().is_some_and(|session| {
            !session.is_closed()
                && self.membership.is_some()
                && membership(session, &self.rid) == self.membership
                && matches!(session.store.room_encrypted(&self.rid), Ok(true))
        })
    }

    pub(crate) fn reload_private(&mut self, cx: &mut Context<Self>) {
        if !self.private_current() || self.private.access.as_ref().is_some_and(|held| held.0.check().is_err()) {
            return self.close_private(cx);
        }
        if self.private.loading {
            self.private.stale = true;
            return;
        }
        let Some(session) = self.chat.native().filter(|session| session.crypto_settings_supported()).cloned() else {
            return;
        };
        let Some(window) = self.private.window else { return };
        self.private.loading = true;
        let generation = self.private.generation;
        let selected = self.composer.read(cx).private_reply();
        let access = self.private.access.as_ref().map(|held| held.0.clone());
        let (rid, root) = (self.rid.clone(), self.root_id.clone());
        cx.spawn(async move |this, cx| {
            let result = on_tokio(read(session.clone(), access, rid, Some(root), None, 8)).await;
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.private.generation != generation || !this.private_current() {
                        return;
                    }
                    let replied = selected.is_some() && this.composer.read(cx).private_reply() == selected;
                    this.private_page(&session, result, replied, window, cx);
                });
            });
        })
        .detach();
    }

    fn private_page(
        &mut self,
        session: &Arc<NativeSession>,
        result: Read,
        replied: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.private.loading = false;
        if std::mem::take(&mut self.private.stale) {
            cx.later(0, |this, cx| this.reload(cx));
        }
        let Ok((opened, view)) = result else {
            self.close_private(cx);
            self.private.note = Some("crypto.failed");
            return;
        };
        if opened.is_some() {
            self.private.access = opened;
        }
        let Some(access) = self.private.access.as_ref().map(|held| held.0.clone()) else { return };
        if access.check().is_err() {
            return self.close_private(cx);
        }
        if !std::mem::replace(&mut self.private.restored, true) {
            let rid = self.rid.clone();
            self.composer.update(cx, |composer, cx| {
                composer.bind_private(access, &view.draft, window, cx);
                composer.load_native_commands(session, &rid, cx);
                composer.focus(window, cx);
            });
        }
        if replied {
            self.composer.update(cx, |composer, cx| composer.refresh_private_reply(view.selected_quote, cx));
        }
        let rooted =
            view.messages.iter().any(|message| message.row.id == self.root_id && message.row.thread_id.is_none());
        self.private.note = (!rooted).then_some("crypto.thread_root_missing");
        self.private.meta = view
            .messages
            .iter()
            .filter(|message| message.delivery != Delivery::Journaled)
            .map(|message| (message.row.id.clone(), message.operation.clone()))
            .collect();
        let rows = rv_core::timeline::group(view.messages.into_iter().map(|message| message.row).collect());
        let version = version(session);
        self.list.update(cx, |list, cx| list.set_ordered_rows(rows, version, cx));
        self.writable = view.can_send && !view.catching_up && session.room_send_permitted(&self.rid);
        cx.notify();
    }

    fn private_action<F>(&mut self, action: impl FnOnce(Access) -> F, cx: &mut Context<Self>)
    where
        F: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let Some(access) = self.private_access() else { return };
        let generation = self.private.generation;
        cx.work(action(access), move |this, result, cx| {
            if this.private.generation != generation || !this.private_current() {
                return;
            }
            if result.is_err() {
                this.refused(t("crypto.failed"), cx);
            }
            this.reload(cx);
        });
    }

    fn refused(&self, text: &'static str, cx: &mut Context<Self>) {
        let _ = self.page.update(cx, |page, cx| page.toast(text, cx));
    }

    pub(crate) fn send_private(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(access) = self.private_access().filter(|_| self.writable) else {
            self.composer.update(cx, |composer, cx| composer.set_text(&text, window, cx));
            return;
        };
        let selected = self.composer.read(cx).private_reply();
        let generation = self.private.generation;
        let sending = send(access, text.clone(), Some(self.root_id.clone()), selected.clone());
        cx.work_in(window, sending, move |this, result, window, cx| {
            if this.private.generation != generation || !this.private_current() {
                return;
            }
            this.composer.update(cx, |composer, cx| {
                if result.is_err() {
                    composer.put_back(&text, window, cx);
                } else if composer.private_reply() == selected {
                    composer.clear_reply(cx);
                }
            });
            if result.is_err() {
                this.refused(t("crypto.failed"), cx);
            }
            this.reload(cx);
        });
    }

    fn quote_private(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(access) = self.private_access() else { return };
        let (id, generation) = (id.to_owned(), self.private.generation);
        cx.work_in(window, async move { access.select_quote(id).await }, move |this, preview, window, cx| {
            if this.private.generation != generation || !this.private_current() {
                return;
            }
            match preview {
                Ok(preview) => {
                    this.composer.update(cx, |composer, cx| composer.set_private_reply(preview, window, cx));
                }
                Err(_) => this.refused(t("quote.unavailable"), cx),
            }
        });
    }

    fn retry_private(&mut self, id: &str, cancel: bool, cx: &mut Context<Self>) {
        let operation = self.private.meta.iter().find(|(row, _)| row == id).map(|(_, operation)| operation.clone());
        if let Some(operation) = operation {
            self.private_action(move |access| settle(access, operation, cancel), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn message(id: &str, operation: &str, position: Option<&str>) -> (MessageRow, Meta) {
        let row = MessageRow { id: id.to_owned(), ..Default::default() };
        let meta = Meta { id: id.to_owned(), operation: operation.to_owned(), position: position.map(str::to_owned) };
        (row, meta)
    }

    #[test]
    fn an_older_page_comes_before_the_kept_one_without_doubles() {
        let older = vec![message("a", "1", Some("1")), message("b", "2", Some("2"))];
        let kept = vec![message("b", "2", Some("2")), message("pending", "1", None), message("c", "3", Some("3"))];
        let ids: Vec<_> = merge_older(older, kept).into_iter().map(|(row, _)| row.id).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn the_next_page_starts_at_the_lowest_position_by_number() {
        let meta = [message("a", "1", Some("10")), message("b", "2", Some("9")), message("c", "3", None)];
        let state = State { meta: meta.into_iter().map(|(_, meta)| meta).collect(), ..Default::default() };
        assert_eq!(state.before().as_deref(), Some("9"));
        assert_eq!(State::default().before(), None);
    }
}
