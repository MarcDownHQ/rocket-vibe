//! A thread: its root and every reply, with a composer that answers in it.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::attach;
use crate::chat::ChatPage;
use crate::chat_crypto;
use crate::composer::Composer;
use crate::message_list::MessageList;
use crate::native_form as form;
use crate::style::{self, fs, readable};
use crate::ui::{self, Tasks};

pub struct ThreadPage {
    pub(crate) page: WeakEntity<ChatPage>,
    pub(crate) chat: Chat,
    pub list: Entity<MessageList>,
    pub composer: Entity<Composer>,
    pub rid: String,
    pub root_id: String,
    /// Whether I follow the thread, None where the server has no such thing:
    /// its bell shows it.
    pub(crate) following: Option<bool>,
    follow_busy: bool,
    /// "Also send to the room" (Rocket.Chat): for the next reply only.
    also: bool,
    read_only: bool,
    /// The composer shows: a Vibez thread may refuse answers.
    pub(crate) writable: bool,
    pub(crate) membership: Option<String>,
    pub(crate) private: chat_crypto::ThreadState,
}

impl ThreadPage {
    pub fn new(
        page: WeakEntity<ChatPage>,
        chat: Chat,
        rid: &str,
        root: &str,
        read_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = cx.new(|cx| MessageList::new(Some(chat.clone()), cx));
        let composer = cx.new(|cx| Composer::new(&list, window, cx));
        composer.update(cx, |composer, cx| composer.bind(&chat, rid, Some(root), window, cx));
        let mut thread = ThreadPage {
            page,
            chat,
            list,
            composer,
            rid: rid.to_owned(),
            root_id: root.to_owned(),
            following: None,
            follow_busy: false,
            also: false,
            read_only,
            writable: true,
            membership: None,
            private: Default::default(),
        };
        thread.open_native(window, cx);
        thread
    }

    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let session = match self.chat.clone() {
            Chat::Legacy(session) => session,
            Chat::Native(session) => return self.reload_native(&session, cx),
            Chat::WhatsApp(_) => return,
        };
        let rows = session.store.thread_messages(&self.root_id);
        let root = rows.iter().find(|row| row.id == self.root_id && row.thread_id.is_none());
        self.following = match root {
            Some(root) if session.thread_follow_available() => Some(if session.threads_available() {
                root.followed_by(&session.info.user_id)
            } else {
                self.following.unwrap_or(false)
            }),
            _ => None,
        };
        self.list.update(cx, |list, cx| list.set_rows(rows, cx));
    }

    /// The bell follows the thread or stops.
    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.following.map(|following| !following).filter(|_| !self.follow_busy) else { return };
        self.follow_busy = true;
        let (chat, root) = (self.chat.clone(), self.root_id.clone());
        cx.work(
            async move {
                match chat {
                    Chat::Legacy(session) => session.follow_thread(&root, on).await.is_ok(),
                    Chat::Native(session) => session.follow_thread(&root, on).await.is_ok(),
                    Chat::WhatsApp(_) => false,
                }
            },
            move |this, done, cx| {
                this.follow_busy = false;
                if done {
                    this.following = Some(on);
                }
                let text = t(match (done, on) {
                    (false, _) => "thread.follow_failed",
                    (true, true) => "thread.followed",
                    (true, false) => "thread.unfollowed",
                });
                let _ = this.page.update(cx, |page, cx| page.toast(text, cx));
                cx.notify();
            },
        );
    }

    /// Whether the next reply also goes to the room, once.
    pub(crate) fn take_also(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        std::mem::take(&mut self.also) && self.offers_also()
    }

    fn offers_also(&self) -> bool {
        !self.read_only && self.chat.legacy().is_some_and(|session| session.also_in_room_available())
    }
}

impl Render for ThreadPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page.clone();
        let writable = !self.read_only && self.writable;
        div()
            .id("thread")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(style::WINDOW))
            .child(
                div()
                    .flex_none()
                    .h(px(47.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .child(ui::header_button("thread-back", IconName::ChevronLeft, t("nav.back")).on_click(
                        move |_, window, cx| {
                            let _ = page.update(cx, |page, cx| page.close_thread(window, cx));
                        },
                    ))
                    .child(
                        div()
                            .id("thread-title")
                            .when(self.private.retained(), |title| title.tooltip(ui::tip(t("crypto.retained_threads"))))
                            .flex_1()
                            .text_center()
                            .text_size(fs(15.))
                            .font_weight(style::BOLD)
                            .child(readable(t("thread.title"))),
                    )
                    .children(self.following.map(|following| {
                        ui::header_button(
                            "thread-follow",
                            if following { IconName::Bell } else { IconName::BellOff },
                            t(if following { "thread.unfollow" } else { "thread.follow" }),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_follow(cx)))
                    })),
            )
            .children(self.private.note.map(|key| form::note(t(key)).px(px(16.)).py(px(6.))))
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .when(self.offers_also(), |page| {
                page.child(
                    div().px(px(16.)).pt(px(4.)).child(
                        Checkbox::new("thread-also")
                            .label(t("thread.also_in_room"))
                            .checked(self.also)
                            .text_size(fs(14.))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.also = *checked;
                                cx.notify();
                            })),
                    ),
                )
            })
            .when(writable, |page| {
                page.child(self.composer.clone())
                    .can_drop(|dragged, _, _| dragged.is::<ExternalPaths>())
                    .drag_over::<ExternalPaths>(|page, _, _, _| page.bg(style::alpha(style::CYAN, 0.05)))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                        let picked = attach::from_paths(paths.paths());
                        this.composer.update(cx, |composer, cx| composer.stage(picked, window, cx));
                    }))
            })
    }
}
