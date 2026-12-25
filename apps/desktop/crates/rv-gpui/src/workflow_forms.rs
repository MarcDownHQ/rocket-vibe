//! A form a workflow posted (RFC 0004): its card in the message, and the
//! dialog that answers it. The answered message comes back through sync and
//! its card then says who answered.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::component::Disableable;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::workflows::{self, FormAnswer, FormField, FormFieldKind, User, WorkflowForm};
use rv_core::store::MessageRow;
use rv_desktop::i18n::{t, tf};

use crate::cards::link_card;
use crate::kept;
use crate::rows::note;
use crate::social_card::pick;
use crate::style::{self, fs, readable};
use crate::ui::{self, Tasks, action_button};

/// The card: title, who answers, then "Answer", who answered, or that it expired.
pub fn card(session: &Arc<NativeSession>, row: &MessageRow, form: &WorkflowForm, me: &str) -> AnyElement {
    let audience = match &form.recipient {
        Some(user) => tf("workflows.form_for", &[("user", &user.username)]),
        None => t("workflows.form_anyone").to_owned(),
    };
    let now = chrono::Utc::now();
    let (session, room, message, asked) = (session.clone(), row.rid.clone(), row.id.clone(), form.clone());
    link_card()
        .id("form")
        .gap(px(4.))
        .child(
            div()
                .text_size(fs(14.))
                .line_height(fs(19.))
                .font_weight(style::BLACK)
                .text_color(rgb(style::TITLE))
                .child(readable(form.title.clone())),
        )
        .child(note(audience))
        .map(|card| {
            if let Some(by) = &form.answered_by {
                let name = if by.display_name.trim().is_empty() { &by.username } else { &by.display_name };
                let words = tf("workflows.form_answered_by", &[("name", name)]);
                card.child(div().text_size(fs(13.)).text_color(rgb(style::TEXT)).child(readable(words)))
            } else if !workflows::form_open(form, now) {
                card.child(note(t("workflows.form_expired")))
            } else if workflows::can_answer(form, me, now) {
                card.child(div().flex().mt(px(4.)).child(action_button("answer", t("workflows.form_answer")).on_click(
                    move |_, window, cx| {
                        open(session.clone(), &room, &message, asked.clone(), window, cx);
                    },
                )))
            } else {
                card
            }
        })
        .into_any_element()
}

/// How one field is filled.
enum Entry {
    Line(Entity<InputState>),
    Text(Entity<TextareaState>),
    /// One of the choices, or none.
    Choice(Option<String>),
    Several(Vec<String>),
    People {
        /// None while the room's members are read.
        people: Option<Result<Vec<User>, &'static str>>,
        /// Looks in the room's members; a field that lists its people needs none.
        search: Option<Entity<InputState>>,
        chosen: Vec<String>,
    },
}

/// What `kept` knows the answers to a message by.
fn kept_as(message: &str) -> String {
    format!("workflow {message}")
}

struct Form {
    session: Arc<NativeSession>,
    message: String,
    form: WorkflowForm,
    entries: Vec<Entry>,
    sending: bool,
    dialog: Option<DialogId>,
    scroll: ScrollHandle,
}

/// The answer dialog: the fields, then Submit. Closing it sends nothing.
fn open(session: Arc<NativeSession>, room: &str, message: &str, form: WorkflowForm, window: &mut Window, cx: &mut App) {
    let title = form.title.clone();
    let view = cx.new(|cx| {
        let entries: Vec<Entry> = form.fields.iter().map(|field| entry(field, &form, window, cx)).collect();
        for (at, entry) in entries.iter().enumerate() {
            match entry {
                Entry::Line(line) => kept::keep(&kept_as(message), &at.to_string(), line, window, cx),
                Entry::Text(text) => kept::keep(&kept_as(message), &at.to_string(), text, window, cx),
                _ => {}
            }
        }
        let mut view = Form {
            session,
            message: message.to_owned(),
            form,
            entries,
            sending: false,
            dialog: None,
            scroll: ScrollHandle::new(),
        };
        view.read_members(room, cx);
        view
    });
    let dialog = ui::dialog(title, 480., view.clone(), window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

fn entry(field: &FormField, form: &WorkflowForm, window: &mut Window, cx: &mut Context<Form>) -> Entry {
    match field.kind {
        FormFieldKind::Text | FormFieldKind::Number => Entry::Line(cx.new(|cx| InputState::new(window, cx))),
        FormFieldKind::LongText => Entry::Text(cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 10))),
        FormFieldKind::Choice if field.multiple => Entry::Several(Vec::new()),
        // As the first choice is the one shown when an answer is needed.
        FormFieldKind::Choice => Entry::Choice(field.options.first().cloned().filter(|_| field.required)),
        FormFieldKind::Person => {
            let people = workflows::field_people(form, field);
            let search = people.is_none().then(|| {
                let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("workflows.people_search")));
                cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                search
            });
            Entry::People { people: people.map(Ok), search, chosen: Vec::new() }
        }
    }
}

fn label(field: &FormField) -> String {
    if field.required { format!("{} *", field.label) } else { field.label.clone() }
}

/// The people whose name or username holds what was typed.
fn found<'a>(people: &'a [User], typed: &str) -> Vec<&'a User> {
    let typed = typed.trim().to_lowercase();
    let named = |user: &User| format!("{} {}", workflows::person_name(user), user.username).to_lowercase();
    people.iter().filter(|user| typed.is_empty() || named(user).contains(&typed)).collect()
}

