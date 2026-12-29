//! One message row, drawn from a store row, and what its parts share.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use chrono::Local;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::actions::Reaction;
use rv_core::markdown;
use rv_core::provider::Chat;
use rv_core::store::MessageRow;
use rv_core::timeline::is_system;
pub use rv_core::timeline::{Display, group, local};
use rv_desktop::i18n::{self, t, tn};

use crate::assets::icon;
use crate::markdown_view::{self, BODY, Look, Texts};
use crate::message_list::MessageList;
use crate::rich::{self, Body, Rich};
use crate::selection::Selection;
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::ui::tip;
use crate::widgets::{self, TileSize};
use crate::{cards, translation};

/// What a message row asks of the page showing it.
pub enum RowEvent {
    Retry(String),
    /// The actions menu, at a point of the window.
    Menu {
        row: Box<MessageRow>,
        at: Point<Pixels>,
        /// The link right-clicked in the text, if any.
        link: Option<String>,
    },
    JoinCall(String),
    /// A Vibez call row's button: the open room's voice, `ring` to call
    /// the other member of a direct room back.
    VoiceCall {
        ring: bool,
    },
    /// The meeting link of a call, by call id.
    CallInfo(String),
    /// Someone's profile, by username.
    Profile(String),
    React {
        id: String,
        shortcode: String,
        add: bool,
    },
    OpenThread(String),
    JumpTo(String),
    /// A card's button or menu choice (Mattermost), on the post it belongs to.
    CardAction {
        post: String,
        action: rv_core::content::CardAction,
        selected: Option<String>,
        done: PressDone,
    },
    /// A card menu's people or channels for a search term.
    CardMenuOptions {
        source: rv_core::content::MenuSource,
        term: String,
        reply: MenuReply,
    },
    /// A discussion card's Open, by the discussion's rid (Rocket.Chat).
    OpenDiscussion(String),
    /// The in-place editor: Enter saves, Escape gives up.
    SaveEdit,
    CancelEdit,
}

/// Told whether the press reached the server.
pub type PressDone = Rc<dyn Fn(bool, &mut App)>;
/// Told the choices found, `(label, value)`, None when the search failed.
pub type MenuReply = Rc<dyn Fn(Option<Vec<(String, String)>>, &mut App)>;

/// Views a message's cards keep while the message is in the list, though its
/// row leaves the screen: a player, a menu, a form being filled.
#[derive(Default)]
pub struct Kept(RefCell<HashMap<(SharedString, SharedString), AnyEntity>>);

impl Kept {
    /// The view kept under `key` for message `id`, built the first time.
    pub fn get<V: 'static>(
        &self,
        id: &SharedString,
        key: impl Into<SharedString>,
        cx: &mut App,
        build: impl FnOnce(&mut Context<V>) -> V,
    ) -> Entity<V> {
        let key = (id.clone(), key.into());
        let known = self.0.borrow().get(&key).cloned();
        if let Some(view) = known.and_then(|view| view.downcast::<V>().ok()) {
            return view;
        }
        let view = cx.new(build);
        self.0.borrow_mut().insert(key, view.clone().into_any());
        view
    }

    pub fn retain(&self, ids: impl Fn(&str) -> bool) {
        self.0.borrow_mut().retain(|(id, _), _| ids(id));
    }
}

/// Tells the list's page what a row asks.
#[derive(Clone)]
pub struct Emit(pub WeakEntity<MessageList>);

impl Emit {
    pub fn send(&self, event: RowEvent, cx: &mut App) {
        let _ = self.0.update(cx, |_, cx| cx.emit(event));
    }

    /// Something in message `id`'s row changed its height.
    pub fn resized(&self, id: &str, cx: &mut App) {
        let _ = self.0.update(cx, |list, cx| list.refresh(id, cx));
    }
}

/// What every part of a message's row needs.
pub struct RowCx {
    /// The message's id.
    pub id: SharedString,
    /// None once the account signed out.
    pub chat: Option<Chat>,
    /// My user id.
    pub me: String,
    pub emit: Emit,
    pub selection: Rc<Selection>,
    pub kept: Rc<Kept>,
    /// Draws the row's selectable texts.
    pub texts: Texts,
}

