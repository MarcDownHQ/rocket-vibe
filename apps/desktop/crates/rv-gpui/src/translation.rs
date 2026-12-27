//! Translations and the account's own actions under messages: what was asked,
//! what came back, and the rooms where they run by themselves. Kept here, for
//! the account, not in the store.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::session::SessionInfo;
use rv_core::store::MessageRow;
use rv_core::translation::{CustomAction, Settings, Translation, account};
use rv_desktop::i18n::t;
use rv_desktop::{experimental, secrets};

use crate::markdown_view::BODY;
use crate::message_list::MessageList;
use crate::rich::Rich;
use crate::rows::{Emit, RowCx, note};
use crate::style;
use crate::ui::{self, MenuItem, Tasks};

mod conversation;
pub use conversation::room_controls;
pub mod draft;

/// Answers kept at most.
const KEPT: usize = 256;

/// What is asked: one message's words, translated, or handed to `action`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Message {
    owner: String,
    room: String,
    id: String,
    text: String,
    action: String,
}

impl Message {
    fn for_action(&self, name: &str) -> Self {
        Self { action: name.into(), ..self.clone() }
    }

    fn new(info: &SessionInfo, row: &MessageRow) -> Option<Self> {
        if row.outbox_status.is_some() || row.system_type.is_some() || row.encrypted_raw.is_some() || row.form.is_some()
        {
            return None;
        }
        let text = rv_core::actions::copyable_text(row.text.as_deref())?.to_owned();
        Some(Self { owner: account(info), action: String::new(), room: row.rid.clone(), id: row.id.clone(), text })
    }
}

#[derive(Clone)]
enum Output {
    /// The number tells this request from a later one for the same words.
    Loading(u64),
    Hidden,
    Failed,
    Ready(Translation),
    Custom(String),
}

#[derive(Default)]
pub struct Book {
    configs: HashMap<String, Settings>,
    /// The accounts whose choices are being read for the messages on screen.
    asked: HashSet<String>,
    answers: HashMap<Message, Output>,
    expanded: Option<Message>,
    hidden: HashMap<String, HashSet<String>>,
    lists: Vec<WeakEntity<MessageList>>,
    asking: u64,
}

struct Shared(Entity<Book>);

impl Global for Shared {}

pub fn book(cx: &mut App) -> Entity<Book> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let book = cx.new(|_| Book::default());
    cx.set_global(Shared(book.clone()));
    book
}

/// The choices as they can be followed on this device.
fn available(settings: Settings, experimental: bool) -> Settings {
    if settings.provider == "experimental" && !experimental {
        Settings { actions: settings.actions, ..Settings::default() }
    } else {
        settings
    }
}

/// What the rules of `message`'s room ask of it.
fn due(settings: &Settings, message: &Message) -> Vec<Message> {
    let translated = settings.rules.contains_key(&message.room).then(|| message.clone());
    let acted = settings
        .actions
        .iter()
        .filter(|(_, action)| action.matches(&message.room, &message.text))
        .map(|(name, _)| message.for_action(name));
    translated.into_iter().chain(acted).collect()
}

/// Whether an answer still stands once the choices went from `old` to `new`.
fn stands(message: &Message, answer: &Output, old: &Settings, new: &Settings) -> bool {
    if message.action.is_empty() {
        let same = |a: &Settings, b: &Settings| {
            (&a.provider, &a.target, &a.endpoint, &a.model, &a.key)
                == (&b.provider, &b.target, &b.endpoint, &b.model, &b.key)
        };
        return same(old, new)
            && (old.rules.get(&message.room) == new.rules.get(&message.room) || matches!(answer, Output::Ready(_)));
    }
    let (Some(before), Some(after)) = (old.actions.get(&message.action), new.actions.get(&message.action)) else {
        return false;
    };
    before.rules.get(&message.room) == after.rules.get(&message.room) || !matches!(answer, Output::Loading(_))
}

