//! A WhatsApp account in the page: its conversations in the room list, its
//! chats in the timeline and composer. What WhatsApp lacks here (threads,
//! pins, room settings) stays hidden.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::session::Connection;
use rv_core::store::{MessageRow, RoomRow};
use rv_core::whatsapp::{Person, REPLY_LINK, reaction_glyph};
use rv_core::whatsapp_session::{WaSession, WaTarget};
use rv_desktop::i18n::{t, tf};

use crate::chat::ChatPage;
use crate::chat_rows::text_menu;
use crate::emoji_picker::{self, Pick};
use crate::native_call::{Call, Opening};
use crate::rows::RowEvent;
use crate::style::{self, fs, readable};
use crate::translation;
use crate::ui::{self, MenuItem, Pressable, Tasks};

/// WhatsApp's own windows: recipients ignore later edits and revocations.
const EDIT_WINDOW_MS: i64 = 15 * 60 * 1000;
const DELETE_WINDOW_MS: i64 = 48 * 60 * 60 * 1000;
/// How many people a group call rings at most.
const INVITED: usize = 31;
/// Longer than a typing nobody ended is shown.
const TYPING_FADED: Duration = Duration::from_secs(13);

#[derive(Default)]
pub struct State {
    /// The helper's photo table the rows were drawn with, and how many came before it.
    photos: Option<Arc<BTreeMap<String, Arc<[u8]>>>>,
    photo_version: u64,
    /// The refusal last told, told once.
    error: Option<String>,
    /// The open chat's message is leaving: its composer waits.
    pub(crate) sending: bool,
    typing: Option<Task<()>>,
    /// The members of a group are being asked for its call.
    asking: bool,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What may still be done to one of my messages of that age: edit it, delete it for everyone.
fn still(age_ms: i64) -> (bool, bool) {
    (age_ms < EDIT_WINDOW_MS, age_ms < DELETE_WINDOW_MS)
}

impl ChatPage {
    fn shows_whatsapp(&self, session: &Arc<WaSession>) -> bool {
        self.whatsapp_session().is_some_and(|now| Arc::ptr_eq(&now, session))
    }

    pub fn whatsapp_connection(&self) -> Connection {
        self.whatsapp_session().map_or(Connection::Offline, |session| session.connection())
    }

    pub fn whatsapp_room_menu(
        &mut self,
        room: &RoomRow,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.whatsapp_session() else { return };
        let (rid, favorite, editable) = (room.rid.clone(), room.favorite, session.favorites_editable());
        let label = match (editable, favorite) {
            (false, _) => "wa.favorites_wait",
            (true, true) => "rooms.favorite_remove",
            (true, false) => "rooms.favorite_add",
        };
        let toggle = cx.listener(move |_, (): &(), _, cx| {
            let (session, rid) = (session.clone(), rid.clone());
            cx.work(async move { session.set_favorite(rid, !favorite).await }, |this, done, cx| {
                if done.is_err() {
                    this.toast(t("rooms.failed"), cx);
                }
            });
        });
        let item = MenuItem::new(IconName::Star, t(label), move |window, cx| toggle(&(), window, cx));
        ui::menu(at, vec![item.disabled(!editable)], window, cx);
    }

    /// The header's call button: one person at once, a group after its people
    /// are chosen.
    pub fn whatsapp_call(
        &mut self,
        session: Arc<WaSession>,
        rid: &str,
        room: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !rid.ends_with("@g.us") {
            return self.start_whatsapp_call(session, WaTarget::Outgoing(rid.to_owned()), room, cx);
        }
        if std::mem::replace(&mut self.whatsapp.asking, true) {
            return;
        }
        let (account, chat) = (session.clone(), rid.to_owned());
        let (rid, room) = (rid.to_owned(), room.to_owned());
        cx.work_in(window, async move { account.call_members(chat).await }, move |this, people, window, cx| {
            this.whatsapp.asking = false;
            if !this.shows_whatsapp(&session) || this.current_rid().as_ref() != Some(&rid) {
                return;
            }
            let Ok(people) = people else { return this.toast(t("call.failed"), cx) };
            let page = cx.weak_entity();
            let call = Rc::new(move |members: Vec<String>, cx: &mut App| {
                let _ = page.update(cx, |page, cx| {
                    if page.shows_whatsapp(&session) && page.current_rid().as_ref() == Some(&rid) {
                        let target = WaTarget::Group { chat: rid.clone(), members };
                        page.start_whatsapp_call(session.clone(), target, &room, cx);
                    }
                });
            });
            let invite = cx.new(|_| Invite { people, chosen: Vec::new(), call });
            ui::dialog(t("wa.video_group"), 420., invite, window, cx);
        });
    }

