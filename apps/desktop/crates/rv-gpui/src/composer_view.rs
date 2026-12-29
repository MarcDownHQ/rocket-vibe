//! The composer on screen: what is scheduled, noted, quoted and staged, then
//! the field with its buttons, and the bar of formats.

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_desktop::i18n::{t, tf, tn};

use crate::assets::icon;
use crate::composer::{Composer, Note};
use crate::emoji_picker;
use crate::format::{self, Marks};
use crate::markdown_view::{BODY, Texts};
use crate::rows::{Emit, RowCx};
use crate::style::{self, fs, readable};
use crate::ui::{Pressable, icon_button, tip};
use crate::{attach, cards, scheduled, social};

/// A round pink-to-violet button.
fn round(id: &'static str, name: IconName, words: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .pressable(Role::Button)
        .aria_label(words)
        .flex_none()
        .size(px(44.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(style::accent_gradient(135.))
        .cursor_pointer()
        .hover(|button| button.opacity(0.88))
        .tooltip(tip(words))
        .child(icon(name).size(px(20.)).text_color(rgb(style::INK)))
}

/// Where a popover opens to leave the button clicked in sight.
fn above(event: &ClickEvent) -> Point<Pixels> {
    event.position() - point(px(0.), px(20.))
}

/// A bar above the field, a coloured line at its left.
fn bar(color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(12.))
        .pr(px(6.))
        .py(px(6.))
        .rounded(px(10.))
        .border_l(px(3.))
        .border_color(rgb(color))
        .bg(rgb(style::CARD))
}

fn bar_title(words: impl Into<SharedString>, color: u32) -> Div {
    div().truncate().text_size(fs(12.5)).font_weight(style::BOLD).text_color(rgb(color)).child(readable(words.into()))
}

impl Composer {
    /// Opens the scheduled list, when there is one.
    fn chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (scheduler, _) = self.scheduler.as_ref()?;
        let count = scheduler.read(cx).count();
        if count == 0 {
            return None;
        }
        let (words, scheduler) = (tn("scheduled.chip", count as i64), scheduler.clone());
        Some(
            div()
                .flex()
                .child(
                    div()
                        .id("scheduled-chip")
                        .pressable(Role::Button)
                        .aria_label(words.clone())
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(12.))
                        .py(px(4.))
                        .rounded_full()
                        .bg(rgb(style::CARD))
                        .border_1()
                        .border_color(rgb(style::BORDER))
                        .hover(|chip| chip.bg(rgb(style::BORDER)))
                        .cursor_pointer()
                        .text_size(fs(12.5))
                        .font_weight(style::BOLD)
                        .text_color(rgb(style::CYAN))
                        .tooltip(tip(t("scheduled.title")))
                        .child(icon(IconName::CalendarClock).size(px(14.)))
                        .child(readable(words))
                        .on_click(move |event, window, cx| {
                            scheduled::open_list(&scheduler, above(event), window, cx);
                        }),
                )
                .into_any_element(),
        )
    }

    fn note_bar(&self, note: &Note, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let texts = Texts::loose("private-note", self.chat.clone());
        let bodies = texts.bodies(&note.bodies, BODY, window, cx);
        let cards = match &note.row {
            Some((row, parsed)) => {
                let id = SharedString::from(row.id.clone());
                let row_cx = RowCx {
                    texts: Texts::loose(id.clone(), self.chat.clone()),
                    id,
                    chat: self.chat.clone(),
                    me: self.chat.as_ref().map(|chat| chat.info().user_id.clone()).unwrap_or_default(),
                    emit: Emit(self.note_rows.downgrade()),
                    selection: Default::default(),
                    kept: note.kept.clone(),
                };
                cards::below(row, parsed, &row_cx, window, cx)
            }
            None => Vec::new(),
        };
        bar(style::CYAN)
            .items_start()
            .child(
                div().flex_1().min_w_0().child(bar_title(t("command.only_you"), style::CYAN)).child(
                    div()
                        .id("private-note")
                        .max_h(px(140.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .children(bodies)
                        .children(cards),
                ),
            )
            .child(icon_button("note-off", IconName::X, t("actions.cancel")).on_click(cx.listener(|this, _, _, cx| {
                this.note = None;
                cx.notify();
            })))
            .into_any_element()
    }

    fn reply_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reply = self.reply.as_ref()?;
        let title = match reply.name.as_str() {
            // A quote gone since is named by the words saying so.
            name if name == t("quote.unavailable") => name.to_owned(),
            name => tf("composer.replying", &[("name", name)]),
        };
        Some(
            bar(style::VIOLET)
                .child(
                    div().flex_1().min_w_0().child(bar_title(title, style::VIOLET)).child(
                        div()
                            .truncate()
                            .text_size(fs(12.5))
                            .text_color(rgb(style::MUTED))
                            .child(readable(reply.preview.replace('\n', " "))),
                    ),
                )
                .child(
                    icon_button("reply-off", IconName::X, t("composer.cancel_reply"))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_reply(cx))),
                )
                .into_any_element(),
        )
    }

    /// Recording: how long, and Cancel or Stop.
    fn record_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let seconds = self.recorder.as_ref()?.elapsed().as_secs();
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .pl(px(18.))
                .pr(px(6.))
                .py(px(4.))
                .rounded(px(26.))
                .border_2()
                .border_color(rgb(style::PINK))
                .bg(rgb(style::CARD))
                .child(div().size(px(10.)).rounded_full().bg(rgb(style::ALERT)))
                .child(div().flex_1().text_size(fs(15.)).font_weight(style::BOLD).child(readable(format!(
                    "{}:{:02}",
                    seconds / 60,
                    seconds % 60
                ))))
                .child(
                    Button::new("record-cancel")
                        .ghost()
                        .label(t("voice.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_recording(cx))),
                )
                .child(
                    round("record-stop", IconName::Square, t("voice.stop"))
                        .on_click(cx.listener(|this, _, window, cx| this.finish_recording(window, cx))),
                )
                .into_any_element(),
        )
    }

    /// Buttons at one end of the field, level with its last line.
    fn tools(buttons: impl IntoIterator<Item = AnyElement>) -> Div {
        div().flex_none().h(px(44.)).flex().items_center().gap(px(4.)).children(buttons)
    }

    fn tool(id: &'static str, name: IconName, words: &'static str) -> Button {
        icon_button(id, name, words).text_color(rgb(style::MUTED))
    }

    /// The field does not hear of a clipboard that holds only files.
    #[cfg(target_os = "linux")]
    fn pasted_into(&self, cx: &mut Context<Self>) -> Div {
        let field = self.field.clone();
        div()
            .capture_action(cx.listener(|this, _: &gpui_kit::component::input::Paste, window, cx| {
                if this.takes_files() && cx.read_from_clipboard().is_none() {
                    this.paste_files(None, window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Middle, move |event, window, cx| {
                crate::primary::paste(field.clone(), event, window, cx);
            })
    }

    #[cfg(not(target_os = "linux"))]
    fn pasted_into(&self, _: &mut Context<Self>) -> Div {
        div()
    }

    fn field_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.field.read(cx).focus_handle(cx).is_focused(window);
        let this = cx.weak_entity();
        let field = Textarea::new(&self.field).appearance(false).aria_label(t("composer.placeholder")).on_paste(
            move |clipboard, window, cx| this.update(cx, |this, cx| this.paste(clipboard, window, cx)).unwrap_or(false),
        );
        let panel = self.completion_panel(window, cx);
        let attach = self.takes_files().then(|| {
            Self::tool("attach", IconName::Paperclip, t("attach.choose"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let place = this.place(cx);
                    let this = cx.weak_entity();
                    let done = move |picked, window: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| this.stage_in(&place, picked, window, cx));
                    };
                    attach::choose(done, window, cx);
                }))
                .into_any_element()
        });
        let social = self.social.clone().map(|target| {
            Self::tool("social", IconName::Sticker, t("social.share_something"))
                .on_click(move |event, window, cx| social::menu(above(event), target.clone(), window, cx))
                .into_any_element()
        });
        let emoji = Self::tool("emoji", IconName::FaceSlightlySmiling, t("composer.emoji"))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let custom = this.chat.as_ref().map(emoji_picker::custom_names).unwrap_or_default();
                let field = this.field.clone();
                let pick = move |picked: emoji_picker::Pick, window: &mut Window, cx: &mut App| {
                    field.update(cx, |field, cx| field.insert(picked.text(), window, cx));
                };
                let (at, chat) = (above(event), this.chat.clone());
                // Closed, the picker gives the focus back to the field.
                this.focus(window, cx);
                emoji_picker::open(at, Anchor::BottomRight, chat, custom, false, None, pick, window, cx);
            }))
            .into_any_element();
        let record = self.takes_files().then(|| {
            Self::tool("record", IconName::Mic, t("voice.record"))
                .on_click(cx.listener(|this, _, _, cx| this.start_recording(cx)))
                .into_any_element()
        });
        let toggle = div()
            .id("composer-formatting")
            .pressable(Role::Button)
            .aria_label(t("composer.formatting"))
            .aria_expanded(self.formatting)
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(fs(14.))
            .font_weight(style::SEMIBOLD)
            .text_color(rgb(if self.formatting { style::CYAN } else { style::MUTED }))
            .cursor_pointer()
            .tooltip(tip(t("composer.formatting")))
            .hover(|button| button.bg(rgb(style::RAISED)))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, window, cx| {
                this.formatting = !this.formatting;
                rv_desktop::set_show_formatting(this.formatting);
                this.focus(window, cx);
                cx.notify();
            }))
            .child("Aa");
        let before = Self::tools(attach.into_iter().chain(social).chain([toggle.into_any_element()]));
        let after = Self::tools([emoji].into_iter().chain(record));
        let editor = self.pasted_into(cx).min_w_0().py(px(2.)).child(field.text_size(fs(15.)));
        let (top, middle) = if self.formatting {
            let bar = format::toolbar(&self.field, Marks::Message).when(
                self.chat.as_ref().is_some_and(|chat| crate::translation::allowed(chat, &self.rid)),
                |bar| {
                    bar.child(
                        crate::translation::button("draft-translation", t("tr.translate"))
                            .tooltip(t("tr.draft"))
                            .disabled(self.text(cx).trim().is_empty())
                            .on_click(
                                cx.listener(|this, _, window, cx| crate::translation::draft::open(this, window, cx)),
                            ),
                    )
                },
            );
            let formats = div()
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(44.))
                .child(bar.h_full().track_scroll(&self.format_scroll))
                .child(Scrollbar::horizontal(&self.format_scroll).mode(ScrollbarMode::Always));
            (Some(editor.w_full().px(px(6.))), formats.into_any_element())
        } else {
            (None, editor.flex_1().py(px(6.)).into_any_element())
        };
        let pill = div()
            .relative()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pl(px(8.))
            .pr(px(5.))
            .py(px(5.))
            .rounded(px(22.))
            .border(px(1.5))
            .border_color(rgb(if focused { style::CYAN } else { style::BORDER }))
            .bg(rgb(style::CARD))
            .when(focused, |pill| {
                pill.shadow(vec![BoxShadow {
                    color: style::alpha(style::CYAN, 0.14),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(3.),
                    inset: false,
                }])
            })
            .children(top);
        let later = self.can_send_later(cx).then(|| {
            let this = cx.weak_entity();
            icon_button("send-later", IconName::ChevronUp, t("scheduled.send_later")).on_click(
                move |event, window, cx| {
                    let this = this.clone();
                    let choose = move |at, _: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| this.schedule(at, cx));
                    };
                    scheduled::menu(above(event), choose, window, cx);
                },
            )
        });
        let controls = div()
            .flex()
            .items_end()
            .gap(px(4.))
            .child(before)
            .child(middle)
            .child(after)
            .children(later.map(|later| div().h(px(44.)).flex().items_center().child(later)))
            .child(
                round("send", IconName::ArrowUp, t("composer.send"))
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            );
        pill.child(controls).children(panel).into_any_element()
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = self.note.take();
        let note_bar = note.as_ref().map(|note| self.note_bar(note, window, cx));
        self.note = note;
        let recording = self.record_bar(cx);
        let writing = recording.is_none().then(|| self.field_row(window, cx));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(14.))
            .pt(px(10.))
            .pb(px(12.))
            .children(self.chip(cx))
            .children(note_bar)
            .children(self.reply_bar(cx))
            .when(!self.staged.read(cx).is_empty(), |composer| composer.child(self.staged.clone()))
            .when(self.post, |composer| composer.child(Input::new(&self.subject)))
            .children(writing)
            .children(recording)
    }
}