/// What an automatic translation shows: nothing for another language than the rule's.
fn answered(result: Option<Translation>, rule: Option<&str>) -> Output {
    match (result, rule) {
        (Some(done), Some(source)) if done.source != source => Output::Hidden,
        (Some(done), _) => Output::Ready(done),
        (None, _) => Output::Failed,
    }
}

impl Book {
    fn shown(&self, owner: &str, room: &str) -> bool {
        !self.hidden.get(owner).is_some_and(|rooms| rooms.contains(room))
    }

    fn includes(&self, message: &Message) -> bool {
        !message.action.is_empty() || self.shown(&message.owner, &message.room)
    }

    fn show(&mut self, owner: &str, room: &str, show: bool, cx: &mut Context<Self>) {
        if show {
            if let Some(rooms) = self.hidden.get_mut(owner) {
                rooms.remove(room);
            }
        } else {
            self.hidden.entry(owner.to_owned()).or_default().insert(room.to_owned());
        }
        self.look_again(cx);
        cx.notify();
    }

    pub fn settings(&self, owner: &str) -> Option<&Settings> {
        self.configs.get(owner)
    }

    /// The account's choices, read from the keyring the first time.
    pub fn load(
        &mut self,
        owner: String,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Settings, &mut Context<Self>) + 'static,
    ) {
        if let Some(settings) = self.configs.get(&owner) {
            return then(self, available(settings.clone(), experimental::enabled()), cx);
        }
        let id = owner.clone();
        cx.work(async move { secrets::translation(&id).await }, move |this: &mut Self, read, cx| {
            let read = available(read, experimental::enabled());
            let settings = this.configs.entry(owner).or_insert(read).clone();
            then(this, settings, cx);
        });
    }

    /// Changes the choices as they are now; `edit` says whether there is something to keep.
    pub fn change(
        &mut self,
        owner: String,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Settings) -> bool + 'static,
        done: impl FnOnce(bool, &mut App) + 'static,
    ) {
        self.load(owner.clone(), cx, move |this, mut settings, cx| {
            if !edit(&mut settings) || !settings.valid() {
                return cx.defer(move |cx| done(false, cx));
            }
            this.save(owner, settings, cx, done);
        });
    }

    fn save(
        &mut self,
        owner: String,
        settings: Settings,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut App) + 'static,
    ) {
        let (id, kept) = (owner.clone(), settings.clone());
        cx.work(async move { secrets::save_translation(&id, &kept).await }, move |this: &mut Self, saved, cx| {
            if saved {
                let old = this.configs.insert(owner.clone(), settings.clone()).unwrap_or_default();
                this.answers
                    .retain(|message, answer| message.owner != owner || stands(message, answer, &old, &settings));
                this.look_again(cx);
                cx.notify();
            }
            cx.defer(move |cx| done(saved, cx));
        });
    }

    /// The messages on screen are looked at again, and drawn.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.lists.retain(|list| list.upgrade().is_some());
        let lists = self.lists.clone();
        cx.defer(move |cx| {
            for list in lists {
                let _ = list.update(cx, |list, cx| list.remeasure(cx));
            }
        });
    }

    fn set(&mut self, message: Message, answer: Output, cx: &mut Context<Self>) {
        if self.answers.len() >= KEPT
            && !self.answers.contains_key(&message)
            && let Some(old) = self.answers.keys().next().cloned()
        {
            self.answers.remove(&old);
        }
        let (id, lists) = (message.id.clone(), self.lists.clone());
        self.answers.insert(message, answer);
        cx.defer(move |cx| {
            for list in lists {
                let _ = list.update(cx, |list, cx| list.refresh(&id, cx));
            }
        });
    }

    fn waits(&self, message: &Message, asked: u64) -> bool {
        matches!(self.answers.get(message), Some(Output::Loading(now)) if *now == asked)
    }

    /// Asks. `target`: another language than the one chosen. `auto`: a rule asked, not me.
    fn run(&mut self, message: Message, target: Option<String>, auto: bool, cx: &mut Context<Self>) {
        self.asking += 1;
        let asked = self.asking;
        self.set(message.clone(), Output::Loading(asked), cx);
        self.load(message.owner.clone(), cx, move |_, settings, cx| {
            if !message.action.is_empty() {
                let Some(action) = settings.actions.get(&message.action).cloned() else { return };
                let (words, room) = (message.text.clone(), auto.then(|| message.room.clone()));
                return cx.work(
                    async move { action.run(&words, room.as_deref()).await },
                    move |this: &mut Self, result, cx| {
                        if this.waits(&message, asked) {
                            this.set(message, result.map_or(Output::Failed, Output::Custom), cx);
                        }
                    },
                );
            }
            let rule = settings.rules.get(&message.room).cloned();
            if auto && rule.is_none() {
                return;
            }
            let mut request = settings;
            if let Some(target) = target {
                request.target = target;
            }
            let allow = request.provider == "experimental" && experimental::enabled();
            let words = message.text.clone();
            cx.work(async move { request.translate(&words, allow).await }, move |this: &mut Self, result, cx| {
                if this.waits(&message, asked) {
                    this.set(message, answered(result, rule.as_deref().filter(|_| auto)), cx);
                }
            });
        });
    }
}

