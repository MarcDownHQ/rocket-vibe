//! A room's name and, on Rocket.Chat, its topic, description, announcement
//! and read-only flag, edited from its information dialog: the fields its
//! server lets me change (`Session::editable_settings`). Save sends only what
//! changed; the information dialog then reads the room again.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::*;
use rv_core::members::{EditableSettings, RoomSettings};
use rv_core::session::Session;
use rv_desktop::i18n::t;

use super::{WIDTH, middle, page};
use crate::ui::{self, Tasks};
use crate::{kept, panels};

const TEXTS: [&str; 3] = ["info.topic", "info.description", "info.announcement"];

struct Editor {
    session: Arc<Session>,
    rid: String,
    before: RoomSettings,
    editable: EditableSettings,
    name: Entity<InputState>,
    /// In the order of `TEXTS`.
    texts: [Entity<TextareaState>; 3],
    read_only: bool,
    busy: bool,
    error: Option<&'static str>,
    saved: Rc<dyn Fn(&mut App)>,
    scroll: ScrollHandle,
}

/// Opens the editor, starting from `before`; `saved` runs once the server
/// took the change.
pub fn edit(
    session: Arc<Session>,
    rid: &str,
    before: RoomSettings,
    editable: EditableSettings,
    saved: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let name = cx.new(|cx| InputState::new(window, cx).default_value(before.name.clone()));
    let texts = [&before.topic, &before.description, &before.announcement]
        .map(|text| cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 6).default_value(text.clone())));
    let form = format!("room {rid}");
    kept::keep(&form, "name", &name, window, cx);
    for (field, text) in TEXTS.iter().zip(&texts) {
        kept::keep(&form, field, text, window, cx);
    }
    let focus = name.clone();
    let view = cx.new(|cx| {
        cx.subscribe(&name, |_: &mut Editor, _, _: &InputEvent, cx| cx.notify()).detach();
        for text in &texts {
            cx.subscribe(text, |_: &mut Editor, _, _: &InputEvent, cx| cx.notify()).detach();
        }
        Editor {
            session,
            rid: rid.to_owned(),
            read_only: before.read_only,
            before,
            editable,
            name,
            texts,
            busy: false,
            error: None,
            saved: Rc::new(saved),
            scroll: ScrollHandle::new(),
        }
    });
    let title = t("room_settings.edit");
    if editable.name {
        panels::open(title, WIDTH, view, &focus, window, cx);
    } else {
        ui::dialog(title, WIDTH, view, window, cx);
    }
}

/// Save only means something once a field moved, and a room keeps a name.
fn worth_saving(before: &RoomSettings, after: &RoomSettings) -> bool {
    after != before && !after.name.trim().is_empty()
}

impl Editor {
    fn current(&self, cx: &App) -> RoomSettings {
        let [topic, description, announcement] = self.texts.each_ref().map(|text| text.read(cx).value().to_string());
        RoomSettings {
            name: self.name.read(cx).value().to_string(),
            topic,
            description,
            announcement,
            read_only: self.read_only,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let after = self.current(cx);
        if self.busy || !worth_saving(&self.before, &after) {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (session, rid, before) = (self.session.clone(), self.rid.clone(), self.before.clone());
        cx.work_in(
            window,
            async move { session.save_room_settings(&rid, &before, &after).await },
            |this, done, window, cx| {
                this.busy = false;
                match done {
                    Ok(_) => {
                        kept::forget(&format!("room {}", this.rid), cx);
                        window.close_dialog(cx);
                        (this.saved)(cx);
                    }
                    Err(e) => {
                        eprintln!("Room settings refused: {e}");
                        this.error = Some(if e.status == 0 { "members.offline" } else { "room_settings.failed" });
                    }
                }
                cx.notify();
            },
        );
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div();
        if self.editable.name {
            let label = t("native.room_name");
            content = content.child(panels::section(label)).child(Input::new(&self.name).aria_label(label));
        }
        if self.editable.texts {
            for (key, text) in TEXTS.iter().zip(&self.texts) {
                content = content.child(panels::section(t(key))).child(Textarea::new(text).aria_label(t(key)));
            }
        }
        if self.editable.read_only {
            let title = t("room_settings.read_only");
            let switch = Switch::new("room-read-only").checked(self.read_only).accessibility_label(title).on_click(
                cx.listener(|this, on: &bool, _, cx| {
                    this.read_only = *on;
                    cx.notify();
                }),
            );
            content = content.child(panels::boxed().mt(px(8.)).child(panels::setting(
                title,
                Some(t("room_settings.read_only_hint")),
                switch,
            )));
        }
        let ready = !self.busy && worth_saving(&self.before, &self.current(cx));
        content = content.children(self.error.map(|key| panels::centered(t(key)))).child(
            middle(
                ui::busy(Button::new("room-settings-save").primary().label(t("settings.save")), self.busy)
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
            .mt(px(8.)),
        );
        page("room-settings", 500., &self.scroll, content)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn saving_needs_a_change_and_a_name() {
        let before = RoomSettings { name: "general".into(), ..Default::default() };
        assert!(!worth_saving(&before, &before));
        assert!(worth_saving(&before, &RoomSettings { topic: "new".into(), ..before.clone() }));
        assert!(!worth_saving(&before, &RoomSettings { name: "  ".into(), ..before.clone() }));
    }
}
