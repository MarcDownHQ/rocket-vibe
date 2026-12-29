//! What the composer offers as one types: slash commands, people and emoji.

use std::sync::Arc;

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::commands::{self, Command};
use rv_core::completion::{self, Person, Trigger};
use rv_core::native::NativeSession;
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_desktop::i18n::t;

use crate::composer::Composer;
use crate::format::{byte_at, char_at};
use crate::style::{self, fs, readable};
use crate::ui::Tasks;
use crate::widgets::{self, TileSize};
use crate::{markdown_view, media};

/// How long typing pauses before `@` asks the server.
const SEARCH_DELAY: u64 = 300;
/// How many people, or emoji, are offered at once.
const SHOWN: usize = 8;

#[derive(Debug, Clone, PartialEq)]
enum Face {
    Command(Command),
    Person(Person),
    /// One of the server's own emoji, by name.
    Custom(String),
    Emoji(&'static str, &'static str),
}

#[derive(Debug, Clone, PartialEq)]
struct Choice {
    face: Face,
    /// What takes the place of the text from `Completion::start` to the cursor.
    insert: String,
}

#[derive(Default)]
pub struct Completion {
    choices: Vec<Choice>,
    /// Where the word being completed starts, in bytes.
    start: usize,
    selected: usize,
    scroll: ScrollHandle,
    /// The server's slash commands, and what I may run in the room.
    commands: Vec<Command>,
    granted: Option<Vec<String>>,
    commands_asked: u64,
    /// The people the server found, and for which prefix.
    found: (Option<String>, Vec<Person>),
    people_asked: u64,
}

impl Completion {
    pub fn is_open(&self) -> bool {
        !self.choices.is_empty()
    }

    pub fn close(&mut self) {
        self.choices.clear();
    }

    /// Another room: nothing known of the one before is offered, nor any
    /// answer still coming for it.
    pub fn reset(&mut self) {
        *self = Completion {
            commands_asked: self.commands_asked + 1,
            people_asked: self.people_asked + 1,
            ..Default::default()
        };
    }

    pub fn step(&mut self, down: bool) {
        let count = self.choices.len();
        if count > 0 {
            self.selected = (self.selected + if down { 1 } else { count - 1 }) % count;
            self.scroll.scroll_to_item(self.selected);
        }
    }

    /// A list of commands takes the field's whole width, under its title.
    fn commanding(&self) -> bool {
        matches!(self.choices.first(), Some(Choice { face: Face::Command(_), .. }))
    }

    pub fn commands(&self) -> &[Command] {
        &self.commands
    }
}

/// The emoji offered after `:prefix`, the server's own first.
fn emoji(prefix: &str, custom: Vec<String>) -> Vec<Choice> {
    let own = custom.into_iter().map(|code| Choice { insert: format!(":{code}: "), face: Face::Custom(code) });
    let standard = rv_core::emoji::complete(prefix, SHOWN)
        .into_iter()
        .map(|(code, glyph)| Choice { insert: format!("{glyph} "), face: Face::Emoji(code, glyph) });
    own.chain(standard).take(SHOWN).collect()
}

impl Composer {
    /// Offers what the word before the cursor may become.
    pub(crate) fn update_completion(&mut self, cx: &mut Context<Self>) {
        let field = self.field.read(cx);
        let text = field.value();
        let before = text[..field.cursor().min(text.len())].to_owned();
        let known = &self.completion;
        let (start, choices) = if let Some(prefix) = commands::query(&before) {
            let offered = commands::complete(&known.commands, prefix, known.granted.as_deref(), usize::MAX);
            let choice = |command: &Command| Choice {
                insert: format!("/{} ", command.name),
                face: Face::Command(command.clone()),
            };
            (0, offered.into_iter().map(choice).collect())
        } else {
            match completion::query(&before) {
                Some(query) if query.trigger == Trigger::Mention => {
                    let choice = |person: Person| Choice {
                        insert: format!("@{} ", person.username),
                        face: Face::Person(person),
                    };
                    (query.start, self.people(&query.prefix, cx).into_iter().map(choice).collect())
                }
                Some(query) => {
                    let custom = match &self.chat {
                        Some(Chat::Legacy(session)) => session.custom_emoji_codes(&query.prefix),
                        Some(Chat::Native(session)) => session.custom_emoji_codes(&query.prefix),
                        _ => Vec::new(),
                    };
                    (query.start, emoji(&query.prefix, custom))
                }
                None => (0, Vec::new()),
            }
        };
        let completion = &mut self.completion;
        completion.start = byte_at(&before, start);
        if completion.choices != choices {
            completion.choices = choices;
            completion.selected = 0;
            completion.scroll.scroll_to_item(0);
            cx.notify();
        }
    }