/// Never the words of an encrypted room, which would leave it.
pub(crate) fn allowed(chat: &Chat, room: &str) -> bool {
    match chat {
        Chat::Legacy(session) => !session.store.room_encrypted(room),
        Chat::Native(session) => matches!(session.store.room_encrypted(room), Ok(false)),
        Chat::WhatsApp(_) => true,
    }
}

/// The messages on screen changed: those of a room translated by itself are asked.
pub fn visible(rows: &[MessageRow], chat: Option<&Chat>, cx: &mut Context<MessageList>) {
    let Some(chat) = chat else { return };
    let (owner, list) = (account(chat.info()), cx.weak_entity());
    book(cx).update(cx, |book, cx| {
        if !book.lists.contains(&list) {
            book.lists.push(list);
        }
        let Some(settings) = book.configs.get(&owner) else {
            if book.asked.insert(owner.clone()) {
                book.load(owner, cx, |book, _, cx| book.look_again(cx));
            }
            return;
        };
        if settings.rules.is_empty() && settings.actions.values().all(|action| action.rules.is_empty()) {
            return;
        }
        let settings = available(settings.clone(), experimental::enabled());
        let asked: Vec<Message> = rows
            .iter()
            .filter_map(|row| Message::new(chat.info(), row))
            .flat_map(|message| due(&settings, &message))
            .filter(|message| {
                book.includes(message) && !book.answers.contains_key(message) && allowed(chat, &message.room)
            })
            .collect();
        for message in asked {
            book.run(message, None, true, cx);
        }
    });
}

/// The account's translations and choices, once it is signed out.
pub fn forget(info: &SessionInfo, cx: &mut App) {
    let owner = account(info);
    book(cx).update(cx, |book, cx| {
        if book.expanded.as_ref().is_some_and(|m| m.owner == owner) {
            book.expanded = None;
        }
        book.configs.remove(&owner);
        book.hidden.remove(&owner);
        book.asked.remove(&owner);
        book.answers.retain(|message, _| message.owner != owner);
        cx.notify();
    });
}

