//! What can be done with a message or a room of a Vibez server.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::store::{MessageRow, RoomRow};
use rv_desktop::i18n::t;

use crate::admin::ReportTarget;
use crate::chat::ChatPage;
use crate::chat_native::supports;
use crate::chat_rows::text_menu;
use crate::reactions::{Quick, React};
use crate::rows::RowEvent;
use crate::ui::{self, MenuItem, Tasks};
use crate::{details, reminders, translation};

type Closed = Rc<dyn Fn(&mut Window, &mut App)>;

/// A menu already open, whose last rows wait for what the server allows.
#[derive(Default)]
struct Menu {
    quick: Option<Quick>,
    items: Vec<MenuItem>,
}

/// What a row of the menu does with the page.
fn act(
    page: &WeakEntity<ChatPage>,
    run: impl Fn(&mut ChatPage, &mut Window, &mut Context<ChatPage>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let page = page.clone();
    move |window, cx| {
        let _ = page.update(cx, |page, cx| run(page, window, cx));
    }
}

fn copy(text: String) -> impl Fn(&mut Window, &mut App) + 'static {
    move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
}

fn confirm_delete(run: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    ui::confirm(t("actions.delete_title"), t("actions.delete_body"), t("actions.delete"), true, run, window, cx);
}

impl ChatPage {
    pub fn native_row_event(&mut self, event: &RowEvent, in_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let private = self.in_private_room();
        match event {
            RowEvent::Profile(username) => self.show_profile(username, false, window, cx),
            RowEvent::VoiceCall { ring } => {
                if let Some(rid) = self.current_rid() {
                    self.join_voice(&rid, *ring, window, cx);
                }
            }
            RowEvent::OpenThread(_) if in_thread => {}
            RowEvent::OpenThread(root) => self.open_native_thread(root, window, cx),
            RowEvent::React { id, shortcode, add } if private => {
                self.crypto_react(id.clone(), shortcode.clone(), *add, in_thread, window, cx);
            }
            RowEvent::React { id, shortcode, add } => self.native_react(id, shortcode, *add, cx),
            RowEvent::CancelEdit => {
                self.native.edit = None;
                self.cancel_edit(in_thread, window, cx);
            }
            RowEvent::SaveEdit if private => {
                if let Some((edit, text)) = self.finish_native_edit(in_thread, window, cx) {
                    self.crypto_amend(edit.id, Some(text), in_thread, window, cx);
                }
            }
            RowEvent::SaveEdit => self.save_native_edit(in_thread, window, cx),
            RowEvent::Retry(id) if private => self.crypto_retry(id, false, in_thread, window, cx),
            RowEvent::Retry(id) => self.retry(id, window, cx),
            RowEvent::Menu { row, at, link } => {
                if text_menu(*at, self.selection_text(cx), link.clone(), window, cx) {
                    return;
                }
                if private {
                    self.private_menu(row, *at, in_thread, window, cx);
                } else {
                    self.ordinary_menu(row, *at, in_thread, window, cx);
                }
            }
            _ => {}
        }
    }

    fn private_menu(
        &mut self,
        row: &MessageRow,
        at: Point<Pixels>,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.native_session() else { return };
        let page = cx.weak_entity();
        let id = row.id.clone();
        let mut items =
            vec![MenuItem::new(IconName::Copy, t("actions.copy"), copy(row.text.clone().unwrap_or_default()))];
        if row.outbox_status.is_some() {
            for (icon, key, cancel) in
                [(IconName::RotateCcw, "native.retry", false), (IconName::X, "native.abandon", true)]
            {
                let id = id.clone();
                items.push(MenuItem::new(
                    icon,
                    t(key),
                    act(&page, move |page, window, cx| page.crypto_retry(&id, cancel, in_thread, window, cx)),
                ));
            }
            return ui::menu(at, items, window, cx);
        }
        items.push(MenuItem::new(IconName::Reply, t("actions.reply"), {
            let id = id.clone();
            act(&page, move |page, window, cx| page.quote_private(&id, in_thread, window, cx))
        }));
        items.push(MenuItem::new(IconName::Quote, t("quote.elsewhere"), {
            let (rid, id) = (row.rid.clone(), id.clone());
            act(&page, move |page, window, cx| page.quote_elsewhere(&rid, &id, window, cx))
        }));
        if !in_thread && row.thread_id.is_none() {
            let id = id.clone();
            items.push(MenuItem::new(
                IconName::MessageSquare,
                t("actions.reply_thread"),
                act(&page, move |page, window, cx| page.open_native_thread(&id, window, cx)),
            ));
        }
        if session.info.user_id == row.author_id {
            let edited = row.clone();
            items.push(MenuItem::new(
                IconName::Pencil,
                t("actions.edit"),
                act(&page, move |page, window, cx| page.start_crypto_edit(&edited, in_thread, window, cx)),
            ));
            let (weak, id) = (page.clone(), id.clone());
            items.push(
                MenuItem::new(IconName::Trash, t("actions.delete"), move |window, cx| {
                    let id = id.clone();
                    let delete = act(&weak, move |page, window, cx| {
                        page.crypto_amend(id.clone(), None, in_thread, window, cx);
                    });
                    confirm_delete(delete, window, cx);
                })
                .danger(),
            );
        }
        let mine = rv_core::actions::reactions(row.reactions.as_deref(), &session.info.username);
        let mine: Vec<_> = mine.into_iter().filter(|r| r.mine).map(|r| r.shortcode).collect();
        let react: React = Rc::new(move |code, add, window, cx| {
            let _ = page.update(cx, |page, cx| {
                page.crypto_react(id.clone(), format!(":{code}:"), add, in_thread, window, cx);
            });
        });
        // A private conversation reacts with standard emoji only.
        let quick = Quick::new(Chat::Native(session), &mine, &[], react);
        let menu = Rc::new(RefCell::new(Menu { quick: Some(quick), items }));
        show(at, menu, None, window, cx);
    }

