//! The buttons and menus of a bot's or an integration's card. A press waits
//! for the server's answer; a menu searches the choices it lists, or the
//! server's people or channels.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::content::{CardAction, CardMenu, MenuSource};
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::rows::{Emit, MenuReply, PressDone, RowEvent};
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, Tasks};

pub struct CardActions {
    /// The post the card belongs to.
    post: String,
    emit: Emit,
    actions: Vec<CardAction>,
    waiting: Vec<bool>,
    /// What was chosen in each menu.
    chosen: Vec<Option<String>>,
}

impl CardActions {
    pub fn new(post: String, emit: Emit, actions: Vec<CardAction>) -> Self {
        let count = actions.len();
        CardActions { post, emit, actions, waiting: vec![false; count], chosen: vec![None; count] }
    }

    /// The card changed: a press often answers with other buttons.
    pub fn set(&mut self, actions: &[CardAction]) {
        if self.actions != actions {
            *self = Self::new(self.post.clone(), self.emit.clone(), actions.to_vec());
        }
    }

    /// `choice`: what was picked in a menu, its label and its value.
    fn press(&mut self, at: usize, choice: Option<(String, String)>, cx: &mut Context<Self>) {
        let Some(action) = self.actions.get(at).cloned().filter(|_| !self.waiting[at]) else { return };
        self.waiting[at] = true;
        let before = self.chosen[at].clone();
        let selected = choice.map(|(label, value)| {
            self.chosen[at] = Some(label);
            value
        });
        let this = cx.weak_entity();
        let id = action.id.clone();
        let done: PressDone = Rc::new(move |sent, cx| {
            let (before, id) = (before.clone(), id.clone());
            let _ = this.update(cx, |this, cx| {
                if this.actions.get(at).is_some_and(|action| action.id == id) {
                    this.waiting[at] = false;
                    if !sent {
                        this.chosen[at] = before;
                    }
                }
                cx.notify();
            });
        });
        let (emit, post) = (self.emit.clone(), self.post.clone());
        cx.defer(move |cx| emit.send(RowEvent::CardAction { post, action, selected, done }, cx));
        cx.notify();
    }

    fn open_menu(
        &mut self,
        at: usize,
        menu: &CardMenu,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (emit, menu) = (self.emit.clone(), menu.clone());
        let view = cx.new(|cx| Choices::new(menu, emit, window, cx));
        cx.subscribe_in(&view, window, move |this, _, Chosen(label, value), window, cx| {
            ui::close_popup(window, cx);
            this.press(at, Some((label.clone(), value.clone())), cx);
        })
        .detach();
        let search = view.read(cx).search.clone();
        ui::popover(place, Anchor::TopLeft, view, window, cx);
        search.update(cx, |search, cx| search.focus(window, cx));
    }
}

fn button(at: usize, label: &str, style: &str, waiting: bool) -> Stateful<Div> {
    let (ink, edge) = match style {
        "danger" => (0xFF6B81, 0x7A2C3B),
        "primary" | "good" | "success" => (0x5BD6A0, 0x2F6B55),
        _ => (style::TEXT, 0x3A3658),
    };
    div()
        .id(("action", at))
        .pressable(Role::Button)
        .aria_label(label.to_owned())
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .py(px(3.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(edge))
        .text_size(fs(14.))
        .font_weight(style::BOLD)
        .text_color(rgb(ink))
        .map(|b| if waiting { b.opacity(0.5) } else { b.cursor_pointer().hover(|b| b.bg(rgb(style::RAISED))) })
        .child(readable(label.to_owned()))
}

impl Render for CardActions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons: Vec<AnyElement> = (0..self.actions.len())
            .map(|at| {
                let (action, waiting) = (&self.actions[at], self.waiting[at]);
                let Some(menu) = action.menu.clone() else {
                    return button(at, &action.name, &action.style, waiting)
                        .on_click(cx.listener(move |this, _, _, cx| this.press(at, None, cx)))
                        .into_any_element();
                };
                let shown = self.chosen[at].as_deref().or(menu.initial_label()).unwrap_or(&action.name);
                button(at, shown, "", waiting)
                    .child(icon(IconName::ChevronDown).size(px(14.)))
                    .when(!waiting, |b| {
                        b.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            this.open_menu(at, &menu, event.position(), window, cx)
                        }))
                    })
                    .into_any_element()
            })
            .collect();
        div().flex().flex_wrap().gap(px(8.)).mt(px(4.)).children(buttons)
    }
}

