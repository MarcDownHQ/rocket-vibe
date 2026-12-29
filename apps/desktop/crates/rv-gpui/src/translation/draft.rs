use super::{Settings, Translation, account, allowed, available, book, button, experimental, note, service, ui};
use crate::{
    composer::Composer,
    style::{self, readable},
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_desktop::{i18n::t, on_tokio};
use std::rc::{Rc, Weak};

pub fn open(composer: &Composer, window: &mut Window, cx: &mut Context<Composer>) {
    let Some(chat) = composer.chat.as_ref() else { return };
    let original = composer.text(cx);
    if original.trim().is_empty() || !allowed(chat, &composer.rid) {
        return;
    }
    let owner = account(chat.info());
    let room = composer.rid.clone();
    let binding = Rc::downgrade(&composer.draft_binding);
    let editor = cx.weak_entity();
    let handle = window.window_handle();
    book(cx).update(cx, |book, cx| {
        book.load(owner.clone(), cx, move |_, settings, cx| {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    if binding.upgrade().is_none() {
                        return;
                    }
                    if settings.provider == "off" {
                        ui::notice(t("tr.draft"), t("tr.setup"), t("tr.cancel"), window, cx);
                        return;
                    }
                    let review = cx.new(|cx| {
                        let code = settings.draft_target(&room).to_owned();
                        let target = cx.new(|cx| InputState::new(window, cx).default_value(code));
                        cx.subscribe(&target, |this: &mut Review, _, event: &InputEvent, cx| {
                            if matches!(event, InputEvent::Change) {
                                this.result = None;
                                this.failed = false;
                                cx.notify();
                            }
                        })
                        .detach();
                        Review {
                            owner,
                            binding,
                            editor,
                            original,
                            settings,
                            target,
                            result: None,
                            pending: false,
                            failed: false,
                        }
                    });
                    ui::dialog(t("tr.draft"), 480., review, window, cx);
                });
            });
        });
    });
}

struct Review {
    owner: String,
    binding: Weak<()>,
    editor: WeakEntity<Composer>,
    original: String,
    settings: Settings,
    target: Entity<InputState>,
    result: Option<(Translation, Translation)>,
    pending: bool,
    failed: bool,
}

impl Review {
    fn current(&self, cx: &App) -> bool {
        let Some(editor) = self.editor.upgrade() else { return false };
        let editor = editor.read(cx);
        self.binding.upgrade().is_some()
            && editor.text(cx) == self.original
            && editor.chat.as_ref().is_some_and(|chat| allowed(chat, &editor.rid))
            && cx
                .try_global::<super::Shared>()
                .and_then(|b| b.0.read(cx).settings(&self.owner))
                .is_some_and(|p| available(p.clone(), experimental::enabled()) == self.settings)
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        self.result = None;
        self.pending = true;
        self.failed = false;
        cx.notify();
        let mut request = self.settings.clone();
        request.target = self.target.read(cx).value().trim().to_lowercase();
        let original = self.original.clone();
        cx.spawn(async move |this, cx| {
            let result = request
                .round_trip(&original, async |settings, text| {
                    if !this.read_with(&*cx, |review, cx| review.current(cx)).unwrap_or(false) {
                        return None;
                    }
                    on_tokio(async move { settings.translate(&text, experimental::enabled()).await }).await
                })
                .await;
            let _ = this.update(cx, |review, cx| {
                review.pending = false;
                review.result = result.filter(|_| review.current(cx));
                review.failed = review.result.is_none();
                cx.notify();
            });
        })
        .detach();
    }

    fn apply(&self, window: &mut Window, cx: &mut App) {
        if self.current(cx)
            && let Some((forward, _)) = &self.result
        {
            let _ = self.editor.update(cx, |editor, cx| editor.set_text(&forward.text, window, cx));
        }
        window.close_dialog(cx);
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("review-draft")
            .flex()
            .flex_col()
            .gap(px(10.))
            .overflow_y_scroll()
            .child(note(format!("{} · {}", service(&self.settings.provider), t("tr.draftNotice"))))
            .child(note(t("tr.target")))
            .child(Input::new(&self.target).aria_label(t("tr.target")).disabled(self.pending))
            .child(
                button("preview", t(if self.pending { "tr.loading" } else { "tr.translate" }))
                    .loading(self.pending)
                    .disabled(self.pending)
                    .on_click(cx.listener(|this, _, _, cx| this.preview(cx))),
            )
            .child(note(t("tr.original")))
            .child(readable(self.original.clone()))
            .when(self.failed, |view| view.child(note(t("tr.unverified"))))
            .when_some(self.result.as_ref(), |view, (forward, back)| {
                view.child(note(format!("{} → {}", forward.source, forward.target)))
                    .child(
                        div()
                            .rounded_md()
                            .bg(rgb(style::RAISED))
                            .p(px(10.))
                            .text_color(rgb(style::TITLE))
                            .child(readable(forward.text.clone())),
                    )
                    .child(note(format!("{} · {} → {}", t("tr.back"), forward.target, forward.source)))
                    .child(readable(back.text.clone()))
                    .child(
                        button("use", t("tr.use")).on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    )
            })
    }
}