/// What a message's menu offers: Translate and the account's own actions. The
/// room is not encrypted: the menu's owner checked it.
pub fn menu(info: &SessionInfo, row: &MessageRow, cx: &mut App) -> Vec<MenuItem> {
    let Some(message) = Message::new(info, row) else { return Vec::new() };
    let actions: Vec<String> =
        book(cx).read(cx).settings(&message.owner).map(|s| s.actions.keys().cloned().collect()).unwrap_or_default();
    let item = |label: String, message: Message| {
        MenuItem::new(IconName::Languages, label, move |_, cx| {
            book(cx).update(cx, |book, cx| book.run(message.clone(), None, false, cx));
        })
    };
    let named = actions.into_iter().map(|name| {
        let message = message.for_action(&name);
        item(name, message)
    });
    let translate = if book(cx).read(cx).includes(&message) {
        item(t("tr.translate").to_owned(), message.clone())
    } else {
        let (owner, room) = (message.owner.clone(), message.room.clone());
        MenuItem::new(IconName::Languages, t("tr.showAll"), move |_, cx| {
            book(cx).update(cx, |book, cx| book.show(&owner, &room, true, cx));
        })
    };
    std::iter::once(translate).chain(named).collect()
}

/// The translation shown under a message, and what the account's actions answered.
pub fn under(row: &MessageRow, cx_: &RowCx, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let chat = cx_.chat.as_ref()?;
    let book = cx.try_global::<Shared>()?.0.clone();
    let (answers, settings) = {
        let book = book.read(cx);
        if book.answers.is_empty() {
            return None;
        }
        let message = Message::new(chat.info(), row)?;
        let settings = book.configs.get(&message.owner).cloned().unwrap_or_default();
        let named = settings.actions.keys().map(|name| message.for_action(name));
        let asked = std::iter::once(message.clone()).chain(named);
        let answers: Vec<(Message, Output)> = asked
            .filter(|asked| book.includes(asked))
            .filter_map(|asked| book.answers.get(&asked).cloned().map(|answer| (asked, answer)))
            .collect();
        (answers, settings)
    };
    let shown: Vec<AnyElement> = answers
        .into_iter()
        .filter(|(_, answer)| !matches!(answer, Output::Hidden))
        .map(|(message, answer)| result(message, answer, &settings, cx_, window, cx))
        .collect();
    if shown.is_empty() || !allowed(chat, &row.rid) {
        return None;
    }
    Some(div().flex().flex_col().gap(px(6.)).mt(px(3.)).children(shown).into_any_element())
}

/// The name of the service, as the settings list it.
pub fn service(provider: &str) -> &'static str {
    match provider {
        "off" => t("tr.off"),
        "experimental" => "Google Translate (experimental)",
        "google" => "Google Cloud Translation",
        "libre" => "LibreTranslate",
        _ => "OpenAI compatible",
    }
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().small().label(label)
}

fn copies(text: String) -> Button {
    button("copy", t("actions.copy"))
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))
}