/// The message being edited in place.
#[derive(Clone)]
pub struct Editing {
    pub id: String,
    pub text: Entity<TextareaState>,
    /// A Teams post's subject.
    pub subject: Option<Entity<InputState>>,
}

/// What a message says, read once per version of its row.
pub struct Content {
    pub bodies: Vec<Body>,
    /// A Teams channel post, and its subject.
    pub post: bool,
    pub subject: Option<Rc<Rich>>,
    pub call: bool,
    pub cards: cards::Parsed,
    pub reactions: Vec<Reaction>,
}

pub fn short_time(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let t = local(ts);
    match (Local::now().date_naive() - t.date_naive()).num_days() {
        0 => t.format("%H:%M").to_string(),
        days if days < 7 => t.format_localized("%a", i18n::locale()).to_string(),
        _ => t.format("%d/%m/%Y").to_string(),
    }
}

/// A system message reads as a sentence after its author's name.
pub fn system_line(row: &MessageRow) -> String {
    let author = row.author.as_deref().unwrap_or_default();
    match row.system_type.as_deref() {
        Some("e2e") => t("message.encrypted").to_owned(),
        Some(kind) => format!("{author} {}", i18n::system_message(kind, row.text.as_deref().unwrap_or_default())),
        None => String::new(),
    }
}

pub fn day_label(ts: i64) -> String {
    let day = local(ts).date_naive();
    match (Local::now().date_naive() - day).num_days() {
        0 => t("day.today").to_owned(),
        1 => t("day.yesterday").to_owned(),
        _ => local(ts).format_localized("%A %-d %B %Y", i18n::locale()).to_string(),
    }
}

pub fn is_call(row: &MessageRow) -> bool {
    row.system_type
        .as_deref()
        .is_some_and(|kind| kind == "videoconf" || kind == "videoconf-ended" || kind.starts_with("rv-call"))
}

/// Markdown as the account shows it: its mentions named, its emoji known.
pub fn rendered(chat: Option<&Chat>, md: Option<&str>, text: Option<&str>) -> Vec<Body> {
    rich::bodies(&blocks(chat, md, text), &|code| Texts::knows(chat, code))
}

pub fn blocks(chat: Option<&Chat>, md: Option<&str>, text: Option<&str>) -> Vec<markdown::Block> {
    let session = chat.and_then(Chat::legacy);
    let me = session.map(|s| s.info.username.clone()).unwrap_or_default();
    let name = |username: &str| session.and_then(|s| s.mention_name(username));
    markdown::render(md, text, &markdown::Context { me: &me, names: Some(&name) })
}

impl Content {
    pub fn of(row: &MessageRow, chat: Option<&Chat>, me: &str) -> Self {
        let teams = chat.and_then(Chat::legacy).is_some_and(|s| s.info.teams.is_some());
        let call = is_call(row);
        let post = teams && rv_core::teams::translate::is_channel(&row.rid) && row.thread_id.is_none() && !call;
        let parts = row.text.as_deref().filter(|_| post).and_then(rv_core::teams::translate::post_parts);
        let cards = cards::Parsed::of(row, chat);
        let bodies = if call || cards.replaces_text() {
            Vec::new()
        } else if row.system_type.as_deref() == Some("e2e") {
            match &row.text {
                Some(text) => rendered(chat, None, Some(text)),
                None => {
                    let locked = format!("<i>{}</i>", markdown::escape(t("message.encrypted_locked")));
                    rich::bodies(&[markdown::Block::Paragraph(locked)], &|_| false)
                }
            }
        } else if let Some((_, body)) = parts {
            rendered(chat, None, Some(body))
        } else {
            rendered(chat, row.md.as_deref(), row.text.as_deref())
        };
        // Without a session (WhatsApp) my reactions are listed under my id.
        let mine = match chat {
            Some(Chat::Legacy(_) | Chat::Native(_)) => chat.map(|c| c.info().username.clone()).unwrap_or_default(),
            _ => me.to_owned(),
        };
        Content {
            bodies,
            post,
            subject: parts.filter(|(title, _)| !title.is_empty()).map(|(title, _)| Rc::new(Rich::plain(title))),
            call,
            cards,
            reactions: rv_core::actions::reactions(row.reactions.as_deref(), &mine),
        }
    }