    fn start_whatsapp_call(&self, session: Arc<WaSession>, target: WaTarget, room: &str, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        let failed = move |cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.toast(t("call.failed"), cx));
        };
        Opening::new(Call::WhatsApp(session, target), room, failed).open(cx);
    }

    pub fn whatsapp_opened(&mut self, session: &Arc<WaSession>, window: &mut Window, _: &mut Context<Self>) {
        self.whatsapp.photos = Some(session.snapshot().avatars);
        self.whatsapp_presence(window);
    }

    pub fn reload_whatsapp_messages(&mut self, session: &Arc<WaSession>, rid: &str, cx: &mut Context<Self>) {
        let version = self.whatsapp.photo_version.to_string();
        self.list.update(cx, |list, cx| list.set_ordered_rows(session.timeline(rid), version, cx));
    }

    pub fn open_whatsapp_room(&mut self, rid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.whatsapp_session() else { return };
        let Some(room) = self.rooms.iter().find(|room| room.rid == rid).cloned() else { return };
        if !self.enter_room(&room, window, cx) {
            return;
        }
        self.callable = rv_core::voice::available();
        self.has_older = false;
        self.set_loading(false, cx);
        self.whatsapp.sending = session.sending(rid);
        self.reload_messages(cx);
        self.composer.update(cx, |composer, cx| composer.focus(window, cx));
        self.schedule_whatsapp_read(window, cx);
    }

    /// The open chat is read while it is on screen in the focused window.
    pub fn schedule_whatsapp_read(&mut self, window: &mut Window, _: &mut Context<Self>) {
        let (Some(session), Some(rid)) = (self.whatsapp_session(), self.current_rid()) else { return };
        if window.is_window_active() && self.shows_room() {
            session.mark_read(&rid);
        }
    }

    pub fn send_whatsapp(&mut self, submitted: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(rid)) = (self.whatsapp_session(), self.current_rid()) else { return };
        let (reply, text) = rv_core::whatsapp::split_reply(submitted);
        if text.trim().is_empty() {
            return;
        }
        session.set_typing(&rid, false);
        if session.send(&rid, &text, reply).is_ok() {
            session.set_draft(&rid, "");
            self.whatsapp_sending(true, window, cx);
        } else {
            self.composer.update(cx, |composer, cx| composer.set_text(&text, window, cx));
            self.toast(t("wa.send_failed"), cx);
        }
    }

    /// One message leaves at a time: the composer waits, and takes the
    /// focus back unless something else has it by then.
    fn whatsapp_sending(&mut self, sending: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.whatsapp.sending, sending) == sending {
            return;
        }
        if sending {
            window.blur(cx);
        } else if window.focused(cx).is_none() {
            self.composer.update(cx, |composer, cx| composer.focus(window, cx));
        }
        cx.notify();
    }

    pub fn whatsapp_row_event(&mut self, event: &RowEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.whatsapp_session() else { return };
        let result = match event {
            RowEvent::React { id, shortcode, add } => {
                session.react(id, if *add { reaction_glyph(shortcode) } else { String::new() })
            }
            RowEvent::Menu { row, at, link } => {
                if !text_menu(*at, self.selection_text(cx), link.clone(), window, cx) {
                    self.whatsapp_menu(&session, row, *at, window, cx);
                }
                Ok(())
            }
            RowEvent::SaveEdit => match self.list.update(cx, |list, cx| list.stop_edit(cx)) {
                Some((id, text)) if !text.trim().is_empty() => {
                    self.composer.update(cx, |composer, cx| composer.focus(window, cx));
                    session.edit(&id, text.trim().to_owned())
                }
                _ => Ok(()),
            },
            RowEvent::CancelEdit => {
                self.cancel_edit(false, window, cx);
                Ok(())
            }
            // An unconfirmed send is never sent again from here: it may have arrived.
            RowEvent::Retry(_) => {
                self.toast(t("wa.send_uncertain"), cx);
                Ok(())
            }
            _ => Ok(()),
        };
        if result.is_err() {
            self.toast(t("wa.action_failed"), cx);
        }
    }

    /// My last message, edited in place while WhatsApp still allows it.
    pub fn edit_last_whatsapp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.whatsapp_session() else { return };
        let Some(row) = self.list.read(cx).last_mine() else { return };
        let editable = session
            .snapshot()
            .messages
            .get(&row.id)
            .is_some_and(|m| m.status.is_empty() && !m.deleted && still(now_ms() - m.ts).0);
        if editable {
            self.start_edit(&row, false, window, cx);
        } else {
            self.toast(t("wa.edit_expired"), cx);
        }
    }

    /// The actions of a WhatsApp message: quick reactions, reply, copy, and on
    /// my own messages edit (15 minutes) and delete for everyone (48 hours).
    fn whatsapp_menu(
        &mut self,
        session: &Arc<WaSession>,
        row: &MessageRow,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = session.snapshot();
        let Some(message) = snapshot.messages.get(&row.id).cloned() else { return };
        if message.deleted {
            return;
        }
        let connected = snapshot.state == "connected";
        let mut items = Vec::new();
        if message.status.is_empty() && connected {
            let (page, id, text) = (cx.weak_entity(), message.id.clone(), message.text.clone());
            let author = row.author.clone().unwrap_or_default();
            items.push(MenuItem::new(IconName::Reply, t("actions.reply"), move |window, cx| {
                let preview: String = text.chars().take(120).collect();
                let link = format!("{REPLY_LINK}{id}");
                let _ = page.update(cx, |page, cx| {
                    page.composer.update(cx, |composer, cx| composer.set_reply(&author, &preview, link, window, cx));
                });
            }));
        }
        items.extend(translation::menu(&session.info, row, cx));
        let text = message.text.clone();
        items.push(MenuItem::new(IconName::Copy, t("actions.copy"), move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }));
        let (edit, delete) = still(now_ms() - message.ts);
        let settled = message.mine && message.status.is_empty() && connected;
        if settled && edit {
            let (page, row) = (cx.weak_entity(), row.clone());
            items.push(MenuItem::new(IconName::Pencil, t("actions.edit"), move |window, cx| {
                let _ = page.update(cx, |page, cx| page.start_edit(&row, false, window, cx));
            }));
        }
        if settled && delete {
            let (page, id) = (cx.weak_entity(), message.id.clone());
            let delete = MenuItem::new(IconName::Trash, t("actions.delete"), move |window, cx| {
                confirm_delete(page.clone(), id.clone(), window, cx);
            });
            items.push(delete.danger());
        }
        let taken = snapshot.reactions.get(&message.id).and_then(|by| by.get("me")).cloned();
        let (session, page, id) = (session.clone(), cx.weak_entity(), message.id);
        let react: React = Rc::new(move |glyph, window, cx| {
            ui::close_popup(window, cx);
            if session.react(&id, glyph).is_err() {
                let _ = page.update(cx, |page, cx| page.toast(t("wa.action_failed"), cx));
            }
        });
        let menu = move |_: &mut Window, _: &mut App| {
            div()
                .min_w(px(220.))
                .when(connected, |menu| menu.child(quick_reactions(at, taken.as_deref(), &react)))
                .child(ui::menu_rows(&items))
                .into_any_element()
        };
        ui::popup(at, Anchor::TopLeft, menu, window, cx);
    }

    /// The account changed (the window folds bursts): read the page again.
    pub fn on_whatsapp_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.whatsapp_session() else { return };
        let snapshot = session.snapshot();
        self.set_connection(session.connection(), cx);
        if !self.whatsapp.photos.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, &snapshot.avatars)) {
            self.whatsapp.photos = Some(snapshot.avatars.clone());
            self.whatsapp.photo_version += 1;
        }
        self.load_rooms(false, cx);
        self.reload_messages(cx);
        for (chat, text) in session.returned_drafts() {
            if self.current_rid().as_deref() == Some(chat.as_str()) {
                self.composer.update(cx, |composer, cx| {
                    if composer.text(cx).trim().is_empty() {
                        composer.set_text(&text, window, cx);
                    }
                });
            } else if session.draft(&chat).trim().is_empty() {
                session.set_draft(&chat, &text);
            }
            self.toast(t("wa.send_failed"), cx);
        }
        if session.take_uncertain() > 0 {
            self.toast(t("wa.send_uncertain"), cx);
        }
        let refusal = snapshot.error.clone().filter(|_| session.connection() == Connection::Online);
        let told = ["action_failed", "edit_expired", "delete_expired", "logout_failed"];
        match refusal {
            None => self.whatsapp.error = None,
            Some(code) if told.contains(&code.as_str()) && self.whatsapp.error.as_ref() != Some(&code) => {
                self.toast(t(&format!("wa.{code}")), cx);
                self.whatsapp.error = Some(code);
            }
            Some(_) => {}
        }
        let sending = self.current_rid().is_some_and(|rid| session.sending(&rid));
        self.whatsapp_sending(sending, window, cx);
        self.schedule_whatsapp_read(window, cx);
        self.whatsapp_presence(window);
        if let Some(rid) = self.current_rid() {
            self.on_typing(&rid, cx);
            // A typing WhatsApp never ends by itself fades: look again then.
            self.whatsapp.typing = (!session.typing(&rid).is_empty()).then(|| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(TYPING_FADED).await;
                    let _ = this.update(cx, |this, cx| this.on_typing(&rid, cx));
                })
            });
        }
    }

    /// Online while this account is in front in the focused window.
    pub fn whatsapp_presence(&self, window: &Window) {
        if let Some(session) = self.whatsapp_session() {
            session.set_available(window.is_window_active());
        }
    }
}