/// A choice made: its label and its value.
struct Chosen(String, String);

/// The choices of a menu, with a field to search them.
struct Choices {
    menu: CardMenu,
    emit: Emit,
    search: Entity<InputState>,
    found: Found,
    /// The last search asked: an older answer is not shown.
    asked: u64,
    scroll: ScrollHandle,
    _typed: Subscription,
}

enum Found {
    Waiting,
    Failed,
    Options(Vec<(String, String)>),
}

impl EventEmitter<Chosen> for Choices {}

impl Choices {
    fn new(menu: CardMenu, emit: Emit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("card.menu_search")));
        let typed = cx.subscribe(&search, |this: &mut Self, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.typed(250, cx),
            InputEvent::PressEnter { .. } => {
                if let Found::Options(options) = &this.found
                    && let Some((label, value)) = options.first()
                {
                    cx.emit(Chosen(label.clone(), value.clone()));
                }
            }
            _ => {}
        });
        let mut choices =
            Choices { menu, emit, search, found: Found::Waiting, asked: 0, scroll: ScrollHandle::new(), _typed: typed };
        choices.typed(0, cx);
        choices
    }

    fn typed(&mut self, wait: u64, cx: &mut Context<Self>) {
        self.asked += 1;
        let (asked, term) = (self.asked, self.search.read(cx).value().to_string());
        if self.menu.source == MenuSource::Options {
            self.found = Found::Options(matching(&self.menu.options, &term));
            return cx.notify();
        }
        self.found = Found::Waiting;
        cx.notify();
        cx.later(wait, move |this, cx| {
            if this.asked != asked {
                return;
            }
            let view = cx.weak_entity();
            let reply: MenuReply = Rc::new(move |found, cx| {
                let _ = view.update(cx, |this, cx| {
                    if this.asked == asked {
                        this.found = found.map_or(Found::Failed, Found::Options);
                        cx.notify();
                    }
                });
            });
            let (emit, source) = (this.emit.clone(), this.menu.source.clone());
            cx.defer(move |cx| emit.send(RowEvent::CardMenuOptions { source, term, reply }, cx));
        });
    }
}

/// The listed choices whose label holds `term`, whatever the case.
fn matching(options: &[(String, String)], term: &str) -> Vec<(String, String)> {
    let term = term.trim().to_lowercase();
    options.iter().filter(|(label, _)| term.is_empty() || label.to_lowercase().contains(&term)).cloned().collect()
}

impl Render for Choices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = |words: &'static str| {
            div().p(px(8.)).text_size(fs(13.)).text_color(rgb(style::MUTED)).child(readable(words)).into_any_element()
        };
        let rows: Vec<AnyElement> = match &self.found {
            Found::Waiting => vec![div().p(px(8.)).flex().justify_center().child(Spinner::new()).into_any_element()],
            Found::Failed => vec![note(t("card.menu_failed"))],
            Found::Options(options) if options.is_empty() => vec![note(t("card.menu_none"))],
            Found::Options(options) => options
                .iter()
                .enumerate()
                .map(|(at, (label, value))| {
                    let chosen = (label.clone(), value.clone());
                    div()
                        .id(("choice", at))
                        .pressable(Role::MenuItem)
                        .aria_label(label.clone())
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .truncate()
                        .text_size(fs(14.))
                        .cursor_pointer()
                        .hover(|row| row.bg(rgb(style::BORDER)))
                        .child(readable(label.clone()))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(Chosen(chosen.0.clone(), chosen.1.clone()))))
                        .into_any_element()
                })
                .collect(),
        };
        div().w(px(260.)).p(px(8.)).flex().flex_col().gap(px(6.)).child(Input::new(&self.search)).child(
            div()
                .id("choices")
                .max_h(px(300.))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .flex()
                .flex_col()
                .children(rows),
        )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_menu_is_searched_whatever_the_case() {
        let options = [("Paris".to_owned(), "p".to_owned()), ("Lyon".to_owned(), "l".to_owned())];
        assert_eq!(matching(&options, "").len(), 2);
        assert_eq!(matching(&options, " PAR "), [options[0].clone()]);
        assert!(matching(&options, "Nice").is_empty());
    }
}
