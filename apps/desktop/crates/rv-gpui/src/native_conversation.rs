//! Writing to someone new on a Vibez server, creating a room, or inviting
//! someone to the open one.

use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::{Error, NativeSession};
use rv_desktop::i18n::t;

use crate::chat::ChatPage;
use crate::chat_native::native_error_key;
use crate::ui::{self, Tasks};
use crate::{kept, native_form as form, widgets};

struct Conversation {
    page: WeakEntity<ChatPage>,
    session: Arc<NativeSession>,
    /// The room to invite to; none for a new conversation.
    room: Option<String>,
    /// What `kept` knows it by.
    form: String,
    username: Entity<InputState>,
    name: Entity<InputState>,
    private: bool,
    voice: bool,
    busy: bool,
    error: Option<&'static str>,
    dialog: Option<DialogId>,
}

pub fn open(
    session: Arc<NativeSession>,
    room: Option<String>,
    invite: bool,
    window: &mut Window,
    cx: &mut Context<ChatPage>,
) {
    if invite && room.is_none() {
        return;
    }
    let page = cx.weak_entity();
    let view = cx.new(|cx| Conversation::new(page, session, room, window, cx));
    let title = t(if invite { "native.invite" } else { "rooms.new" });
    let id = ui::dialog(title, 420., view.clone(), window, cx);
    view.update(cx, |view, cx| {
        view.dialog = Some(id);
        view.username.update(cx, |input, cx| input.focus(window, cx));
    });
}

impl Conversation {
    fn new(
        page: WeakEntity<ChatPage>,
        session: Arc<NativeSession>,
        room: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let username = cx.new(|cx| InputState::new(window, cx));
        let name = cx.new(|cx| InputState::new(window, cx));
        let form = format!("conversation {} {}", session.info.base_url, room.as_deref().unwrap_or_default());
        kept::keep(&form, "username", &username, window, cx);
        kept::keep(&form, "name", &name, window, cx);
        cx.subscribe_in(&username, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.reach(window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.create(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        Conversation {
            page,
            session,
            room,
            form,
            username,
            name,
            private: true,
            voice: false,
            busy: false,
            error: None,
            dialog: None,
        }
    }

    fn reach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (session, room) = (self.session.clone(), self.room.clone());
        let username = self.username.read(cx).value().to_string();
        let reached = async move {
            match room {
                Some(room) => session.invite(&room, &username).await.map(|()| room),
                None => session.direct(&username).await,
            }
        };
        self.run(reached, window, cx);
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let (session, private, voice) = (self.session.clone(), self.private, self.voice);
        self.run(async move { session.create_room(&name, private, voice).await }, window, cx);
    }

    /// The room found opens, unless the user went elsewhere meanwhile.
    fn run<F>(&mut self, reached: F, window: &mut Window, cx: &mut Context<Self>)
    where
        F: Future<Output = Result<String, Error>> + Send + 'static,
    {
        if self.busy {
            return;
        }
        let navigation = self.page.update(cx, |page, cx| {
            page.user_navigation(cx);
            page.navigation_generation
        });
        let Ok(navigation) = navigation else { return };
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.work_in(window, reached, move |this, result, window, cx| {
            this.busy = false;
            cx.notify();
            let rid = match result {
                Ok(rid) => rid,
                Err(error) => {
                    this.error = Some(native_error_key(error.code()));
                    return;
                }
            };
            kept::forget(&this.form, cx);
            if let Some(dialog) = this.dialog.take() {
                window.close_dialog_by_id(dialog, cx);
            }
            let _ = this.page.update(cx, |page, cx| {
                if page.navigation_generation == navigation && page.shows_native(&this.session) {
                    page.load_rooms(false, cx);
                    page.open_room(&rid, window, cx);
                }
            });
        });
    }
}

impl Render for Conversation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let named = !self.name.read(cx).value().trim().is_empty();
        let reach = t(if self.room.is_some() { "native.invite" } else { "native.direct" });
        form::body("native-conversation")
            .child(widgets::pill_field(t("native.username"), &self.username, window, cx))
            .child(form::button(
                "native-reach",
                reach,
                !self.busy,
                cx.listener(|this, _, window, cx| this.reach(window, cx)),
            ))
            .when(self.room.is_none(), |body| {
                body.child(widgets::pill_field(t("native.room_name"), &self.name, window, cx))
                    .child(form::switch(
                        "native-private",
                        t("native.private"),
                        "",
                        self.private,
                        cx.listener(|this, on: &bool, _, cx| {
                            this.private = *on;
                            cx.notify();
                        }),
                    ))
                    .when(self.session.voice_supported(), |body| {
                        body.child(form::switch(
                            "native-voice",
                            t("voice_session.channel"),
                            t("voice_session.channel_hint"),
                            self.voice,
                            cx.listener(|this, on: &bool, _, cx| {
                                this.voice = *on;
                                cx.notify();
                            }),
                        ))
                    })
                    .child(form::button(
                        "native-create",
                        t("native.create"),
                        !self.busy && named,
                        cx.listener(|this, _, window, cx| this.create(window, cx)),
                    ))
            })
            .children(self.error.map(|key| form::failure(t(key))))
    }
}
