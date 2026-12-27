use super::{Book, Chat, Output, Settings, account, allowed, available, book, experimental, service, stops, ui};
use crate::native_form as form;
use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use rv_core::translation::language;
use rv_desktop::i18n::t;

pub fn room_controls(chat: Chat, room: &str, cx: &mut App) -> Option<AnyView> {
    if !allowed(&chat, room) {
        return None;
    }
    let (owner, room, book) = (account(chat.info()), room.to_owned(), book(cx));
    let view = cx.new(|cx| {
        cx.observe(&book, |_, _, cx| cx.notify()).detach();
        RoomRules { chat, owner: owner.clone(), room, book: book.clone(), saving: false }
    });
    book.update(cx, |book, cx| book.load(owner, cx, |_, _, cx| cx.notify()));
    Some(view.into())
}

struct RoomRules {
    chat: Chat,
    owner: String,
    room: String,
    book: Entity<Book>,
    saving: bool,
}

impl RoomRules {
    fn change(&mut self, expected: Settings, source: Option<String>, window: &Window, cx: &mut Context<Self>) {
        if self.saving || !allowed(&self.chat, &self.room) {
            return;
        }
        let room = self.room.clone();
        let edit = move |settings: &mut Settings| {
            if *settings != expected {
                return false;
            }
            if let Some(source) = source {
                settings.rules.insert(room, source);
                true
            } else {
                settings.rules.remove(&room).is_some()
            }
        };
        self.saving = true;
        cx.notify();
        let (this, handle) = (cx.weak_entity(), window.window_handle());
        let done = move |saved: bool, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                cx.notify();
            });
            if !saved {
                let _ = handle.update(cx, |_, window, cx| ui::toast(t("tr.failed"), window, cx));
            }
        };
        self.book.update(cx, |book, cx| book.change(self.owner.clone(), cx, edit, done));
    }

    fn setup(&self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        let answers = &self.book.read(cx).answers;
        let sources = answers.iter().filter_map(|(message, result)| {
            if message.owner == self.owner
                && message.room == self.room
                && let Output::Ready(done) = result
            {
                return Some(done.source.as_str());
            }
            None
        });
        let suggested = suggested_source(sources, &settings.target);
        let parent = cx.entity();
        let setup = cx.new(|cx| {
            let source = cx.new(|cx| InputState::new(window, cx).default_value(suggested.unwrap_or_default()));
            cx.subscribe(&source, |_, _, _: &InputEvent, cx| cx.notify()).detach();
            Setup { parent: parent.downgrade(), source, settings }
        });
        form::over(&parent, t("tr.auto"), 400., &setup, window, cx);
    }
}

impl Render for RoomRules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let book = self.book.read(cx);
        let Some(settings) = book.settings(&self.owner) else { return div() };
        if !allowed(&self.chat, &self.room) {
            return div();
        }
        let settings = available(settings.clone(), experimental::enabled());
        let acting = settings.actions.iter().filter(|(_, action)| action.rules.contains_key(&self.room));
        let acting = acting.map(|(name, _)| stops(&self.owner, name, Some(&self.room)));
        let group = div().flex().flex_col().gap(px(6.)).children(acting);
        if settings.provider == "off" {
            return group;
        }
        let shown = book.shown(&self.owner, &self.room);
        let visibility = form::switch(
            "show-translations",
            t("tr.showAll"),
            if shown { "" } else { t("tr.paused") },
            shown,
            cx.listener(|this, on: &bool, _, cx| {
                this.book.update(cx, |book, cx| book.show(&this.owner, &this.room, *on, cx));
            }),
        );
        let source = settings.rules.get(&self.room);
        let subtitle = source.map_or_else(
            || t("tr.off").to_owned(),
            |lang| format!("{lang} → {} · {}", settings.target, service(&settings.provider)),
        );
        let active = source.is_some();
        let label = t(if active { "tr.end" } else { "tr.start" });
        let button = form::button(
            "auto-translate",
            label,
            !self.saving,
            cx.listener(move |this, _, window, cx| {
                if active {
                    this.change(settings.clone(), None, window, cx);
                } else {
                    this.setup(settings.clone(), window, cx);
                }
            }),
        );
        group.child(visibility).child(form::row(t("tr.auto"), subtitle).child(button))
    }
}

fn suggested_source<'a>(sources: impl Iterator<Item = &'a str>, target: &str) -> Option<String> {
    let mut eligible = sources.filter_map(|value| source_language(value, target));
    let first = eligible.next()?;
    eligible.all(|source| source == first).then_some(first)
}

fn source_language(value: &str, target: &str) -> Option<String> {
    let source = value.trim().to_lowercase();
    (language(&source) && !source.eq_ignore_ascii_case(target)).then_some(source)
}

struct Setup {
    parent: WeakEntity<RoomRules>,
    source: Entity<InputState>,
    settings: Settings,
}

impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let source = source_language(&self.source.read(cx).value(), &self.settings.target);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(form::note(format!("{} · {}", service(&self.settings.provider), t("tr.notice"))))
            .child(form::note(t("tr.source")))
            .child(Input::new(&self.source).aria_label(t("tr.source")))
            .child(form::row(t("tr.into"), self.settings.target.clone()))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(form::button("cancel", t("tr.cancel"), true, |_, window, cx| window.close_dialog(cx)))
                    .child(form::button(
                        "enable",
                        t("tr.enable"),
                        source.is_some(),
                        cx.listener(move |this, _, window, cx| {
                            let Some(source) = source.clone() else { return };
                            let _ = this.parent.update(cx, |parent, cx| {
                                parent.change(this.settings.clone(), Some(source), window, cx)
                            });
                            window.close_dialog(cx);
                        }),
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{source_language, suggested_source};
    use core::prelude::v1::test;

    #[test]
    fn only_suggest_a_source_when_eligible_translations_agree() {
        let sources = ["fr", "EN", "FR", "und"];
        assert_eq!(suggested_source(sources.into_iter(), "en").as_deref(), Some("fr"));
        assert_eq!(suggested_source(["fr", "de"].into_iter(), "en"), None);
        assert_eq!(suggested_source(["en", "und"].into_iter(), "en"), None);
    }

    #[test]
    fn a_source_must_be_a_known_code_other_than_the_target() {
        assert_eq!(source_language(" FR ", "en").as_deref(), Some("fr"));
        for invalid in ["", "UND", "French", " en "] {
            assert_eq!(source_language(invalid, "EN"), None);
        }
    }
}
