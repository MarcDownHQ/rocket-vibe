//! What the dialogs that list things share: their search field, their
//! tabs, a message found, and what stands there when there is none.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::markdown;
use rv_core::provider::Chat;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;

use crate::assets::icon;
use crate::markdown_view::{BODY, Texts};
use crate::rich::{self, Body};
use crate::rows::local;
use crate::style::{self, Sans, fs, readable};
use crate::ui::{self, Pressable};

/// Goes to what a row names, once its dialog closed.
pub type Go = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Opens a dialog on `view`, the keyboard in `field`.
pub fn open(
    title: impl Into<SharedString>,
    width: f32,
    view: impl Into<AnyView>,
    field: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let id = ui::dialog(title, width, view, window, cx);
    field.update(cx, |field, cx| field.focus(window, cx));
    id
}

pub fn field(placeholder: &'static str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

pub fn search_box(field: &Entity<InputState>, label: &'static str) -> impl IntoElement {
    div().flex_none().child(
        Input::new(field)
            .aria_label(label)
            .prefix(icon(IconName::Search).size(px(15.)).text_color(rgb(style::MUTED)))
            .cleanable(true),
    )
}

/// The column of a dialog, `height` high where the window has the room.
pub fn column(height: f32) -> Div {
    div().h(px(height)).min_h_0().flex().flex_col().gap(px(10.)).sans().text_color(rgb(style::TITLE))
}

/// The part of a dialog that scrolls.
pub fn scroll(id: &'static str, handle: &ScrollHandle, content: impl IntoElement) -> impl IntoElement {
    div()
        .flex_1()
        .min_h_0()
        .relative()
        // The scrollbar stands in the dialog's margin, off what it scrolls.
        .mr(px(-12.))
        .child(div().id(id).size_full().pr(px(12.)).track_scroll(handle).overflow_y_scroll().child(content))
        .vertical_scrollbar(handle)
}

/// Whether what scrolls is at its end, or so near that more should come.
pub fn near_end(handle: &ScrollHandle) -> bool {
    let hidden = handle.max_offset().y;
    handle.bounds().size.height > px(0.) && hidden + handle.offset().y < px(80.)
}

pub fn sub(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(14.)).text_color(rgb(style::MUTED)).child(readable(text.into()))
}

pub fn hint(text: impl Into<SharedString>) -> Div {
    sub(text).text_center().py(px(14.))
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(15.)).font_weight(style::BOLD).mt(px(6.)).child(readable(text.into()))
}

pub fn loading() -> Div {
    div().w_full().py(px(28.)).flex().justify_center().child(Spinner::new().large().color(rgb(style::MUTED).into()))
}

/// A picture and a few words where a list would be.
pub fn blank(name: IconName, text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .flex_1()
        .py(px(48.))
        .px(px(20.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .child(icon(name).size(px(52.)).text_color(rgb(style::DIM)))
        .child(
            div()
                .text_center()
                .font_family(style::DISPLAY)
                .font_weight(style::BLACK)
                .text_size(fs(20.))
                .child(readable(text.into())),
        )
}

/// Nothing could be read; `retry` asks again.
pub fn failed(retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    blank(IconName::TriangleAlert, t("info.failed"))
        .child(ui::action_button("retry", t("native.retry")).on_click(retry))
}

/// The box a list of rows stands in.
pub fn boxed() -> Div {
    div().w_full().rounded(px(14.)).overflow_hidden().bg(rgb(style::CARD)).border_1().border_color(rgb(style::BORDER))
}

/// The tabs at the top of a dialog.
pub fn tabs(
    names: Vec<(&'static str, Option<IconName>, SharedString)>,
    selected: usize,
    pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    div().flex_none().w_full().flex().p(px(3.)).gap(px(3.)).rounded(px(12.)).bg(rgb(style::CARD)).children(
        names.into_iter().enumerate().map(move |(at, (id, picture, name))| {
            let pick = pick.clone();
            div()
                .id(id)
                .pressable(Role::Tab)
                .aria_label(name.clone())
                .aria_selected(at == selected)
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .py(px(6.))
                .rounded(px(10.))
                .cursor_pointer()
                .text_size(fs(13.5))
                .font_weight(style::BOLD)
                .text_color(rgb(if at == selected { style::TITLE } else { style::MUTED }))
                .map(|tab| {
                    if at == selected {
                        tab.bg(rgb(style::BORDER))
                    } else {
                        tab.hover(|tab| tab.text_color(rgb(style::TITLE)))
                    }
                })
                .children(picture.map(|picture| icon(picture).size(px(15.))))
                .child(div().truncate().child(readable(name)))
                .on_click(move |_, window, cx| pick(at, window, cx))
        }),
    )
}

/// A message's words outside its room: `me` finds my mentions in them.
pub fn words(row: &MessageRow, md: Option<&str>, me: &str, chat: Option<&Chat>) -> Vec<Body> {
    said(md, row.text.as_deref(), me, chat)
}

/// Markdown read once, to be drawn at each frame.
pub fn said(md: Option<&str>, text: Option<&str>, me: &str, chat: Option<&Chat>) -> Vec<Body> {
    let blocks = markdown::render(md, text, &markdown::Context { me, names: None });
    rich::bodies(&blocks, &|code| Texts::knows(chat, code))
}

pub fn date(ts: i64) -> SharedString {
    local(ts).format("%d/%m/%Y %H:%M").to_string().into()
}

/// A message found: where it is, who wrote it and when, its words.
pub struct Hit {
    pub id: SharedString,
    pub place: Option<SharedString>,
    pub head: SharedString,
    pub aside: Option<SharedString>,
    pub date: SharedString,
    pub bodies: Vec<Body>,
    pub unread: bool,
}

impl Hit {
    pub fn draw(
        &self,
        chat: Option<&Chat>,
        open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        entry(self.id.clone(), self.head.clone(), open)
            .children(self.place.clone().map(place))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(author(self.head.clone()).when(self.unread, |head| head.text_color(rgb(style::YELLOW))))
                    .children(self.aside.clone().map(small))
                    .child(small(self.date.clone())),
            )
            .children(Texts::loose(self.id.clone(), chat.cloned()).bodies(&self.bodies, BODY, window, cx))
    }
}

/// A row of a list that goes somewhere.
pub fn entry(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .pressable(Role::Button)
        .aria_label(label.into())
        .w_full()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(8.))
        .py(px(8.))
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|row| row.bg(style::alpha(style::RAISED, 0.8)))
        .on_click(open)
}