/// Reacts with a glyph, or takes mine back when empty.
type React = Rc<dyn Fn(String, &mut Window, &mut App)>;

fn quick_reactions(at: Point<Pixels>, taken: Option<&str>, react: &React) -> Div {
    let any = react.clone();
    let more = ui::icon_button("quick-more", IconName::Plus, t("actions.react_more")).size(px(34.)).on_click(
        move |_, window, cx| {
            ui::close_popup(window, cx);
            let react = any.clone();
            let picked = move |chosen: Pick, window: &mut Window, cx: &mut App| {
                if let Pick::Standard(_, glyph) = chosen {
                    react(glyph.to_owned(), window, cx);
                }
            };
            emoji_picker::open(at, Anchor::TopLeft, None, Vec::new(), true, None, picked, window, cx);
        },
    );
    let buttons =
        div().flex().justify_between().px(px(6.)).pt(px(6.)).children(rv_core::actions::QUICK_REACTIONS.map(|code| {
            let glyph = reaction_glyph(code);
            let on = taken == Some(glyph.as_str());
            let (react, sent) = (react.clone(), if on { String::new() } else { glyph.clone() });
            div()
                .id(code)
                .pressable(Role::Button)
                .aria_label(glyph.clone())
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(fs(18.))
                .cursor_pointer()
                .when(on, |button| button.bg(style::alpha(style::CYAN, 0.35)))
                .hover(|button| button.bg(rgb(style::BORDER)))
                .child(readable(glyph))
                .on_click(move |_, window, cx| react(sent.clone(), window, cx))
        }));
    buttons.child(more)
}

