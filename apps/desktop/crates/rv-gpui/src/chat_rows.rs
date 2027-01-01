//! What the messages ask of the page: Rocket.Chat, Mattermost, Slack and
//! Teams. Vibez and WhatsApp answer in `chat_native.rs` and `chat_whatsapp.rs`.

use gpui_kit::*;
use rv_core::actions::Action;
use rv_core::provider::Chat;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;

use crate::actions_menu::{self, RoomContext};
use crate::admin::ReportTarget;
use crate::attach;
use crate::chat::ChatPage;
use crate::rows::{MenuReply, PressDone, RowEvent};
use crate::ui::{self, MenuItem, Tasks};
use crate::{call_window, links};

/// A right click on selected text or a link: Copy, Open link, Copy link.
/// False when it stood on neither.
pub fn text_menu(
    at: Point<Pixels>,
    selection: Option<String>,
    link: Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    use gpui_kit::assets::IconName;
    let copy = |text: String| {
        move |_: &mut Window, cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
    };
    let mut items = Vec::new();
    if let Some(text) = selection {
        items.push(MenuItem::new(IconName::Copy, t("actions.copy"), copy(text)));
    }
    if let Some(uri) = link.filter(|uri| !uri.starts_with("rv-")) {
        let target = uri.clone();
        items.push(MenuItem::new(IconName::ExternalLink, t("text.open_link"), move |window, cx| {
            links::open(&target, window, cx);
        }));
        items.push(MenuItem::new(IconName::Link, t("text.copy_link"), copy(uri)));
    }
    let any = !items.is_empty();
    ui::menu(at, items, window, cx);
    any
}

