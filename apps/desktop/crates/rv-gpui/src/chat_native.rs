//! The page on a Vibez account.

use std::sync::{Arc, Weak};

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::profiles::UpdateProfile;
use rv_core::native::store::{ProfileOperation, QuoteSelection};
use rv_core::session::Connection;
use rv_core::store::{MessageRow, RoomRow};
use rv_core::sync::HISTORY_PAGE;
use rv_desktop::i18n::{t, tf};
use rv_desktop::on_tokio;

use crate::chat::{ChatPage, OpenRoom, PageEvent, Stage};
use crate::composer::Composer;
use crate::native_conversation;
use crate::native_quote_cards::{QuoteCards, membership};
use crate::thread::ThreadPage;
use crate::ui::{self, Tasks};

/// How long a message stays on screen before it counts as read.
const READ_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

/// The message being edited: its revision, and the text it had.
pub struct Edit {
    pub id: String,
    pub revision: String,
    pub initial: String,
}

#[derive(Default)]
pub struct State {
    /// A room asked for before the server listed it, and the navigation that asked.
    pending_room: Option<(String, Weak<NativeSession>, u64)>,
    pub(crate) edit: Option<Edit>,
    /// My membership of the open room as it was opened: another one is
    /// another room, whose messages may not be mine to see.
    pub(crate) membership: Option<(String, Option<String>)>,
    /// Where I had read up to as the room opened.
    unread_after: Option<String>,
    read_pending: bool,
    read_last: Option<String>,
    cards: Option<Entity<QuoteCards>>,
}

impl State {
    pub fn forget_pending(&mut self) {
        self.pending_room = None;
    }

    fn forget_room(&mut self) {
        self.edit = None;
        self.membership = None;
        self.unread_after = None;
        self.forget_read();
    }

    fn forget_read(&mut self) {
        self.read_pending = false;
        self.read_last = None;
    }
}

pub fn native_error_key(code: &str) -> &'static str {
    match code {
        "server_identity_changed" => "native.identity_changed",
        "session_rejected" => "login.expired",
        "offline" => "native.offline",
        "revision_conflict" => "native.message_changed",
        "message_action_pending" => "native.action_pending",
        "user_not_found" => "native.user_missing",
        "room_rate_limited" => "native.room_rate_limited",
        "member_rate_limited" => "native.member_rate_limited",
        "membership_limit" => "native.membership_limit",
        "member_membership_limit" => "native.member_membership_limit",
        "bot_encrypted_room" | "crypto_bot_member" => rv_core::native::bots::error_key(code, 409),
        _ => "native.error",
    }
}

pub fn supports(session: &NativeSession, feature: &str) -> bool {
    session.supported_features().iter().any(|known| known == feature)
}

pub async fn set_presence(
    session: &Arc<NativeSession>,
    status: &'static str,
) -> Result<String, rv_core::native::Error> {
    let invalid = |_| rv_core::native::Error::Protocol("invalid_presence");
    let own = session.own_profile().await?;
    let changed = session
        .change_profile(ProfileOperation::Profile {
            input: UpdateProfile {
                operation_id: rv_core::native::room_operation_id(),
                expected_revision: own.profile.revision,
                username: own.profile.user.username,
                display_name: own.profile.user.display_name,
                bio: own.profile.bio,
                status: serde_json::from_value(serde_json::json!(status)).map_err(invalid)?,
                status_text: own.profile.status_text,
            },
        })
        .await?;
    let status = serde_json::to_value(changed.profile.status).map_err(invalid)?;
    Ok(status.as_str().unwrap_or_default().to_owned())
}

/// A message to answer and what it says, both read at the same revision.
pub(crate) fn quote_source(
    session: &NativeSession,
    room: &str,
    id: &str,
) -> Option<(QuoteSelection, rv_core::native::store::MessageRow)> {
    let selected = session.store.quote_selection(room, id).ok()?;
    let rows = session.store.selected_messages(&[id.to_owned()]).ok()?;
    let source = rows.into_iter().find(|row| row.id == id)?;
    (session.store.quote_selection(room, id).ok()? == selected).then_some((selected, source))
}

impl ChatPage {
    pub fn native_error(&self, error: &rv_core::native::Error, cx: &mut App) {
        self.toast(t(native_error_key(error.code())), cx);
    }