    /// Its texts in the order a row draws them.
    pub fn texts(&self) -> Vec<Rc<Rich>> {
        let mut out = self.cards.texts_above();
        out.extend(self.subject.clone());
        out.extend(markdown_view::texts(&self.bodies));
        out.extend(self.cards.texts_below());
        out
    }
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(11.)).text_color(rgb(style::DIM)).child(readable(text.into()))
}

fn day(ts: i64) -> Div {
    let line = || div().flex_1().h(px(1.)).bg(rgb(style::BORDER));
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .mt(px(10.))
        .mb(px(6.))
        .child(line())
        .child(
            div()
                .text_size(fs(11.5))
                .font_weight(style::SEMIBOLD)
                .text_color(rgb(style::MUTED))
                .child(readable(day_label(ts))),
        )
        .child(line())
}

fn new_messages() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .mt(px(8.))
        .mb(px(4.))
        .child(widgets::sparkle(style::PINK))
        .child(
            div()
                .text_size(fs(12.))
                .font_weight(style::BLACK)
                .text_color(rgb(style::PINK))
                .child(readable(t("room.new_messages"))),
        )
        .child(div().flex_1().h(px(1.)).bg(style::alpha(style::PINK, 0.6)))
}

/// Who a message is from, as its header names and pictures them.
fn author_tile(row: &MessageRow, cx_: &RowCx, window: &Window, cx: &mut App) -> AnyElement {
    let author = row.author.clone().unwrap_or_default();
    let Some(chat) = &cx_.chat else {
        return widgets::tile(&author, widgets::initial(&author), TileSize::Message, false, None).into_any_element();
    };
    if let Some(alias) = &row.alias {
        let photo = row
            .alias_avatar
            .as_deref()
            .and_then(|path| crate::media::image(&widgets::provider(chat), path, window, cx));
        return widgets::tile(alias, widgets::initial(alias), TileSize::Message, false, photo).into_any_element();
    }
    let photo = match chat {
        Chat::Legacy(session) => (!author.is_empty())
            .then(|| session.user_avatar(if session.info.teams.is_some() { &row.author_id } else { &author }))
            .and_then(|path| crate::media::image(&widgets::provider(chat), &path, window, cx)),
        Chat::Native(session) => session
            .store
            .profile_identity(&row.author_id)
            .ok()
            .flatten()
            .and_then(|person| person.avatar_file_id)
            .and_then(|id| widgets::native_photo(chat, &id, window, cx)),
        Chat::WhatsApp(session) => {
            let jid = if row.author_id == "me" { &session.info.user_id } else { &row.author_id };
            session.photo(jid).and_then(|bytes| crate::media::of_bytes(&bytes, cx))
        }
    };
    let (emit, name) = (cx_.emit.clone(), author.clone());
    widgets::tile(&author, widgets::initial(&author), TileSize::Message, false, photo)
        .id("author-photo")
        .cursor_pointer()
        .on_click(move |_, _, cx| emit.send(RowEvent::Profile(name.clone()), cx))
        .into_any_element()
}