fn result(
    message: Message,
    answer: Output,
    settings: &Settings,
    cx_: &RowCx,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let custom = !message.action.is_empty();
    let mut column = div()
        .id(SharedString::from(format!("translation:{}", message.action)))
        .flex()
        .flex_col()
        .gap(px(3.))
        .pl(px(10.))
        .border_l_2()
        .border_color(rgb(style::BORDER))
        .when(custom, |column| column.child(note(message.action.clone())));
    // Drawn with the message's own texts, so that a selection takes it too.
    let expanded = book(cx).read(cx).expanded.as_ref() == Some(&message);
    let mut said = |text: &str| cx_.texts.text(&Rc::new(Rich::plain(text)), BODY, window, cx);
    let mut bar: Vec<Button> = Vec::new();
    let mut panel = None;
    match answer {
        Output::Hidden => {}
        Output::Loading(_) => {
            column = column.child(
                div().flex().gap(px(6.)).items_center().child(Spinner::new().small()).child(note(t(if custom {
                    "tr.running"
                } else {
                    "tr.loading"
                }))),
            );
        }
        Output::Failed => {
            let why = match (custom, settings.provider.as_str()) {
                (true, _) => "tr.actionFailed",
                (false, "off") => "tr.setup",
                (false, _) => "tr.failed",
            };
            column = column.child(note(t(why)));
            let again = message.clone();
            bar.push(button("retry", t("tr.retry")).on_click(move |_, _, cx| {
                book(cx).update(cx, |book, cx| book.run(again.clone(), None, false, cx));
            }));
        }
        Output::Custom(text) => {
            column = column.child(said(&text));
            bar.push(copies(text));
            if let Some(action) = settings.actions.get(&message.action) {
                if action.rules.contains_key(&message.room) {
                    bar.push(stops(&message.owner, &message.action, Some(&message.room)));
                } else {
                    let (asked, action, emit) = (message.clone(), action.clone(), cx_.emit.clone());
                    let rule = cx_.kept.get(&cx_.id, format!("rule:{}", message.action), cx, |cx| {
                        Rule::new(asked, action, emit, window, cx)
                    });
                    let toggled = rule.clone();
                    bar.push(button("here", t("tr.runHere")).on_click(move |_, _, cx| {
                        toggled.update(cx, |rule, cx| rule.toggle(cx));
                    }));
                    panel = Some(rule);
                }
            }
        }
        Output::Ready(done) => {
            let service = service(&settings.provider);
            let selected = message.clone();
            let text = done.text.clone();
            let toggle =
                ui::icon_button("details", IconName::Languages, t("tr.name")).on_click(move |event, window, cx| {
                    let (copy, change, hide) = (text.clone(), selected.clone(), selected.clone());
                    let items = vec![
                        MenuItem::new(IconName::Copy, t("tr.copyTranslation"), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        }),
                        MenuItem::new(IconName::Languages, t("tr.to"), move |_, cx| {
                            book(cx).update(cx, |book, cx| {
                                book.expanded = Some(change.clone());
                                book.look_again(cx);
                            });
                        }),
                        MenuItem::new(IconName::X, t("tr.hideTranslation"), move |_, cx| {
                            book(cx).update(cx, |book, cx| book.set(hide.clone(), Output::Hidden, cx));
                        }),
                    ];
                    ui::menu(event.position(), items, window, cx);
                });
            column = column.child(div().flex().items_center().gap(px(4.)).child(said(&done.text)).child(toggle));
            if !expanded {
                return column.into_any_element();
            }
            column = column.child(note(format!("{} → {} · {service}", done.source, done.target)));
            let code = cx_.kept.get(&cx_.id, format!("target:{}", done.target), cx, |cx| {
                InputState::new(window, cx).default_value(done.target.clone())
            });
            let (asked, typed) = (message.clone(), code.clone());
            bar.push(button("translate", t("tr.translate")).on_click(move |_, _, cx| {
                let target = typed.read(cx).value().trim().to_lowercase();
                if rv_core::translation::language(&target) {
                    book(cx).update(cx, |book, cx| {
                        book.expanded = None;
                        book.run(asked.clone(), Some(target), false, cx);
                    });
                }
            }));
            column = column.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(note(t("tr.target")))
                    .child(div().w(px(72.)).child(Input::new(&code).small().aria_label(t("tr.target")))),
            );
            bar.push(button("cancel", t("tr.cancel")).on_click(move |_, window, cx| {
                code.update(cx, |input, cx| input.set_value(done.target.clone(), window, cx));
                book(cx).update(cx, |book, cx| {
                    book.expanded = None;
                    book.look_again(cx);
                });
            }));
            return column.child(div().flex().gap(px(2.)).children(bar)).into_any_element();
        }
    }
    let hidden = message.clone();
    bar.push(button("hide", t("tr.hide")).on_click(move |_, _, cx| {
        book(cx).update(cx, |book, cx| book.set(hidden.clone(), Output::Hidden, cx));
    }));
    column.child(div().flex().flex_wrap().gap(px(2.)).children(bar)).children(panel).into_any_element()
}