    /// Whether `rid` is still the open room of this very session.
    pub(crate) fn shows_native_room(&self, session: &Arc<NativeSession>, rid: &str) -> bool {
        self.shows_native(session) && self.current_rid().as_deref() == Some(rid)
    }

    pub(crate) fn in_private_room(&self) -> bool {
        self.current.as_ref().is_some_and(|open| open.encrypted)
    }

    pub fn native_rooms(&self) -> Vec<RoomRow> {
        self.native_session().and_then(|session| session.room_rows().ok()).unwrap_or_default()
    }

    pub fn native_opened(&mut self, session: Arc<NativeSession>, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list.clone();
        self.native.cards = Some(cx.new(|cx| QuoteCards::new(&list, window, cx)));
        self.follow_voice(&session, window, cx);
    }

    pub fn reset_native(&mut self, cx: &mut Context<Self>) {
        self.native = Default::default();
        self.composer.update(cx, |composer, cx| composer.unbind_native(cx));
    }

    /// Who may write is told by the room's row and its private view.
    pub fn native_writable(&self) -> bool {
        true
    }

    pub fn native_search_available(&self) -> bool {
        self.native_session().is_some_and(|session| supports(&session, "search"))
    }

    /// The session changed something (its store or its live state): the page
    /// is read again. The window calls it, a burst folded into one.
    pub fn on_native_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        let status = session.status();
        let changed = self.connection != status.connection;
        self.set_connection(status.connection, cx);
        self.load_rooms(false, cx);
        self.refresh_own_presence(cx);
        let cursor = session.store.cursor().ok().flatten();
        self.thread_inbox.update(cx, |inbox, cx| inbox.on_sync(cursor, cx));
        self.refresh_voice(window, cx);
        self.composer.update(cx, |composer, cx| composer.refresh_offers(cx));
        if let Some(composer) = self.thread.as_ref().map(|thread| thread.read(cx).composer.clone()) {
            composer.update(cx, |composer, cx| composer.refresh_offers(cx));
        }
        if let Some(rid) = self.current_rid() {
            self.on_typing(&rid, cx);
            if session.store.room_access(&rid).ok().flatten().is_none() && supports(&session, "room_info") {
                let session = session.clone();
                ui::fire(async move { session.refresh_room_access(&rid).await });
            }
        }
        let moved = self.native.membership.as_ref().is_some_and(|(rid, before)| membership(&session, rid) != *before);
        let gone = self.current_rid().is_some_and(|rid| !self.has_room(&rid));
        if moved || gone {
            self.invalidate_native_room(window, cx);
        } else {
            self.reload_messages(cx);
            self.schedule_native_read(window, cx);
            if (changed || self.in_private_room()) && status.connection == Connection::Online && self.current.is_some()
            {
                self.native_history(false, cx).detach();
            }
        }
        if changed && let Some(error) = status.error {
            self.toast(t(native_error_key(&error)), cx);
        }
        self.finish_native_navigation(window, cx);
    }

    /// Live traffic in rooms that are not on screen: their rows in the list,
    /// nothing else (`ChatEvent::Rooms`).
    pub fn on_native_rooms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        self.load_rooms(false, cx);
        let cursor = session.store.cursor().ok().flatten();
        self.thread_inbox.update(cx, |inbox, cx| inbox.on_sync(cursor, cx));
        self.finish_native_navigation(window, cx);
    }

    /// A room just created or joined opens once the server's sync lists it:
    /// its receipt alone does not make me a member.
    fn finish_native_navigation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((rid, expected, navigation)) = &self.native.pending_room else { return };
        let valid = self.navigation_generation == *navigation
            && expected.upgrade().is_some_and(|session| !session.is_closed() && self.shows_native(&session));
        if !valid {
            self.native.pending_room = None;
        } else if self.has_room(rid) {
            let rid = rid.clone();
            self.native.pending_room = None;
            self.open_native_room(&rid, window, cx);
        }
    }

    /// The open room is no longer the one opened: nothing of it stays on screen.
    pub(crate) fn invalidate_native_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_native_crypto(cx);
        self.native.forget_room();
        self.read_generation += 1;
        self.current = None;
        self.thread = None;
        self.typing = None;
        self.callable = false;
        self.loading = false;
        self.composer.update(cx, |composer, cx| composer.wipe_native(window, cx));
        self.list.update(cx, |list, cx| list.clear(cx));
        self.hide_notes(cx);
        self.stage = Stage::Empty;
        self.content_shown = false;
        cx.emit(PageEvent::RoomChanged(None));
        cx.notify();
    }

    pub fn open_native_room(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        let Some(room) = self.rooms.iter().find(|room| room.rid == rid).cloned() else {
            self.native.pending_room = Some((rid.to_owned(), Arc::downgrade(&session), self.navigation_generation));
            return;
        };
        self.native.pending_room = None;
        if self.current_rid().as_deref() == Some(rid) {
            self.stage = Stage::Room;
            self.content_shown = true;
            self.inbox_shown = false;
            cx.notify();
            return;
        }
        self.close_native_crypto(cx);
        self.read_generation += 1;
        self.native.forget_room();
        let state = session.store.read_state(rid).ok().flatten();
        self.native.unread_after = state.as_ref().map(|state| state.root_position.clone());
        self.native.membership = Some((rid.to_owned(), state.and_then(|state| state.membership_version)));
        self.set_loading(false, cx);
        self.enter_room(&room, window, cx);
        self.composer.update(cx, |composer, cx| {
            if room.encrypted {
                composer.wipe_native(window, cx);
            } else {
                composer.load_native_commands(&session, rid, cx);
            }
        });
        let (access, asked) = (session.clone(), rid.to_owned());
        ui::fire(async move { access.refresh_room_access(&asked).await });
        self.cover_room(false, cx);
        self.reload_messages(cx);
        self.composer.update(cx, |composer, cx| composer.focus(window, cx));
        self.native_history(false, cx).detach();
    }

    /// Tells the room's quotes whether a thread stands over them.
    fn cover_room(&self, covered: bool, cx: &mut Context<Self>) {
        if let Some(cards) = &self.native.cards {
            cards.update(cx, |cards, cx| cards.set_covered(covered, cx));
        }
    }

    pub(crate) fn close_room_quotes(&self, cx: &mut Context<Self>) {
        if let Some(cards) = &self.native.cards {
            cards.update(cx, |cards, _| cards.close());
        }
    }

    pub(crate) fn native_thread_closed(&mut self, cx: &mut Context<Self>) {
        self.read_generation += 1;
        self.native.forget_read();
        self.cover_room(false, cx);
    }

    /// The end of the open room, or of its thread, is under the user's eyes.
    fn watching_native_end(&self, root: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = self.thread.as_ref().map(|thread| thread.read(cx).root_id.clone());
        shown.as_deref() == root
            && window.is_window_active()
            && self.shows_room()
            && self.stage == Stage::Room
            && self.list_of(root.is_some(), cx).read(cx).is_pinned()
    }

    /// The message on screen now is read in a moment, once no dialog covers it.
    /// What arrives meanwhile neither postpones that nor is read in its place.
    pub fn schedule_native_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        if !supports(&session, "read_markers") || self.native.read_pending {
            return;
        }
        let Some((rid, Some(membership))) = self.native.membership.clone() else { return };
        let root = self.thread.as_ref().map(|thread| thread.read(cx).root_id.clone());
        let same = |thread: &Entity<ThreadPage>| thread.read(cx).membership.as_ref() == Some(&membership);
        if !self.thread.as_ref().is_none_or(same) || !self.watching_native_end(root.as_deref(), window, cx) {
            return;
        }
        let Some(message) = self.list_of(root.is_some(), cx).read(cx).visible_confirmed_id() else { return };
        if self.native.read_last.as_ref() == Some(&message) {
            return;
        }
        self.native.read_pending = true;
        let generation = self.read_generation;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(READ_AFTER).await;
                if !cx.update(|window, cx| window.has_active_dialog(cx)).unwrap_or(false) {
                    break;
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if this.read_generation != generation {
                    return;
                }
                this.native.read_pending = false;
                if session.is_closed() || !this.watching_native_end(root.as_deref(), window, cx) {
                    return;
                }
                let read = match &root {
                    Some(root) => session.mark_observed_thread_read(root, &message, &membership),
                    None => session.mark_observed_read_from_membership(&rid, &message, &membership),
                };
                if read.is_ok() {
                    this.native.read_last = Some(message);
                    this.schedule_native_read(window, cx);
                }
            });
        })
        .detach();
    }

    pub fn open_native_thread(&mut self, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(rid)) = (self.native_session(), self.current_rid()) else { return };
        if !supports(&session, "threads") || self.thread.as_ref().is_some_and(|thread| thread.read(cx).root_id == root)
        {
            return;
        }
        self.read_generation += 1;
        self.native.forget_read();
        let thread = self.show_thread(&rid, root, false, window, cx);
        self.cover_room(true, cx);
        if thread.read(cx).is_private() {
            return;
        }
        let root = root.to_owned();
        cx.work(async move { session.load_thread(&rid, &root).await }, move |this, loaded, cx| {
            if this.thread.as_ref() != Some(&thread) {
                return;
            }
            if let Err(error) = loaded {
                this.native_error(&error, cx);
            }
            thread.update(cx, |thread, cx| thread.reload(cx));
        });
    }

    /// The next page of older (or newer) messages; whether there was one.
    pub fn native_history(&mut self, older: bool, cx: &mut Context<Self>) -> Task<bool> {
        if self.in_private_room() {
            return self.crypto_history(older, cx);
        }
        let (Some(session), Some(rid)) = (self.native_session(), self.current_rid()) else {
            return Task::ready(false);
        };
        if self.loading || (older && !self.has_older) || session.status().connection != Connection::Online {
            return Task::ready(false);
        }
        self.set_loading(true, cx);
        cx.spawn(async move |this, cx| {
            let (asked, room) = (session.clone(), rid.clone());
            let result = on_tokio(async move { asked.history(&room, older).await }).await;
            this.update(cx, |this, cx| {
                if !this.shows_native_room(&session, &rid) {
                    return false;
                }
                this.set_loading(false, cx);
                match result {
                    Ok(more) => {
                        this.has_older = more;
                        if older {
                            this.limit += HISTORY_PAGE;
                        }
                        this.reload_messages(cx);
                        true
                    }
                    Err(error) => {
                        this.native_error(&error, cx);
                        false
                    }
                }
            })
            .unwrap_or(false)
        })
    }

    pub fn reload_native_messages(&mut self, session: &Arc<NativeSession>, open: &OpenRoom, cx: &mut Context<Self>) {
        if open.encrypted {
            // The room may have been encrypted while it was open.
            self.close_room_quotes(cx);
            self.show_private_rows(session, cx);
        } else {
            self.composer.update(cx, |composer, cx| composer.validate_native_reply(&session.store, cx));
            let unread = self.native.unread_after.clone().filter(|_| supports(session, "read_markers"));
            let limit = usize::try_from(self.limit).unwrap_or_default();
            if let Some(cards) = &self.native.cards {
                cards.update(cx, |cards, cx| cards.show(session, &open.rid, None, limit, unread, cx));
            }
        }
        if let Some(thread) = self.thread.clone() {
            thread.update(cx, |thread, cx| thread.reload(cx));
        }
    }

    /// A slash command typed in a Vibez room or thread. A server command runs
    /// here, a refusal putting the text back; a text command (`/shrug`) comes
    /// back written, to go out the way the composer sends, encrypted or not.
    /// None when nothing is left to send.
    fn native_command(
        &mut self,
        composer: &Entity<Composer>,
        rid: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let Some(session) = self.native_session() else { return Some(text.to_owned()) };
        let Some((name, params)) = rv_core::commands::split(text) else { return Some(text.to_owned()) };
        // A quote leads the message: what follows is text, as on Rocket.Chat.
        let is_text = {
            let composer = composer.read(cx);
            !composer.knows_command(name) || composer.native_reply().is_some() || composer.private_reply().is_some()
        };
        if is_text {
            return Some(text.to_owned());
        }
        match rv_core::commands::text(name, params) {
            Some(rv_core::commands::Run::Message(message)) => return Some(message),
            Some(rv_core::commands::Run::Done) => return None,
            None => {}
        }
        let place = composer.read(cx).place(cx);
        let (composer, rid, draft, text) = (composer.downgrade(), rid.to_owned(), text.to_owned(), text.to_owned());
        cx.work_in(window, async move { session.run_command(&rid, &text).await }, move |this, result, window, cx| {
            let refusal = match result {
                Some(Ok(_)) => return,
                Some(Err(error)) => {
                    rv_core::commands::error_key(error.code()).unwrap_or(native_error_key(error.code()))
                }
                None => "native.error",
            };
            this.toast(tf("command.failed", &[("error", t(refusal))]), cx);
            let _ = composer.update(cx, |composer, cx| {
                if composer.place(cx) == place {
                    composer.put_back(&draft, window, cx);
                }
            });
        });
        None
    }

    pub fn send_native(&mut self, open: &OpenRoom, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.native_session() else { return };
        let composer = self.composer.clone();
        let Some(text) = self.native_command(&composer, &open.rid, text, window, cx) else { return };
        if open.encrypted {
            return self.send_native_crypto(text, window, cx);
        }
        if composer.update(cx, |composer, cx| composer.send_private_reference(&text, window, cx)) {
            return;
        }
        let Some((rid, membership)) = self.native.membership.clone().filter(|(rid, _)| *rid == open.rid) else {
            return;
        };
        let quotes: Vec<_> = composer.read(cx).native_reply().into_iter().collect();
        match session.send_quotes_from_membership(&rid, &text, membership.as_deref(), &quotes) {
            Ok(_) => composer.update(cx, |composer, cx| composer.clear_reply(cx)),
            Err(error) => {
                if error.code() == "delivery_revalidate" {
                    self.invalidate_native_room(window, cx);
                } else {
                    composer.update(cx, |composer, cx| composer.set_text(&text, window, cx));
                }
                self.native_error(&error, cx);
            }
        }
    }

    pub fn send_native_in_thread(
        &mut self,
        thread: &Entity<ThreadPage>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.native_session() else { return };
        let (composer, rid, root, membership, private) = {
            let page = thread.read(cx);
            let ids = (page.rid.clone(), page.root_id.clone(), page.membership.clone());
            (page.composer.clone(), ids.0, ids.1, ids.2, page.is_private())
        };
        let Some(text) = self.native_command(&composer, &rid, text, window, cx) else { return };
        if private {
            return thread.update(cx, |thread, cx| thread.send_private(text, window, cx));
        }
        if composer.update(cx, |composer, cx| composer.send_private_reference(&text, window, cx)) {
            return;
        }
        let quotes: Vec<_> = composer.read(cx).native_reply().into_iter().collect();
        match session.send_reply_from_membership(&rid, &root, &text, membership.as_deref(), &quotes) {
            Ok(_) => composer.update(cx, |composer, cx| composer.clear_reply(cx)),
            Err(error) => {
                composer.update(cx, |composer, cx| composer.set_text(&text, window, cx));
                self.native_error(&error, cx);
            }
        }
    }

    /// Someone to invite to the open room, or a new conversation: a person's,
    /// by username, or a new room.
    pub fn native_conversation(&mut self, invite: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.native_session() {
            native_conversation::open(session, self.current_rid().filter(|_| invite), invite, window, cx);
        }
    }

    pub(crate) fn native_react(&mut self, id: &str, emoji: &str, present: bool, cx: &mut Context<Self>) {
        let (Some(session), Some(rid)) = (self.native_session(), self.current_rid()) else { return };
        if present {
            crate::reactions::record(&session.info.base_url, &session.info.user_id, emoji);
        }
        let (id, emoji, expected) = (id.to_owned(), emoji.to_owned(), session.clone());
        cx.work(async move { session.react(&rid, &id, &emoji, present).await }, move |this, result, cx| {
            if let Err(error) = result
                && this.shows_native(&expected)
            {
                this.native_error(&error, cx);
            }
        });
    }

    /// Edits my message in place, if the server still allows it.
    pub fn start_native_edit(
        &mut self,
        row: &MessageRow,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.in_private_room() {
            return self.start_crypto_edit(row, in_thread, window, cx);
        }
        let Some(session) = self.native_session() else { return };
        let (row, expected, id) = (row.clone(), session.clone(), row.id.clone());
        cx.work_in(
            window,
            async move { session.message_action_context(&id).await },
            move |this, context, window, cx| {
                if !this.shows_native_room(&expected, &row.rid) {
                    return;
                }
                match context {
                    Ok((message, rights)) if rights.edit => {
                        this.edit_native_row(&expected, &row, rights.revision, message.text, in_thread, window, cx);
                    }
                    Ok(_) => this.toast(t("edit.too_late"), cx),
                    Err(error) => this.native_error(&error, cx),
                }
            },
        );
    }

    /// Opens the editor on a message, with an edit the server refused earlier if any.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn edit_native_row(
        &mut self,
        session: &NativeSession,
        row: &MessageRow,
        revision: String,
        initial: String,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = session.store.command_draft(&row.id).ok().flatten().unwrap_or_else(|| initial.clone());
        self.native.edit = Some(Edit { id: row.id.clone(), revision, initial });
        self.list_of(in_thread, cx).update(cx, |list, cx| list.start_edit(row, &text, window, cx));
    }

    /// The edit under way ends: what it was and the text typed, when something changed.
    pub(crate) fn finish_native_edit(
        &mut self,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Edit, String)> {
        let edit = self.native.edit.take()?;
        let (edited, text) = self.list_of(in_thread, cx).update(cx, |list, cx| list.stop_edit(cx))?;
        self.composer_of(in_thread, cx).update(cx, |composer, cx| composer.focus(window, cx));
        (edited == edit.id && !text.trim().is_empty() && text != edit.initial).then_some((edit, text))
    }

    pub(crate) fn save_native_edit(&mut self, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((edit, text)) = self.finish_native_edit(in_thread, window, cx) else { return };
        let (Some(session), Some(rid)) = (self.native_session(), self.current_rid()) else { return };
        let (expected, room) = (session.clone(), rid.clone());
        let (id, revision, typed) = (edit.id.clone(), edit.revision.clone(), text.clone());
        cx.work_in(
            window,
            async move { session.edit(&rid, &id, &revision, &typed).await },
            move |this, result, window, cx| {
                let Err(error) = result else { return };
                if !this.shows_native_room(&expected, &room) {
                    return;
                }
                this.native_error(&error, cx);
                let list = this.list_of(in_thread, cx);
                let row = list.read(cx).row(&edit.id).filter(|_| list.read(cx).editing().is_none());
                if let Some(row) = row {
                    this.native.edit = Some(edit);
                    list.update(cx, |list, cx| list.start_edit(&row, &text, window, cx));
                }
            },
        );
    }

    /// Answers a message: its reference travels with the next one sent.
    pub fn start_native_reply(
        &mut self,
        row: &MessageRow,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.in_private_room() {
            return self.quote_private(&row.id, in_thread, window, cx);
        }
        let Some(session) = self.native_session() else { return };
        match quote_source(&session, &row.rid, &row.id) {
            Some((selection, source)) => self.composer_of(in_thread, cx).update(cx, |composer, cx| {
                composer.set_native_reply(&source.author, &source.text, selection, window, cx);
            }),
            None => self.toast(t("quote.unavailable"), cx),
        }
    }
}