fn confirm_delete(page: WeakEntity<ChatPage>, id: String, window: &mut Window, cx: &mut App) {
    let delete = move |_: &mut Window, cx: &mut App| {
        let _ = page.update(cx, |page, cx| {
            if page.whatsapp_session().is_some_and(|session| session.delete(&id).is_err()) {
                page.toast(t("wa.action_failed"), cx);
            }
        });
    };
    ui::confirm(t("wa.delete_title"), t("wa.delete_body"), t("actions.delete"), true, delete, window, cx);
}

type CallMembers = Rc<dyn Fn(Vec<String>, &mut App)>;

/// Who a group's call rings: everyone, when they are few enough, or those checked.
struct Invite {
    people: Vec<Person>,
    chosen: Vec<String>,
    call: CallMembers,
}

impl Invite {
    fn toggle(&mut self, jid: &str, on: bool) {
        self.chosen.retain(|chosen| chosen != jid);
        if on && self.chosen.len() < INVITED {
            self.chosen.push(jid.to_owned());
        }
    }

    /// Those who would ring; None when some must be chosen first.
    fn ringing(&self) -> Option<Vec<String>> {
        match self.chosen.is_empty() {
            false => Some(self.chosen.clone()),
            true if self.people.len() <= INVITED => Some(self.people.iter().map(|p| p.jid.clone()).collect()),
            true => None,
        }
    }