/// Stops an action in a room, or takes it away everywhere.
pub fn stops(owner: &str, name: &str, room: Option<&str>) -> Button {
    let label = match room {
        Some(room) => format!("{} · {name} · {room}", t("tr.stopAction")),
        None => format!("{} · {name}", t("tr.remove")),
    };
    let (owner, name, room) = (owner.to_owned(), name.to_owned(), room.map(str::to_owned));
    button(SharedString::from(label.clone()), label).on_click(move |_, window, cx| {
        let (name, room) = (name.clone(), room.clone());
        let edit = move |settings: &mut Settings| match room {
            Some(room) => settings.actions.get_mut(&name).and_then(|action| action.rules.remove(&room)).is_some(),
            None => settings.actions.remove(&name).is_some(),
        };
        let window = window.window_handle();
        let told = move |saved: bool, cx: &mut App| {
            if !saved {
                let _ = window.update(cx, |_, window, cx| ui::toast(t("tr.actionFailed"), window, cx));
            }
        };
        book(cx).update(cx, |book, cx| book.change(owner.clone(), cx, edit, told));
    })
}

/// Whether both send the same thing to the same place, whatever rooms they run in.
fn same_service(one: &CustomAction, other: &CustomAction) -> bool {
    *one == CustomAction { rules: one.rules.clone(), ..other.clone() }
}

/// "Run here by itself": the words a message must hold, then Save.
struct Rule {
    message: Message,
    /// The action as it was read: another one since then is not given a rule.
    action: CustomAction,
    filter: Entity<InputState>,
    emit: Emit,
    open: bool,
    saving: bool,
    failed: bool,
}

impl Rule {
    fn new(message: Message, action: CustomAction, emit: Emit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("tr.filter")));
        Rule { message, action, filter, emit, open: false, saving: false, failed: false }
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.open = !self.open;
        let (emit, id) = (self.emit.clone(), self.message.id.clone());
        cx.defer(move |cx| emit.resized(&id, cx));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.saving = true;
        let (message, expected) = (self.message.clone(), self.action.clone());
        let (owner, filter) = (message.owner.clone(), self.filter.read(cx).value().trim().to_owned());
        let edit = move |settings: &mut Settings| match settings.actions.get_mut(&message.action) {
            Some(action) if same_service(action, &expected) => {
                action.rules.insert(message.room, filter);
                true
            }
            _ => false,
        };
        let this = cx.weak_entity();
        let told = move |saved: bool, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                this.failed = !saved;
                this.open &= !saved;
                cx.notify();
            });
        };
        book(cx).update(cx, |book, cx| book.change(owner, cx, edit, told));
        cx.notify();
    }
}

impl Render for Rule {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div();
        }
        let label = t(if self.failed { "tr.actionFailed" } else { "tr.save" });
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(4.))
            .max_w(px(420.))
            .child(note(format!("{} · {}", self.action.endpoint, t("tr.actionNotice"))))
            .child(Input::new(&self.filter).small())
            .child(button("save", label).disabled(self.saving).on_click(cx.listener(|this, _, _, cx| this.save(cx))))
    }
}

