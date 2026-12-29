//! Starting a Rocket.Chat discussion: a room of its own, born from the open
//! room (and from one of its messages, left unchanged), which the room then
//! announces with a card.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::*;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;

use crate::{kept, panels};

type Created = Rc<dyn Fn(Option<&str>, &mut Window, &mut App)>;

struct NewDiscussion {
    session: Arc<Session>,
    rid: String,
    /// The message it starts from.
    source: Option<String>,
    /// What `kept` knows it by.
    form: String,
    name: Entity<InputState>,
    first: Entity<TextareaState>,
    busy: bool,
    dialog: Option<DialogId>,
    created: Created,
}

/// A name (required, suggested from the message's first line) and an optional
/// first message. Create makes the discussion, which the store already lists
/// when `created` gets its rid; a refusal is None, and the dialog stays with
/// what was typed.
pub fn create(
    session: Arc<Session>,
    rid: &str,
    source: Option<&MessageRow>,
    created: impl Fn(Option<&str>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let suggested = rv_core::actions::suggested_discussion_name(source.and_then(|row| row.text.as_deref()));
    let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("discussion.name")).default_value(suggested));
    let first = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 8));
    let form = format!("discussion {rid} {}", source.map(|row| row.id.as_str()).unwrap_or_default());
    kept::keep(&form, "name", &name, window, cx);
    kept::keep(&form, "first", &first, window, cx);
    let view = cx.new(|cx| {
        cx.subscribe_in(&name, window, |this: &mut NewDiscussion, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        NewDiscussion {
            session,
            rid: rid.to_owned(),
            source: source.map(|row| row.id.clone()),
            form,
            name: name.clone(),
            first,
            busy: false,
            dialog: None,
            created: Rc::new(created),
        }
    });
    let dialog = panels::open(t("discussion.new"), 420., view.clone(), &name, window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

impl NewDiscussion {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.name.read(cx).value().trim().to_owned();
        if title.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let reply = self.first.read(cx).value().trim().to_owned();
        let (session, rid, source) = (self.session.clone(), self.rid.clone(), self.source.clone());
        let (created, dialog, view) = (self.created.clone(), self.dialog, cx.weak_entity());
        let form = self.form.clone();
        // The discussion made opens even when its dialog was closed meanwhile.
        window
            .spawn(cx, async move |cx| {
                let made = on_tokio(async move {
                    let reply = (!reply.is_empty()).then_some(reply);
                    session.create_discussion(&rid, &title, source.as_deref(), reply.as_deref()).await
                })
                .await;
                let _ = cx.update(|window, cx| match made {
                    Ok(rid) => {
                        kept::forget(&form, cx);
                        if let Some(dialog) = dialog {
                            window.close_dialog_by_id(dialog, cx);
                        }
                        created(Some(&rid), window, cx);
                    }
                    Err(error) => {
                        eprintln!("Discussion not created: {error}");
                        let _ = view.update(cx, |view, cx| {
                            view.busy = false;
                            cx.notify();
                        });
                        created(None, window, cx);
                    }
                });
            })
            .detach();
    }
}

impl Render for NewDiscussion {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.name.read(cx).value().trim().is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(panels::heading(t("discussion.name")))
            .child(Input::new(&self.name).aria_label(t("discussion.name")))
            .child(panels::heading(t("discussion.first_message")))
            .child(Textarea::new(&self.first).aria_label(t("discussion.first_message")))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.))
                    .mt(px(6.))
                    .child(
                        Button::new("cancel")
                            .label(t("actions.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("create")
                            .primary()
                            .label(t("discussion.create"))
                            .disabled(empty || self.busy)
                            .loading(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