    /// The people `@prefix` names: the room's recent authors at once, then,
    /// when typing pauses, those the server finds.
    fn people(&mut self, prefix: &str, cx: &mut Context<Self>) -> Vec<Person> {
        let found = &self.completion.found;
        let people = match &self.chat {
            Some(Chat::Native(session)) => session.mention_options(&self.rid, prefix, &found.1),
            Some(Chat::Legacy(session)) => {
                let recent: Vec<Person> = session
                    .store
                    .recent_authors(&self.rid, 30)
                    .into_iter()
                    .map(|name| Person::named(name, None))
                    .collect();
                let specials = session.special_mentions(&self.rid);
                completion::offered(prefix, &recent, &found.1, &session.info.username, specials, SHOWN)
            }
            _ => return Vec::new(),
        };
        if found.0.as_deref() != Some(prefix) {
            self.completion.people_asked += 1;
            let (asked, prefix) = (self.completion.people_asked, prefix.to_owned());
            cx.later(SEARCH_DELAY, move |this, cx| {
                if this.completion.people_asked == asked {
                    this.search_people(asked, prefix, cx);
                }
            });
        }
        people
    }

    fn search_people(&mut self, asked: u64, prefix: String, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let (rid, query) = (self.rid.clone(), prefix.clone());
        cx.work(
            async move {
                match chat {
                    Chat::Legacy(session) => session.mention_people(&rid, &query).await.unwrap_or_default(),
                    Chat::Native(session) => session.mention_people(&query).await.unwrap_or_default(),
                    Chat::WhatsApp(_) => Vec::new(),
                }
            },
            move |this, people, cx| {
                if this.completion.people_asked == asked {
                    this.completion.found = (Some(prefix), people);
                    this.update_completion(cx);
                }
            },
        );
    }

    /// The commands offered after `/`, and my permissions in the room, to
    /// leave out those I may not run.
    pub(crate) fn load_commands(&mut self, session: &Arc<Session>, rid: &str, cx: &mut Context<Self>) {
        self.completion.commands_asked += 1;
        let asked = self.completion.commands_asked;
        let (session, rid) = (session.clone(), rid.to_owned());
        cx.work(
            async move { (session.commands().await.map(<[_]>::to_vec), session.permissions(&rid).await) },
            move |this, (list, granted), cx| {
                if this.completion.commands_asked == asked {
                    this.completion.commands = list.unwrap_or_default();
                    this.completion.granted = granted;
                    this.update_completion(cx);
                }
            },
        );
    }

    /// The commands a Vibez server offers after `/` in this room, its workflow
    /// commands included; it checks rights when one runs, so none are left out.
    pub fn load_native_commands(&mut self, session: &Arc<NativeSession>, rid: &str, cx: &mut Context<Self>) {
        self.completion.commands_asked += 1;
        let asked = self.completion.commands_asked;
        // Meanwhile, the room's list as last read, else the server's: a typed
        // `/leave` must never go out as text.
        self.completion.commands = session.loaded_room_commands(rid);
        self.completion.granted = None;
        let (session, rid, expected) = (session.clone(), rid.to_owned(), session.clone());
        cx.work(
            async move {
                match session.room_commands(&rid).await {
                    Ok(list) => Ok(list),
                    Err(_) => session.commands().await.map(<[_]>::to_vec),
                }
            },
            move |this, list, cx| {
                if this.completion.commands_asked != asked || expected.is_closed() {
                    return;
                }
                if let Ok(list) = list {
                    this.completion.commands = list;
                }
                this.update_completion(cx);
            },
        );
    }

    /// Whether `name` is one of the commands offered here.
    pub fn knows_command(&self, name: &str) -> bool {
        self.completion.commands().iter().any(|command| command.name == name)
    }