    fn label(&self) -> String {
        if self.chosen.is_empty() && self.people.len() <= INVITED {
            return t("wa.call_group").to_owned();
        }
        tf("wa.call_selected", &[("n", &self.chosen.len().to_string())])
    }
}

impl Render for Invite {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let people = self.people.iter().enumerate().map(|(at, person)| {
            let on = self.chosen.contains(&person.jid);
            let name = if person.name.is_empty() { &person.jid } else { &person.name };
            let jid = person.jid.clone();
            Checkbox::new(("invitee", at))
                .label(name.clone())
                .checked(on)
                .disabled(!on && self.chosen.len() >= INVITED)
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    this.toggle(&jid, *on);
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .min_h_0()
            .child(div().text_size(fs(14.)).text_color(rgb(style::MUTED)).child(readable(t("wa.choose_call"))))
            .child(
                div()
                    .id("invitees")
                    .min_h(px(100.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(people.collect::<Vec<_>>()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("cancel")
                            .label(t("actions.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("call").primary().label(self.label()).disabled(self.ringing().is_none()).on_click(
                            cx.listener(|this, _, window, cx| {
                                let Some(members) = this.ringing() else { return };
                                window.close_dialog(cx);
                                (this.call.clone())(members, cx);
                            }),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn invite(people: usize) -> Invite {
        let people = (0..people).map(|n| Person { jid: format!("{n}@s.whatsapp.net"), name: String::new() }).collect();
        Invite { people, chosen: Vec::new(), call: Rc::new(|_, _| {}) }
    }

    #[test]
    fn a_small_group_rings_whole_and_a_large_one_waits_for_a_choice() {
        assert_eq!(invite(31).ringing().map(|all| all.len()), Some(31));
        assert_eq!(invite(32).ringing(), None);
        let mut some = invite(40);
        some.toggle("3@s.whatsapp.net", true);
        assert_eq!(some.ringing(), Some(vec!["3@s.whatsapp.net".to_owned()]));
        some.toggle("3@s.whatsapp.net", false);
        assert_eq!(some.ringing(), None);
    }

    #[test]
    fn no_more_than_a_call_takes_can_be_chosen() {
        let mut all = invite(40);
        (0..40).for_each(|n| all.toggle(&format!("{n}@s.whatsapp.net"), true));
        assert_eq!(all.chosen.len(), INVITED);
    }

    #[test]
    fn edits_end_before_deletions() {
        assert_eq!(still(60_000), (true, true));
        assert_eq!(still(EDIT_WINDOW_MS), (false, true));
        assert_eq!(still(DELETE_WINDOW_MS), (false, false));
    }
}