    fn ordinary_menu(
        &mut self,
        row: &MessageRow,
        at: Point<Pixels>,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.native_session() else { return };
        let page = cx.weak_entity();
        let mut items =
            vec![MenuItem::new(IconName::Copy, t("actions.copy"), copy(row.text.clone().unwrap_or_default()))];
        let sent = row.outbox_status.is_none();
        if sent
            && let Some(link) =
                rv_core::links::native_permalink(&session.info, &row.rid, Some(&row.id), row.thread_id.as_deref())
        {
            items.push(MenuItem::new(IconName::Link, t("actions.copy_link"), copy(link)));
        }
        if reminders::offered(row) {
            if matches!(session.store.room_encrypted(&row.rid), Ok(false)) {
                items.extend(translation::menu(&session.info, row, cx));
            }
            let page = page.clone();
            let say = Rc::new(move |words: String, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.toast(words, cx));
            });
            let draft = reminders::Draft::of(row, &self.current_name());
            items.push(reminders::menu_item(at, &session.info, draft, say));
        }
        if row.outbox_status.as_deref() == Some("failed") {
            let id = row.id.clone();
            items.push(MenuItem::new(
                IconName::RotateCcw,
                t("native.retry"),
                act(&page, move |page, window, cx| page.retry(&id, window, cx)),
            ));
            let id = row.id.clone();
            items.push(MenuItem::new(
                IconName::X,
                t("native.abandon"),
                act(&page, move |page, _, cx| {
                    if let Some(session) = page.native_session()
                        && let Err(error) = session.store.abandon(&id)
                    {
                        page.toast(error.to_string(), cx);
                    }
                }),
            ));
        }
        let menu = Rc::new(RefCell::new(Menu { quick: None, items }));
        let open = Rc::new(Cell::new(true));
        show(at, menu.clone(), Some(open.clone()), window, cx);
        if !sent {
            return;
        }
        let (asked, id, row) = (session.clone(), row.id.clone(), row.clone());
        cx.work_in(window, async move { asked.message_action_context(&id).await }, move |this, context, window, cx| {
            if !open.get() || !this.shows_native_room(&session, &row.rid) {
                return;
            }
            let Ok((message, rights)) = context else { return };
            allowed(&session, &row, &message, &rights, in_thread, &mut menu.borrow_mut(), cx);
            ui::refresh_popup(window, cx);
        });
    }

    /// A right click on a room: its star, on the servers that keep one.
    pub fn native_room_menu(&mut self, room: &RoomRow, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.native_session() {
            details::native_favorites::menu(session, &room.rid, at, window, cx);
        }
    }
}