fn toggled(chosen: &mut Vec<String>, value: &str, several: bool) {
    let was = chosen.iter().any(|one| one == value);
    if several {
        chosen.retain(|one| one != value);
    } else {
        chosen.clear();
    }
    if !was || !several {
        chosen.push(value.to_owned());
    }
}

impl Form {
    fn read_members(&mut self, room: &str, cx: &mut Context<Self>) {
        let waits = |entry: &Entry| matches!(entry, Entry::People { people: None, .. });
        if !self.entries.iter().any(waits) {
            return;
        }
        let (session, room) = (self.session.clone(), room.to_owned());
        cx.work(async move { session.form_members(&room).await }, |this: &mut Self, members, cx| {
            // Said, not an empty list that reads as "nobody".
            let members = members.map_err(|error| workflows::failure_key(&error));
            for entry in &mut this.entries {
                if let Entry::People { people: people @ None, .. } = entry {
                    *people = Some(members.clone());
                }
            }
            cx.notify();
        });
    }

    fn answers(&self, cx: &App) -> BTreeMap<String, FormAnswer> {
        let read = |entry: &Entry| match entry {
            Entry::Line(line) => FormAnswer::One(line.read(cx).value().to_string()),
            Entry::Text(text) => FormAnswer::One(text.read(cx).value().to_string()),
            Entry::Choice(choice) => FormAnswer::One(choice.clone().unwrap_or_default()),
            Entry::Several(chosen) | Entry::People { chosen, .. } => FormAnswer::Many(chosen.clone()),
        };
        self.form.fields.iter().zip(&self.entries).map(|(field, entry)| (field.id.clone(), read(entry))).collect()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, message, answers) = (self.session.clone(), self.message.clone(), self.answers(cx));
        self.sending = true;
        cx.notify();
        cx.work_in(
            window,
            async move { session.answer_form(&message, &answers).await },
            |this: &mut Self, sent, window, cx| {
                this.sending = false;
                cx.notify();
                match sent {
                    Ok(()) => {
                        kept::forget(&kept_as(&this.message), cx);
                        if let Some(dialog) = this.dialog.take() {
                            window.close_dialog_by_id(dialog, cx);
                        }
                    }
                    Err(error) => ui::toast(t(workflows::failure_key(&error)), window, cx),
                }
            },
        );
    }

    fn field(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let field = &self.form.fields[at];
        let rows = match &self.entries[at] {
            Entry::Line(line) => vec![Input::new(line).aria_label(label(field)).into_any_element()],
            Entry::Text(text) => vec![Textarea::new(text).aria_label(label(field)).into_any_element()],
            Entry::Choice(choice) => {
                let none = (!field.required).then(|| (None, t("workflows.form_choose").to_owned()));
                let options = field.options.iter().map(|option| (Some(option.clone()), option.clone()));
                none.into_iter()
                    .chain(options)
                    .enumerate()
                    .map(|(row, (value, words))| {
                        pick(("choice", row), words, None, *choice == value, false, false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.entries[at] = Entry::Choice(value.clone());
                                cx.notify();
                            }))
                            .into_any_element()
                    })
                    .collect()
            }
            Entry::Several(chosen) => field
                .options
                .iter()
                .enumerate()
                .map(|(row, option)| {
                    let value = option.clone();
                    pick(("choice", row), option.clone(), None, chosen.contains(option), true, false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Entry::Several(chosen) = &mut this.entries[at] {
                                toggled(chosen, &value, true);
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect(),
            Entry::People { people, search, chosen } => {
                let typed = search.as_ref().map(|search| search.read(cx).value().to_string()).unwrap_or_default();
                let mut rows: Vec<AnyElement> =
                    search.iter().map(|search| Input::new(search).into_any_element()).collect();
                match people {
                    None => rows.push(note(t("file.loading")).into_any_element()),
                    Some(Err(key)) => rows.push(note(t(key)).text_color(rgb(style::DANGER)).into_any_element()),
                    Some(Ok(people)) => rows.extend(found(people, &typed).into_iter().map(|user| {
                        let (id, several) = (user.id.clone(), field.multiple);
                        let detail = Some(format!("@{}", user.username));
                        let name = workflows::person_name(user);
                        let on = chosen.contains(&user.id);
                        pick(SharedString::from(user.id.clone()), name, detail, on, several, false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Entry::People { chosen, .. } = &mut this.entries[at] {
                                    toggled(chosen, &id, several);
                                }
                                cx.notify();
                            }))
                            .into_any_element()
                    })),
                }
                rows
            }
        };
        div()
            .id(("field", at))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(fs(12.5))
                    .font_weight(style::BOLD)
                    .text_color(rgb(style::MUTED))
                    .child(readable(label(field))),
            )
            .children(rows)
            .into_any_element()
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fields: Vec<AnyElement> = (0..self.form.fields.len()).map(|at| self.field(at, cx)).collect();
        div()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .id("fields")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .children(fields),
            )
            .child(
                div().flex_none().flex().justify_end().child(
                    Button::new("submit")
                        .primary()
                        .label(t("workflows.form_submit"))
                        .loading(self.sending)
                        .disabled(self.sending)
                        .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_choice_is_alone_unless_several_are_allowed() {
        let mut one = vec!["a".to_owned()];
        toggled(&mut one, "b", false);
        assert_eq!(one, ["b"]);
        toggled(&mut one, "b", false);
        assert_eq!(one, ["b"]);
        toggled(&mut one, "c", true);
        assert_eq!(one, ["b", "c"]);
        toggled(&mut one, "b", true);
        assert_eq!(one, ["c"]);
    }
}