pub fn author(name: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().text_size(fs(13.5)).font_weight(style::BLACK).child(readable(name.into()))
}

pub fn small(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(fs(11.))
        .font_weight(style::SEMIBOLD)
        .text_color(rgb(style::FAINT))
        .child(readable(text.into()))
}

/// Where an entry is: a room's name, cut to the width.
pub fn place(name: SharedString) -> Div {
    div().truncate().text_size(fs(11.5)).text_color(rgb(style::MUTED)).child(readable(name))
}

/// A small capsule that is on or off.
pub fn chip(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let name: SharedString = name.into();
    div()
        .id(id)
        .pressable(Role::Button)
        .aria_label(name.clone())
        .aria_selected(on)
        .flex_none()
        .px(px(10.))
        .py(px(4.))
        .rounded_full()
        .cursor_pointer()
        .text_size(fs(12.))
        .font_weight(style::BOLD)
        .text_color(rgb(if on { style::TITLE } else { style::MUTED }))
        .map(|chip| if on { chip.bg(rgb(style::BORDER)) } else { chip.hover(|chip| chip.bg(rgb(style::RAISED))) })
        .child(readable(name))
}

/// The centred button under a list that has more.
pub fn more(busy: bool, load: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    div()
        .flex()
        .justify_center()
        .py(px(10.))
        .child(ui::busy(Button::new("more").label(t("threads.more")), busy).on_click(load))
}

/// A row of settings: a name, what it means, and its control.
pub fn setting(name: impl Into<SharedString>, why: Option<&'static str>, control: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(fs(14.)).font_weight(style::SEMIBOLD).child(readable(name.into())))
                .children(why.map(|why| div().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(why)))),
        )
        .child(control)
}

pub fn line() -> Div {
    div().w_full().h(px(1.)).bg(rgb(style::BORDER))
}

/// The centred lines at the top of what a room or a person's dialog says.
pub fn centered(text: impl Into<SharedString>) -> Div {
    sub(text).w_full().text_center()
}

pub fn title(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .text_center()
        .font_family(style::DISPLAY)
        .font_weight(style::BLACK)
        .text_size(fs(24.))
        .line_height(fs(32.))
        .child(readable(text.into()))
}

/// The name of what follows.
pub fn section(text: impl Into<SharedString>) -> Div {
    div()
        .mt(px(8.))
        .text_size(fs(11.5))
        .font_weight(style::BLACK)
        .text_color(rgb(style::MUTED))
        .child(readable(text.into()))
}

/// A value picked in a menu, under a button that shows it.
pub fn choice(
    id: &'static str,
    label: &'static str,
    names: Vec<SharedString>,
    selected: usize,
    enabled: bool,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let pick = Rc::new(pick);
    let shown = names.get(selected).cloned().unwrap_or_default();
    div()
        .id(id)
        .role(Role::ComboBox)
        .aria_label(format!("{label}: {shown}"))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(9.))
        .text_size(fs(13.5))
        .when(!enabled, |button| button.opacity(0.5))
        .when(enabled, |button| {
            button.cursor_pointer().hover(|button| button.bg(rgb(style::BORDER))).on_click(move |event, window, cx| {
                let items = names.iter().enumerate().map(|(at, name)| {
                    let (pick, on) = (pick.clone(), at == selected);
                    ui::MenuItem::led(
                        move || {
                            div()
                                .size(px(16.))
                                .when(on, |lead| lead.child(icon(IconName::Check).size(px(16.))))
                                .into_any_element()
                        },
                        name.clone(),
                        move |window, cx| pick(at, window, cx),
                    )
                });
                ui::menu(event.position(), items.collect(), window, cx);
            })
        })
        .child(readable(shown))
        .child(icon(IconName::ChevronDown).size(px(14.)).text_color(rgb(style::MUTED)))
}