/// The rows the server's answer adds.
fn allowed(
    session: &Arc<NativeSession>,
    row: &MessageRow,
    message: &rv_protocol::Message,
    rights: &rv_protocol::parity::MessagePermissions,
    in_thread: bool,
    menu: &mut Menu,
    cx: &mut Context<ChatPage>,
) {
    let page = cx.weak_entity();
    let live = !message.deleted && message.system.is_none();
    let items = &mut menu.items;
    if live && supports(session, "quotes") {
        let replied = row.clone();
        items.push(MenuItem::new(
            IconName::Reply,
            t("actions.reply"),
            act(&page, move |page, window, cx| page.start_reply(&replied, in_thread, window, cx)),
        ));
        let (rid, id) = (row.rid.clone(), message.id.clone());
        items.push(MenuItem::new(
            IconName::Quote,
            t("quote.elsewhere"),
            act(&page, move |page, window, cx| page.quote_elsewhere(&rid, &id, window, cx)),
        ));
    }
    if !in_thread
        && live
        && message.reply_to.is_none()
        && session.can_send_to_room(&row.rid)
        && supports(session, "threads")
    {
        let root = message.id.clone();
        items.push(MenuItem::new(
            IconName::MessageSquare,
            t("actions.reply_thread"),
            act(&page, move |page, window, cx| page.open_native_thread(&root, window, cx)),
        ));
    }
    let starred = message.personal_star.as_ref().is_some_and(|star| star.present);
    let pin = if message.pinned { (IconName::PinOff, "actions.unpin") } else { (IconName::Pin, "actions.pin") };
    let star = if starred { (IconName::StarOff, "actions.unstar") } else { (IconName::Star, "actions.star") };
    for ((icon, key), feature, star, present, allowed) in
        [(pin, "pins", false, !message.pinned, rights.pin), (star, "stars", true, !starred, rights.star)]
    {
        if !allowed || !supports(session, feature) {
            continue;
        }
        let (session, rid, id) = (session.clone(), row.rid.clone(), row.id.clone());
        items.push(MenuItem::new(
            icon,
            t(key),
            act(&page, move |_, _, cx| {
                let (asked, expected) = (session.clone(), session.clone());
                let (rid, id) = (rid.clone(), id.clone());
                cx.work(async move { asked.set_mark(&rid, &id, present, star).await }, move |this, result, cx| {
                    if let Err(error) = result
                        && this.shows_native(&expected)
                    {
                        this.native_error(&error, cx);
                    }
                });
            }),
        ));
    }
    if rights.edit {
        let (session, row) = (session.clone(), row.clone());
        let (revision, text) = (rights.revision.clone(), message.text.clone());
        items.push(MenuItem::new(
            IconName::Pencil,
            t("actions.edit"),
            act(&page, move |page, window, cx| {
                page.edit_native_row(&session, &row, revision.clone(), text.clone(), in_thread, window, cx);
            }),
        ));
    }
    if rights.delete {
        let (session, page, rid, id) = (session.clone(), page.clone(), row.rid.clone(), row.id.clone());
        let revision = rights.revision.clone();
        items.push(
            MenuItem::new(IconName::Trash, t("actions.delete"), move |window, cx| {
                let (session, rid, id) = (session.clone(), rid.clone(), id.clone());
                let revision = revision.clone();
                let delete = act(&page, move |_, _, cx| {
                    let (asked, expected) = (session.clone(), session.clone());
                    let (rid, id, revision) = (rid.clone(), id.clone(), revision.clone());
                    cx.work(async move { asked.delete(&rid, &id, &revision).await }, move |this, result, cx| {
                        if let Err(error) = result
                            && this.shows_native(&expected)
                        {
                            this.native_error(&error, cx);
                        }
                    });
                });
                confirm_delete(delete, window, cx);
            })
            .danger(),
        );
    }
    if live && message.author.id != session.info.user_id && session.reports_supported() {
        let id = message.id.clone();
        items.push(
            MenuItem::new(
                IconName::Flag,
                t("report.action"),
                act(&page, move |page, window, cx| page.report(ReportTarget::Message(id.clone()), window, cx)),
            )
            .danger(),
        );
    }
    if rights.react && supports(session, "reactions") {
        let mine = message.reactions.iter().filter(|r| r.users.iter().any(|user| user.id == session.info.user_id));
        let mine: Vec<_> = mine.map(|reaction| reaction.emoji.clone()).collect();
        let id = row.id.clone();
        let react: React = Rc::new(move |code, add, _, cx| {
            let _ = page.update(cx, |page, cx| page.native_react(&id, &format!(":{code}:"), add, cx));
        });
        menu.quick = Some(Quick::new(Chat::Native(session.clone()), &mine, &session.custom_emoji_names(), react));
    }
}

fn show(at: Point<Pixels>, menu: Rc<RefCell<Menu>>, open: Option<Rc<Cell<bool>>>, window: &mut Window, cx: &mut App) {
    let draw = move |window: &mut Window, cx: &mut App| {
        let menu = menu.borrow();
        div()
            .flex()
            .flex_col()
            .children(menu.quick.as_ref().map(|quick| quick.row(window, cx)))
            .child(ui::menu_rows(&menu.items))
            .into_any_element()
    };
    let closed: Option<Closed> = match open {
        Some(open) => Some(Rc::new(move |_, _| open.set(false))),
        None => None,
    };
    ui::popup_closing(at, Anchor::TopLeft, draw, closed, window, cx);
}