impl ChatPage {
    pub fn row_event(&mut self, event: &RowEvent, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, RowEvent::OpenThread(_)) {
            self.user_navigation(cx);
        }
        let session = match &self.chat {
            Some(Chat::Native(_)) => return self.native_row_event(event, in_thread, window, cx),
            Some(Chat::WhatsApp(_)) => return self.whatsapp_row_event(event, window, cx),
            Some(Chat::Legacy(session)) => session.clone(),
            None => return,
        };
        match event {
            RowEvent::Retry(id) => self.retry(id, window, cx),
            RowEvent::React { id, shortcode, add } => {
                if *add {
                    crate::reactions::record(&session.info.base_url, &session.info.user_id, shortcode);
                }
                let (id, shortcode, add) = (id.clone(), shortcode.clone(), *add);
                cx.work(async move { session.react(&id, &shortcode, add).await }, |this, done, cx| {
                    if done.is_err() {
                        this.toast(t("actions.refused"), cx);
                    }
                });
            }
            RowEvent::CancelEdit => self.cancel_edit(in_thread, window, cx),
            RowEvent::SaveEdit => {
                let list = self.list_of(in_thread, cx);
                let before = {
                    let list = list.read(cx);
                    list.editing().and_then(|id| list.row(&id)).map(|row| self.edit_text(&row))
                };
                let Some((id, text)) = list.update(cx, |list, cx| list.stop_edit(cx)) else { return };
                self.composer_of(in_thread, cx).update(cx, |composer, cx| composer.focus(window, cx));
                let Some(rid) = self.current_rid() else { return };
                if text.trim().is_empty() || Some(&text) == before.as_ref() {
                    return;
                }
                cx.work(async move { session.edit(&rid, &id, &text).await }, |this, done, cx| {
                    if done.is_err() {
                        this.toast(t("actions.refused"), cx);
                    }
                });
            }
            RowEvent::JumpTo(id) => {
                let list = self.list_of(true, cx);
                if in_thread && list.read(cx).row(id).is_some() {
                    list.update(cx, |list, cx| list.reveal(id, cx));
                } else {
                    self.jump_to(id, cx);
                }
            }
            RowEvent::OpenThread(_) if in_thread => {
                self.composer_of(true, cx).update(cx, |composer, cx| composer.focus(window, cx));
            }
            RowEvent::OpenThread(root) => self.open_thread(root, window, cx),
            RowEvent::OpenDiscussion(drid) => self.open_discussion(drid, window, cx),
            RowEvent::CardAction { post, action, selected, done } => match self.current_rid() {
                Some(rid) => {
                    self.press_card_action(&rid, post, action.clone(), selected.clone(), done.clone(), window, cx)
                }
                None => done(false, cx),
            },
            RowEvent::CardMenuOptions { source, term, reply } => {
                if let Some(rid) = self.current_rid() {
                    self.card_menu_options(&rid, source.clone(), term, reply.clone(), cx);
                }
            }
            RowEvent::Profile(username) => self.show_profile(username, false, window, cx),
            // Vibez call rows only.
            RowEvent::VoiceCall { .. } => {}
            RowEvent::JoinCall(call_id) => {
                let (room, call_id) = (self.current_name(), call_id.clone());
                if session.info.teams.is_some()
                    && let Some(rid) = self.current_rid()
                {
                    return crate::native_call::Opening::teams(
                        rv_core::teams_call::WindowCall::card(session, rid, call_id),
                        &room,
                    )
                    .open(cx);
                }
                cx.work_in(window, async move { session.join_call(&call_id).await }, move |this, url, window, cx| {
                    match url {
                        Ok(url) => this.open_call(&url, &room, window, cx),
                        Err(_) => this.toast(t("call.failed"), cx),
                    }
                });
            }
            RowEvent::CallInfo(call_id) => {
                let call_id = call_id.clone();
                cx.work_in(
                    window,
                    async move { session.call_link(&call_id).await },
                    |this, link, window, cx| match link {
                        Ok(link) => call_window::info(&link, window, cx),
                        Err(_) => this.toast(t("call.failed"), cx),
                    },
                );
            }
            RowEvent::Menu { row, at, link } => {
                if text_menu(*at, self.selection_text(cx), link.clone(), window, cx) {
                    return;
                }
                let Some(room) = self.room_context(in_thread) else { return };
                actions_menu::open(self, (**row).clone(), *at, room, window, cx);
            }
        }
    }

    pub fn cancel_edit(&mut self, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.list_of(in_thread, cx).update(cx, |list, cx| list.stop_edit(cx));
        self.composer_of(in_thread, cx).update(cx, |composer, cx| composer.focus(window, cx));
    }

    pub fn room_context(&self, in_thread: bool) -> Option<RoomContext> {
        self.current.as_ref().map(|open| RoomContext {
            rid: open.rid.clone(),
            name: open.name.clone(),
            read_only: open.locked(),
            encrypted: open.encrypted,
            in_thread,
        })
    }

    /// Turns the message's row into an editor.
    pub fn start_edit(&mut self, row: &MessageRow, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.edit_text(row);
        self.list_of(in_thread, cx).update(cx, |list, cx| list.start_edit(row, &text, window, cx));
    }

    /// Up in an empty composer: my last message, edited in place if the server still allows it.
    pub fn edit_last(&mut self, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let session = match self.chat.clone() {
            Some(Chat::WhatsApp(_)) => return self.edit_last_whatsapp(window, cx),
            Some(Chat::Native(_)) => {
                if let Some(row) = self.list_of(in_thread, cx).read(cx).last_mine() {
                    self.start_native_edit(&row, in_thread, window, cx);
                }
                return;
            }
            Some(Chat::Legacy(session)) => session,
            None => return,
        };
        let Some(room) = self.room_context(in_thread) else { return };
        let Some(row) = self.list_of(in_thread, cx).read(cx).last_mine() else { return };
        let asked = row.clone();
        cx.work_in(
            window,
            async move { actions_menu::allowed(&session, &asked, &room).await },
            move |this, allowed, window, cx| {
                if allowed.contains(&Action::Edit) {
                    this.start_edit(&row, in_thread, window, cx);
                } else {
                    this.toast(t("edit.too_late"), cx);
                }
            },
        );
    }

    /// Quoting needs the permalink the server recognises, built on `Site_Url`.
    pub fn start_reply(&mut self, row: &MessageRow, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.native_session().is_some() {
            return self.start_native_reply(row, in_thread, window, cx);
        }
        let (Some(session), Some(open)) = (self.session(), self.current.clone()) else { return };
        let composer = self.composer_of(in_thread, cx).downgrade();
        let name = row.author.clone().unwrap_or_default();
        let preview = rv_core::actions::copyable_text(row.text.as_deref()).unwrap_or_default().to_owned();
        let id = row.id.clone();
        cx.work_in(
            window,
            async move { session.permalink(&open.kind, open.slug.as_deref(), &open.rid, &id).await },
            move |_, link, window, cx| {
                let _ = composer.update(cx, |composer, cx| composer.set_reply(&name, &preview, link, window, cx));
            },
        );
    }

    /// A discussion card's Open: its room when listed, else joined first when
    /// it belongs to a public channel; one of a private group says it is for
    /// its members.
    pub fn open_discussion(&mut self, drid: &str, window: &mut Window, cx: &mut Context<Self>) {
        use rv_core::session::DiscussionAccess;
        self.user_navigation(cx);
        if self.has_room(drid) {
            self.open_room(drid, window, cx);
            return;
        }
        let Some(session) = self.session() else { return };
        let (expected, drid) = (session.clone(), drid.to_owned());
        let rid = drid.clone();
        cx.work_in(window, async move { session.open_discussion(&rid).await }, move |this, access, window, cx| {
            if !this.shows_session(&expected) {
                return;
            }
            match access {
                Ok(DiscussionAccess::Listed | DiscussionAccess::Joined) => {
                    this.load_rooms(false, cx);
                    this.open_room(&drid, window, cx);
                }
                Ok(DiscussionAccess::MembersOnly) => this.toast(t("discussion.unavailable"), cx),
                Err(_) => this.toast(t("discussion.open_failed"), cx),
            }
        });
    }

    /// Words for me alone under the open room or its thread: a command's answer or a
    /// Mattermost "visible only to you" post with its cards, whose buttons
    /// press through `post_id`.
    pub fn on_private(
        &mut self,
        rid: &str,
        text: &str,
        attachments: Option<&str>,
        post_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let thread = self.thread.as_ref().filter(|thread| thread.read(cx).rid == rid);
        let composer = match thread {
            Some(thread) => thread.read(cx).composer.clone(),
            None if self.current_rid().as_deref() == Some(rid) => self.composer.clone(),
            None => return,
        };
        composer.update(cx, |composer, cx| composer.show_private(text, attachments, post_id, window, cx));
    }

    /// A card's button or menu choice: the server's answer may be words for me alone or a page to open.
    #[allow(clippy::too_many_arguments)]
    pub fn press_card_action(
        &mut self,
        rid: &str,
        post: &str,
        action: rv_core::content::CardAction,
        selected: Option<String>,
        done: PressDone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else { return done(false, cx) };
        let (rid, post) = (rid.to_owned(), post.to_owned());
        cx.work_in(
            window,
            async move { session.press_card_action(&post, &action, selected.as_deref()).await },
            move |this, answer, window, cx| {
                done(answer.is_ok(), cx);
                match answer {
                    Ok(answer) => {
                        if let Some(note) = answer.note {
                            this.on_private(&rid, &note, None, None, window, cx);
                        }
                        if let Some(url) = answer.open {
                            links::open_uri(&url, cx);
                        }
                    }
                    Err(_) => this.toast(t("mm.action_failed"), cx),
                }
            },
        );
    }

    /// A card menu's people or channels in `rid`.
    pub fn card_menu_options(
        &mut self,
        rid: &str,
        source: rv_core::content::MenuSource,
        term: &str,
        reply: MenuReply,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else { return reply(None, cx) };
        let (rid, term) = (rid.to_owned(), term.to_owned());
        cx.work(async move { session.card_menu_options(&rid, &source, &term).await }, move |_, found, cx| {
            reply(found.ok(), cx);
        });
    }

    pub fn retry(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let session = match self.chat.clone() {
            // An unconfirmed WhatsApp send is never sent again: it may have arrived.
            Some(Chat::WhatsApp(_)) => return self.toast(t("wa.send_uncertain"), cx),
            Some(Chat::Native(session)) => {
                if let Err(error) = session.retry(id) {
                    self.toast(error.to_string(), cx);
                }
                return;
            }
            Some(Chat::Legacy(session)) => session,
            None => return,
        };
        let id = id.to_owned();
        let Some(limit) = session.failed_too_long(&id) else {
            ui::fire(async move { session.retry(&id).await });
            return;
        };
        let page = cx.weak_entity();
        let resend = move |_: &mut Window, cx: &mut App| {
            let (session, id, page) = (session.clone(), id.clone(), page.clone());
            cx.spawn(async move |cx| {
                let dir = attach::scratch_dir();
                let sent = on_tokio(async move { session.resend_as_file(&id, &dir).await }).await;
                if let Err(refusal) = sent {
                    let text = attach::refusal_text(&refusal, rv_core::long_text::FILE_NAME);
                    let _ = page.update(cx, |page, cx| page.toast(text, cx));
                }
            })
            .detach();
        };
        attach::offer_file(limit, resend, window, cx);
    }

    /// The administration of the open account, which members' reports also go through.
    pub fn admin(&self) -> Option<rv_core::admin::Admin> {
        match self.chat.as_ref()? {
            Chat::Native(session) => Some(rv_core::admin::Admin::Native(session.clone())),
            Chat::Legacy(session) => Some(rv_core::admin::Admin::RocketChat(session.clone())),
            Chat::WhatsApp(_) => None,
        }
    }

    /// The server administration of the open account; the caller checked it is an admin.
    pub fn open_admin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(admin) = self.admin() {
            crate::admin::open(admin, window, cx);
        }
    }

    /// Asks a reason and reports a message or an account.
    pub fn report(&mut self, target: ReportTarget, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(admin) = self.admin() {
            crate::admin::report(admin, target, window, cx);
        }
    }
}
