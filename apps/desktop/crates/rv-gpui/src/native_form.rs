//! The parts the dialogs of a Vibez account are made of.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_desktop::i18n::t;

use crate::style::{self, fs, readable};
use crate::ui;

/// The scrolling body of a dialog.
pub fn body(id: &'static str) -> Stateful<Div> {
    div().id(id).role(Role::ScrollView).flex().flex_col().gap(px(10.)).p(px(2.)).overflow_y_scroll()
}

pub fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_center()
        .text_size(fs(20.))
        .font_weight(style::BLACK)
        .text_color(rgb(style::TITLE))
        .child(readable(text.into()))
}

pub fn section(text: impl Into<SharedString>) -> Div {
    div()
        .pt(px(8.))
        .text_size(fs(13.))
        .font_weight(style::BOLD)
        .text_color(rgb(style::MUTED))
        .child(readable(text.into()))
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(14.)).text_color(rgb(style::NAME)).child(readable(text.into()))
}

pub fn failure(text: impl Into<SharedString>) -> Div {
    note(text).text_color(rgb(style::DANGER))
}

/// A framed row: what it is, a smaller line under it, and what it holds.
#[track_caller]
pub fn row(title: impl Into<SharedString>, subtitle: impl Into<SharedString>) -> Stateful<Div> {
    let (title, subtitle): (SharedString, SharedString) = (title.into(), subtitle.into());
    let place = ElementId::CodeLocation(*std::panic::Location::caller());
    let id = ElementId::NamedChild(std::sync::Arc::new(place), format!("{title}\n{subtitle}").into());
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(rgb(style::RAISED))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(fs(14.)).text_color(rgb(style::TITLE)).child(readable(title)))
                .when(!subtitle.is_empty(), |text| {
                    text.child(div().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(subtitle)))
                }),
        )
}

pub fn switch(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    on: bool,
    toggled: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    row(title, subtitle).child(Switch::new(id).accessibility_label(title).checked(on).on_click(toggled))
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id).label(label).disabled(!enabled).on_click(run)
}

/// Opens `view` over a dialog, and closes it when that dialog goes.
pub fn over<P: 'static, V: Render>(
    parent: &Entity<P>,
    title: impl Into<SharedString>,
    width: f32,
    view: &Entity<V>,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let id = ui::dialog(title, width, view.clone(), window, cx);
    let handle = window.window_handle();
    let closing = id;
    cx.observe_release(parent, move |_, cx| {
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| window.close_dialog_by_id(closing, cx));
        });
    })
    .detach();
    id
}

/// Something long to compare or to copy: a fingerprint, a code.
pub fn value(id: &'static str, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    let copied = text.clone();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(rgb(style::RAISED))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_size(fs(14.)).text_color(rgb(style::TITLE)).child(readable(title.into())))
                .when(!text.is_empty(), |field| {
                    field.child(
                        div()
                            .text_size(fs(12.))
                            .font_family(style::mono())
                            .text_color(rgb(style::MUTED))
                            .child(readable(text.clone())),
                    )
                }),
        )
        .when(!text.is_empty(), |field| {
            field.child(ui::icon_button(id, IconName::Copy, t("actions.copy")).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
            }))
        })
}

/// A day, and its time when asked, the way the user's language writes them.
pub fn date(seconds: u64, time: bool) -> Option<String> {
    let at = chrono::DateTime::from_timestamp(i64::try_from(seconds).ok()?, 0)?.with_timezone(&chrono::Local);
    let format = if time { "%x %X" } else { "%x" };
    Some(at.format_localized(format, rv_desktop::i18n::locale()).to_string())
}