fn header(row: &MessageRow, cx_: &RowCx) -> Div {
    let author = row.author.clone().unwrap_or_default();
    let session = cx_.chat.as_ref().and_then(Chat::legacy);
    let shown = row
        .alias
        .clone()
        .or_else(|| session.and_then(|s| s.person_label(&row.author_id)))
        .unwrap_or_else(|| author.clone());
    let mine = row.author_id == cx_.me && row.alias.is_none();
    let emit = cx_.emit.clone();
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .child(
            div()
                .id("author")
                .text_size(fs(13.5))
                .line_height(fs(18.))
                .font_weight(style::BLACK)
                .text_color(rgb(if mine { style::PINK } else { style::TITLE }))
                .child(readable(shown.clone()))
                .when(row.alias.is_none(), |name| {
                    name.pressable(Role::Button)
                        .aria_label(shown)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| emit.send(RowEvent::Profile(author.clone()), cx))
                }),
        )
        .when(row.author_bot, |header| header.child(widgets::bot_badge()))
        .child(
            div()
                .text_size(fs(11.))
                .font_weight(style::SEMIBOLD)
                .text_color(rgb(style::FAINT))
                .child(readable(local(row.ts).format("%H:%M").to_string())),
        )
}

fn editor(editing: &Editing, emit: &Emit) -> AnyElement {
    let (escape, cancel, save) = (emit.clone(), emit.clone(), emit.clone());
    let button = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .pressable(Role::Button)
            .aria_label(label)
            .px(px(12.))
            .py(px(3.))
            .rounded_full()
            .text_size(fs(12.5))
            .font_weight(style::BOLD)
            .cursor_pointer()
            .child(readable(label))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .mt(px(2.))
        .on_action(move |_: &gpui_kit::component::input::Escape, _, cx| escape.send(RowEvent::CancelEdit, cx))
        .children(editing.subject.as_ref().map(Input::new))
        .child(
            div()
                .rounded(px(12.))
                .border(px(1.5))
                .border_color(rgb(style::CYAN))
                .bg(rgb(style::CARD))
                .px(px(6.))
                .py(px(4.))
                .child(Textarea::new(&editing.text).appearance(false).text_size(fs(15.)).aria_label(t("actions.edit"))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(note(t("edit.hint")).flex_1())
                .child(
                    button("cancel", t("actions.cancel"))
                        .hover(|b| b.bg(rgb(style::RAISED)))
                        .on_click(move |_, _, cx| cancel.send(RowEvent::CancelEdit, cx)),
                )
                .child(
                    button("save", t("actions.save"))
                        .bg(style::accent_gradient(135.))
                        .text_color(rgb(style::INK))
                        .on_click(move |_, _, cx| save.send(RowEvent::SaveEdit, cx)),
                ),
        )
        .into_any_element()
}

fn reactions(row: &MessageRow, content: &Content, cx_: &RowCx, window: &Window, cx: &mut App) -> AnyElement {
    let chips: Vec<AnyElement> = content
        .reactions
        .iter()
        .enumerate()
        .map(|(at, reaction)| {
            let glyph = markdown_view::emoji(&reaction.shortcode, 17., cx_.chat.as_ref(), window, cx);
            let (shown, chat, me) = (reaction.clone(), cx_.chat.clone(), cx_.me.clone());
            let (emit, id, code, add) = (cx_.emit.clone(), row.id.clone(), reaction.shortcode.clone(), !reaction.mine);
            div()
                .id(("reaction", at))
                .pressable(Role::Button)
                .aria_label(format!("{} {}", reaction.shortcode, reaction.count))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(9.))
                .py(px(2.))
                .rounded_full()
                .border_1()
                .border_color(rgb(if reaction.mine { style::PINK } else { style::BORDER }))
                .bg(if reaction.mine { style::alpha(style::PINK, 0.12) } else { rgb(style::CARD).into() })
                .hover(|chip| chip.bg(rgb(0x403553)))
                .cursor_pointer()
                .text_size(fs(12.5))
                .font_weight(style::BOLD)
                .text_color(rgb(style::TITLE))
                .child(glyph)
                .child(readable(reaction.count.to_string()))
                .tooltip(move |window, cx| {
                    let text = match &chat {
                        Some(Chat::Legacy(session)) => {
                            rv_core::actions::reactors_text(&shown, &session.info.username, session.reactor_names())
                        }
                        Some(Chat::Native(session)) => rv_core::actions::reactors_text(
                            &shown,
                            &session.info.username,
                            rv_core::actions::stored_reactor,
                        ),
                        _ => rv_core::actions::reactors_text(&shown, &me, rv_core::actions::stored_reactor),
                    };
                    gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
                })
                .on_click(move |_, _, cx| {
                    emit.send(RowEvent::React { id: id.clone(), shortcode: code.clone(), add }, cx);
                })
                .into_any_element()
        })
        .collect();
    div().flex().flex_wrap().gap(px(6.)).mt(px(4.)).children(chips).into_any_element()
}