/// The settings' page: the service, its address and key, the account's own actions.
pub fn settings(info: &SessionInfo, window: &mut Window, cx: &mut App) -> AnyView {
    crate::translation_settings::page(info, window, cx)
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn message(action: &str) -> Message {
        let text = |words: &str| words.to_owned();
        Message {
            owner: text("me"),
            room: text("r"),
            id: text("m"),
            text: text("Bonjour URGENT"),
            action: text(action),
        }
    }

    fn action(rules: &[(&str, &str)]) -> CustomAction {
        let rules = rules.iter().map(|(room, filter)| (room.to_string(), filter.to_string())).collect();
        CustomAction {
            prompt: false,
            endpoint: "https://example.org/run".into(),
            key: String::new(),
            model: String::new(),
            instruction: String::new(),
            rules,
        }
    }

    fn done(source: &str) -> Translation {
        Translation { source: source.into(), text: "Hello".into(), target: "en".into() }
    }

    #[test]
    fn a_room_asks_only_what_its_rules_say() {
        let mut settings = Settings::default();
        assert!(due(&settings, &message("")).is_empty());
        settings.rules.insert("r".into(), "fr".into());
        settings.actions.insert("alert".into(), action(&[("r", "urgent")]));
        settings.actions.insert("quiet".into(), action(&[("r", "holiday")]));
        settings.actions.insert("elsewhere".into(), action(&[("other", "")]));
        assert_eq!(due(&settings, &message("")), [message(""), message("alert")]);
    }

    #[test]
    fn pausing_one_conversation_preserves_answers_and_allows_custom_actions() {
        let mut book = Book::default();
        let original = message("");
        let hidden = Message { id: "dismissed".into(), ..original.clone() };
        book.answers.insert(original.clone(), Output::Ready(done("fr")));
        book.answers.insert(hidden.clone(), Output::Hidden);
        book.hidden.entry("me".into()).or_default().insert("r".into());
        assert!(!book.includes(&original));
        assert!(book.includes(&message("alert")));
        assert!(book.includes(&Message { owner: "another".into(), ..original.clone() }));
        assert!(book.includes(&Message { room: "another".into(), ..original.clone() }));
        book.hidden.remove("me");
        assert!(book.includes(&original));
        assert!(matches!(book.answers.get(&original), Some(Output::Ready(_))));
        assert!(matches!(book.answers.get(&hidden), Some(Output::Hidden)));
    }

    #[test]
    fn an_automatic_translation_shows_only_the_language_of_its_rule() {
        assert!(matches!(answered(Some(done("de")), Some("fr")), Output::Hidden));
        assert!(matches!(answered(Some(done("fr")), Some("fr")), Output::Ready(_)));
        assert!(matches!(answered(Some(done("de")), None), Output::Ready(_)));
        assert!(matches!(answered(None, Some("fr")), Output::Failed));
    }

    #[test]
    fn answers_survive_the_changes_that_do_not_touch_them() {
        let old = Settings::default();
        let mut ruled = old.clone();
        ruled.rules.insert("r".into(), "fr".into());
        assert!(stands(&message(""), &Output::Ready(done("fr")), &old, &ruled));
        assert!(!stands(&message(""), &Output::Failed, &old, &ruled));
        let german = Settings { target: "de".into(), ..old.clone() };
        assert!(!stands(&message(""), &Output::Ready(done("fr")), &old, &german));

        let mut acting = old.clone();
        acting.actions.insert("alert".into(), action(&[]));
        assert!(stands(&message(""), &Output::Failed, &old, &acting));
        let mut everywhere = acting.clone();
        everywhere.actions.insert("alert".into(), action(&[("r", "")]));
        let answer = Output::Custom("done".into());
        assert!(stands(&message("alert"), &answer, &acting, &everywhere));
        assert!(!stands(&message("alert"), &Output::Loading(1), &acting, &everywhere));
        assert!(!stands(&message("alert"), &answer, &acting, &old));
    }

    #[test]
    fn the_experimental_service_needs_its_gate() {
        let mut chosen = Settings { provider: "experimental".into(), ..Settings::default() };
        chosen.rules.insert("r".into(), "fr".into());
        chosen.actions.insert("alert".into(), action(&[]));
        let closed = available(chosen.clone(), false);
        assert_eq!((closed.provider.as_str(), closed.rules.len(), closed.actions.len()), ("off", 0, 1));
        assert_eq!(available(chosen, true).rules.len(), 1);
    }

    #[test]
    fn a_rule_elsewhere_leaves_the_action_the_same_but_another_address_does_not() {
        let action = CustomAction {
            prompt: false,
            endpoint: "https://one.example/act".into(),
            key: String::new(),
            model: String::new(),
            instruction: String::new(),
            rules: Default::default(),
        };
        let mut ruled = action.clone();
        ruled.rules.insert("room".into(), "urgent".into());
        assert!(same_service(&ruled, &action));
        let moved = CustomAction { endpoint: "https://two.example/act".into(), ..action.clone() };
        assert!(!same_service(&moved, &action));
    }
}