    /// Puts the choice in the field, in place of what was typed for it.
    pub(crate) fn accept(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let at = at.unwrap_or(self.completion.selected);
        let Some(choice) = self.completion.choices.get(at).cloned() else { return };
        self.completion.close();
        let from = self.completion.start;
        self.field.update(cx, |field, cx| {
            let text = field.value().to_string();
            let cursor = field.cursor().min(text.len());
            let start = from.min(cursor);
            let whole = format!("{}{}{}", &text[..start], choice.insert, &text[cursor..]);
            let after = char_at(&whole, start + choice.insert.len());
            let edited = rv_core::compose::Edited { text: whole, start: after, end: after };
            crate::format::put(field, &edited, window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    fn choice(&self, choice: &Choice, window: &mut Window, cx: &mut App) -> AnyElement {
        let line = || div().flex().items_center().gap(px(8.)).text_size(fs(14.));
        match &choice.face {
            Face::Command(command) => line()
                .justify_between()
                .gap(px(24.))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(8.))
                        .child(div().font_weight(style::BLACK).child(readable(format!("/{}", command.name))))
                        .when(!command.params.is_empty(), |name| {
                            name.child(div().text_color(rgb(style::MUTED)).child(readable(command.params.clone())))
                        }),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(fs(13.))
                        .text_color(rgb(style::MUTED))
                        .child(readable(command.description.clone())),
                )
                .into_any_element(),
            Face::Person(person) => {
                let shown = person.name.as_ref().filter(|name| **name != person.username);
                let label = shown.unwrap_or(&person.username).clone();
                line()
                    .child(self.portrait(person, &label, window, cx))
                    .child(div().font_weight(style::BOLD).child(readable(match shown {
                        Some(name) => name.clone(),
                        None => format!("@{label}"),
                    })))
                    .children(
                        shown.map(|_| {
                            div().text_color(rgb(style::MUTED)).child(readable(format!("@{}", person.username)))
                        }),
                    )
                    .into_any_element()
            }
            Face::Custom(code) => line()
                .child(markdown_view::emoji(code, 20., self.chat.as_ref(), window, cx))
                .child(readable(format!(":{code}:")))
                .into_any_element(),
            Face::Emoji(code, glyph) => line()
                .child(div().text_size(fs(18.)).child(readable(*glyph)))
                .child(readable(format!(":{code}:")))
                .into_any_element(),
        }
    }

    /// Someone's photo; the whole room's "@" when the name is nobody's.
    fn portrait(&self, person: &Person, shown: &str, window: &Window, cx: &mut App) -> Div {
        let (whole, photo) = match &self.chat {
            Some(chat @ Chat::Legacy(session)) => {
                let whole = session.special_mentions(&self.rid).names.contains(&person.username.as_str());
                let path = (!whole && session.info.teams.is_none()).then(|| session.user_avatar(&person.username));
                (whole, path.and_then(|path| media::image(&widgets::provider(chat), &path, window, cx)))
            }
            _ => (matches!(person.username.as_str(), "all" | "here"), None),
        };
        let face = if whole { "@".to_owned() } else { widgets::initial(shown) };
        widgets::tile(shown, face, TileSize::Mini, whole, photo)
    }

    /// The list, standing over the field.
    pub(crate) fn completion_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.completion.is_open() {
            return None;
        }
        let commanding = self.completion.commanding();
        let choices = self.completion.choices.clone();
        let rows: Vec<AnyElement> = choices
            .iter()
            .enumerate()
            .map(|(at, choice)| {
                let selected = at == self.completion.selected;
                div()
                    .id(("choice", at))
                    .role(Role::ListBoxOption)
                    .aria_label(choice.insert.trim_end().to_owned())
                    .flex_none()
                    .pl(px(9.))
                    .pr(px(12.))
                    .py(px(6.))
                    .border_l(px(3.))
                    .border_color(if selected { rgb(style::PINK).into() } else { transparent_black() })
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(rgb(style::BORDER)))
                    .hover(|row| row.bg(rgb(style::BORDER)))
                    .child(self.choice(choice, window, cx))
                    // The field keeps its focus.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, window, cx| this.accept(Some(at), window, cx)))
                    .into_any_element()
            })
            .collect();
        let panel = div()
            .id("completion")
            .occlude()
            .absolute()
            .bottom(relative(1.))
            .left_0()
            .mb(px(6.))
            .map(|panel| if commanding { panel.right_0() } else { panel.min_w(px(240.)).max_w(px(420.)) })
            .p(px(4.))
            .rounded(px(12.))
            .bg(rgb(style::CARD))
            .border_1()
            .border_color(rgb(style::BORDER))
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.completion.close();
                cx.notify();
            }))
            .when(commanding, |panel| {
                panel.child(
                    div()
                        .flex()
                        .justify_between()
                        .px(px(12.))
                        .pt(px(6.))
                        .pb(px(4.))
                        .text_size(fs(11.))
                        .text_color(rgb(style::MUTED))
                        .child(div().font_weight(style::BLACK).child(readable(t("command.title"))))
                        .child(readable(t("command.keys"))),
                )
            })
            .child(
                div()
                    .id("choices")
                    .role(Role::ListBox)
                    .max_h(px(340.))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.completion.scroll)
                    .children(rows),
            )
            .vertical_scrollbar(&self.completion.scroll);
        Some(deferred(panel).with_priority(50).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_server_s_emoji_come_first_and_the_list_stays_short() {
        let custom: Vec<String> = (0..3).map(|n| format!("smile{n}")).collect();
        let offered = emoji("smi", custom);
        assert_eq!(offered[0], Choice { face: Face::Custom("smile0".into()), insert: ":smile0: ".into() });
        assert!(offered.len() <= SHOWN);
        assert!(offered.iter().any(|choice| matches!(choice.face, Face::Emoji(..))));
    }

    #[test]
    fn the_arrows_go_around_the_list() {
        let mut completion = Completion { choices: emoji("smi", Vec::new()), ..Default::default() };
        completion.step(false);
        assert_eq!(completion.selected, completion.choices.len() - 1);
        completion.step(true);
        assert_eq!(completion.selected, 0);
        completion.close();
        completion.step(true);
        assert!(!completion.is_open());
    }
}