fn footer(row: &MessageRow, post: bool, pending: bool, failed: bool, emit: &Emit) -> Option<AnyElement> {
    let thread = row.thread_count > 0 || (post && !pending && !failed);
    if !(row.edited || pending || failed || thread) {
        return None;
    }
    let count = row.thread_count;
    let words = if count == 0 {
        t("actions.reply_thread").to_owned()
    } else if row.thread_unread > 0 {
        format!("{} · {}", tn("message.replies", count), tn("message.replies_new", row.thread_unread))
    } else {
        tn("message.replies", count)
    };
    let (open, retry, root, id) = (emit.clone(), emit.clone(), row.id.clone(), row.id.clone());
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when(thread, |footer| {
                footer.child(
                    div()
                        .id("thread")
                        .pressable(Role::Button)
                        .aria_label(words.clone())
                        .mt(px(3.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(11.))
                        .py(px(4.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(style::VIOLET))
                        .text_size(fs(12.))
                        .font_weight(style::BOLD)
                        .text_color(rgb(style::VIOLET))
                        .hover(|chip| chip.bg(style::alpha(style::VIOLET, 0.12)))
                        .cursor_pointer()
                        .child(icon(IconName::MessageSquareText).size(px(14.)))
                        .child(readable(words))
                        .on_click(move |_, _, cx| open.send(RowEvent::OpenThread(root.clone()), cx)),
                )
            })
            .when(row.edited, |footer| footer.child(note(t("message.edited"))))
            .when(pending, |footer| footer.child(note(t("message.sending"))))
            .when(failed, |footer| {
                footer.child(
                    div()
                        .id("retry")
                        .pressable(Role::Button)
                        .aria_label(t("message.failed"))
                        .text_size(fs(12.))
                        .font_weight(style::BOLD)
                        .text_color(rgb(style::DANGER))
                        .cursor_pointer()
                        .child(readable(t("message.failed")))
                        .on_click(move |_, _, cx| retry.send(RowEvent::Retry(id.clone()), cx)),
                )
            })
            .into_any_element(),
    )
}

/// One message's row. `revealed` marks the one just jumped to.
pub fn message(
    d: &Display,
    content: &Content,
    editing: Option<&Editing>,
    revealed: bool,
    cx_: &RowCx,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let row = &d.row;
    let outer = div()
        .w_full()
        .px(px(16.))
        .py(px(2.))
        .when(d.show_header, |outer| outer.pt(px(14.)))
        .when(d.show_day, |outer| outer.child(day(row.ts)))
        .when(d.new_marker, |outer| outer.child(new_messages()));

    // A discussion born here: its card, in place of the sentence (Rocket.Chat).
    if row.system_type.as_deref() == Some("discussion-created")
        && cx_.chat.as_ref().is_some_and(|chat| chat.legacy().is_some())
        && let Some(discussion) = row.discussion_id.as_deref()
    {
        let card = cards::discussion(row, discussion, cx_, window, cx);
        return outer.child(div().ml(px(44.)).my(px(4.)).child(card)).into_any_element();
    }
    if is_system(row) && !content.call {
        return outer
            .child(
                div()
                    .ml(px(44.))
                    .my(px(2.))
                    .text_size(fs(13.))
                    .italic()
                    .text_color(rgb(style::MUTED))
                    .child(readable(system_line(row))),
            )
            .into_any_element();
    }

    let headed = d.show_header || content.post;
    let pending = row.outbox_status.as_deref() == Some("pending");
    let failed = row.outbox_status.as_deref() == Some("failed");
    let lead = if headed {
        author_tile(row, cx_, window, cx)
    } else {
        div()
            .flex_none()
            .w(px(34.))
            .pt(px(4.))
            .text_size(fs(10.))
            .font_weight(style::SEMIBOLD)
            .text_color(rgb(style::FAINT))
            .when(d.gutter_time, |gutter| gutter.child(readable(local(row.ts).format("%H:%M").to_string())))
            .into_any_element()
    };

    let mut column: Vec<AnyElement> = Vec::new();
    if headed {
        column.push(header(row, cx_).into_any_element());
    }
    column.extend(cards::above(row, &content.cards, cx_, window, cx));
    match editing {
        Some(editing) => column.push(editor(editing, &cx_.emit)),
        None => {
            if let Some(subject) = &content.subject {
                let look = Look { size: 20., line: 27., color: style::TITLE, weight: style::BLACK, ..BODY };
                column.push(div().my(px(6.)).child(cx_.texts.text(subject, look, window, cx)).into_any_element());
            }
            if !content.bodies.is_empty() {
                let look = Look { color: if failed { style::DANGER } else { BODY.color }, ..BODY };
                let bodies = cx_.texts.bodies(&content.bodies, look, window, cx);
                column.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .when(pending, |body| body.opacity(0.55))
                        .children(bodies)
                        .into_any_element(),
                );
            }
            column.extend(translation::under(row, cx_, window, cx));
        }
    }
    column.extend(cards::below(row, &content.cards, cx_, window, cx));
    if !content.reactions.is_empty() {
        column.push(reactions(row, content, cx_, window, cx));
    }
    column.extend(footer(row, content.post, pending, failed, &cx_.emit));
    // Read receipt: under my latest message of the room's timeline only.
    column.extend(d.seen.as_ref().map(|seen| note(seen.clone()).into_any_element()));

    let actions = rv_core::actions::has_actions(row.system_type.as_deref(), row.text.as_deref());
    let group: SharedString = "message".into();
    let more = div().id("more").flex_none().w(px(28.)).h(px(24.)).rounded(px(8.)).when(actions, |more| {
        let (emit, target) = (cx_.emit.clone(), row.clone());
        more.pressable(Role::Button)
            .aria_label(t("actions.more"))
            .flex()
            .items_center()
            .justify_center()
            .opacity(0.)
            .group_hover(group.clone(), |more| more.opacity(1.))
            .hover(|more| more.bg(rgb(style::RAISED)))
            .cursor_pointer()
            .text_color(rgb(style::MUTED))
            .child(icon(IconName::Ellipsis).size(px(16.)))
            .tooltip(tip(t("actions.more")))
            .on_click(move |event, _, cx| {
                emit.send(RowEvent::Menu { row: Box::new(target.clone()), at: event.position(), link: None }, cx);
            })
    });
    let line = div()
        .group(group)
        .w_full()
        .flex()
        .items_start()
        .gap(px(10.))
        .child(lead)
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).children(column))
        .child(more)
        .when(content.post, |line| {
            line.my(px(4.)).p(px(14.)).rounded(px(12.)).border_1().border_color(rgb(style::BORDER)).bg(rgb(style::CARD))
        })
        .when(revealed, |line| line.rounded(px(12.)).bg(style::alpha(style::VIOLET, 0.16)))
        .when(actions && !revealed, |line| {
            let hover = if content.post { rgb(style::RAISED).into() } else { style::alpha(style::VIOLET, 0.08) };
            line.rounded(px(12.)).hover(move |line| line.bg(hover))
        })
        .when(actions, |line| {
            let (emit, target, selection) = (cx_.emit.clone(), row.clone(), cx_.selection.clone());
            line.on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
                let link = selection.hit(event.position).and_then(|(text, at)| text.link_at(at).map(str::to_owned));
                cx.stop_propagation();
                emit.send(RowEvent::Menu { row: Box::new(target.clone()), at: event.position, link }, cx);
            })
        });
    outer.child(line).into_any_element()
}