impl ThreadPage {
    pub fn is_private(&self) -> bool {
        self.private.is_private()
    }

    /// Reads which room this thread is in, and binds its composer.
    pub(crate) fn open_native(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.chat.native().cloned() else { return };
        self.membership = membership(&session, &self.rid);
        self.private.window = Some(window.window_handle());
        let list = self.list.clone();
        let cards = cx.new(|cx| QuoteCards::new(&list, window, cx));
        if matches!(session.store.room_encrypted(&self.rid), Ok(false)) {
            self.private.open_ordinary(cards);
            let rid = self.rid.clone();
            self.composer.update(cx, |composer, cx| composer.load_native_commands(&session, &rid, cx));
        } else {
            self.writable = false;
            self.open_private(cx);
        }
    }

    pub fn reload_native(&mut self, session: &Arc<NativeSession>, cx: &mut Context<Self>) {
        if self.is_private() {
            return self.reload_private(cx);
        }
        let Some(cards) = self.private.cards().cloned() else { return };
        let current = membership(session, &self.rid);
        let ordinary = matches!(session.store.room_encrypted(&self.rid), Ok(false));
        if current != self.membership || current.is_none() || session.is_closed() || !ordinary {
            cards.update(cx, |cards, _| cards.close());
            self.list.update(cx, |list, cx| list.clear(cx));
            self.writable = false;
            self.following = None;
            self.wipe_composer(cx);
            return;
        }
        self.following =
            session.thread_follow_available().then(|| session.thread_following(&self.root_id).unwrap_or(false));
        self.composer.update(cx, |composer, cx| composer.validate_native_reply(&session.store, cx));
        self.writable = session.can_send_to_room(&self.rid)
            && session.store.thread_writable(&self.rid, &self.root_id).unwrap_or(false);
        cards.update(cx, |cards, cx| cards.show(session, &self.rid, Some(&self.root_id), 200, None, cx));
    }

    /// Empties the composer, from a place that has no window.
    pub(crate) fn wipe_composer(&self, cx: &mut Context<Self>) {
        let composer = self.composer.clone();
        composer.update(cx, |composer, cx| composer.unbind_native(cx));
        let Some(window) = self.private.window else { return };
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                composer.update(cx, |composer, cx| composer.wipe_native(window, cx));
            });
        });
    }
}
