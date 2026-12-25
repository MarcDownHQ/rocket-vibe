//! Threads as the page opens, reads and leaves them.

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use crate::chat::ChatPage;
use crate::composer::ComposerEvent;
use crate::message_list::ListEvent;
use crate::rows::RowEvent;
use crate::thread::ThreadPage;
use crate::ui::{self, Tasks};

impl ChatPage {
    pub fn open_thread(&mut self, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        let session = match &self.chat {
            Some(Chat::Legacy(session)) => session.clone(),
            Some(Chat::Native(_)) => return self.open_native_thread(root, window, cx),
            _ => return,
        };
        let Some(open) = self.current.clone() else { return };
        if self.thread.as_ref().is_some_and(|thread| thread.read(cx).root_id == root) {
            return;
        }
        let thread = self.show_thread(&open.rid, root, open.locked(), window, cx);
        self.read_open_thread(window, cx);
        self.refresh_thread_following(cx);
        let root = root.to_owned();
        cx.work(async move { session.load_thread(&root).await }, move |this, loaded, cx| {
            if loaded.is_err() {
                this.toast(t("thread.not_found"), cx);
            }
            thread.update(cx, |thread, cx| thread.reload(cx));
        });
    }

    /// Puts a thread's page over the room.
    pub(crate) fn show_thread(
        &mut self,
        rid: &str,
        root: &str,
        read_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ThreadPage> {
        let page = cx.weak_entity();
        let chat = self.chat.clone().expect("a thread belongs to an open account");
        let thread = cx.new(|cx| ThreadPage::new(page, chat, rid, root, read_only, window, cx));
        let (list, composer) = {
            let thread = thread.read(cx);
            (thread.list.clone(), thread.composer.clone())
        };
        for rows in [list.clone(), composer.read(cx).note_rows.clone()] {
            cx.subscribe_in(&rows, window, |this, _, event: &RowEvent, window, cx| {
                this.row_event(event, true, window, cx);
            })
            .detach();
        }
        cx.subscribe_in(&composer, window, |this, _, event: &ComposerEvent, window, cx| {
            this.composer_event(event, true, window, cx);
        })
        .detach();
        cx.subscribe_in(&list, window, |this, _, event: &ListEvent, window, cx| {
            if matches!(event, ListEvent::Visible) {
                this.schedule_native_read(window, cx);
            }
        })
        .detach();
        self.thread = Some(thread.clone());
        thread.update(cx, |thread, cx| thread.reload(cx));
        composer.update(cx, |composer, cx| composer.focus(window, cx));
        cx.notify();
        thread
    }

    /// Escape goes back to the room, unless something open closes first or a
    /// field other than the reply has the keys.
    pub fn leave_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(composer) = self.thread.as_ref().map(|thread| thread.read(cx).composer.clone()) else { return false };
        if ui::popup_open(window, cx) || composer.read(cx).keeps_escape(cx) {
            return false;
        }
        if window.has_focused_input(cx) && !composer.read(cx).is_focused(window, cx) {
            return false;
        }
        self.close_thread(window, cx);
        true
    }

    /// The thread leaves the screen; whether there was one.
    pub(crate) fn drop_thread(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(thread) = self.thread.take() else { return false };
        thread.update(cx, |thread, cx| thread.close_private(cx));
        self.native_thread_closed(cx);
        true
    }

    pub fn close_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.drop_thread(cx) {
            return;
        }
        self.composer.update(cx, |composer, cx| {
            composer.refresh_scheduled(cx);
            composer.focus(window, cx);
        });
        self.schedule_read(window, cx);
        cx.notify();
    }

    pub fn send_in_thread(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.clone() else { return };
        if self.native_session().is_some() {
            return self.send_native_in_thread(&thread, text, window, cx);
        }
        let shown = thread.update(cx, |thread, cx| thread.take_also(cx));
        let (composer, rid, root) = {
            let thread = thread.read(cx);
            (thread.composer.clone(), thread.rid.clone(), thread.root_id.clone())
        };
        self.send_or_run(&composer, &rid, Some(&root), text, shown, window, cx);
    }

    /// A thread of the account's list: its room opens behind it, and stays
    /// unread until the thread is left for it.
    pub fn open_inbox_thread(&mut self, rid: &str, root: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.user_navigation(cx);
        self.open_room_unread(rid, window, cx);
        if self.current_rid().as_deref() != Some(rid) {
            self.toast(t("links.unavailable"), cx);
            return;
        }
        self.open_thread(root, window, cx);
        self.content_shown = true;
    }

    /// The open thread is on screen in the active window: its replies are read.
    pub fn read_open_thread(&self, window: &Window, cx: &App) {
        let (Some(session), Some(thread)) = (self.session(), &self.thread) else { return };
        if !session.thread_inbox_available() || !window.is_window_active() {
            return;
        }
        let thread = thread.read(cx);
        let (rid, root) = (thread.rid.clone(), thread.root_id.clone());
        ui::fire(async move { session.mark_thread_read(&rid, &root).await });
    }

    /// Where the root does not say whether I follow it, the server does.
    pub fn refresh_thread_following(&self, cx: &mut Context<Self>) {
        let (Some(session), Some(thread)) = (self.session(), self.thread.clone()) else { return };
        if session.threads_available() || !session.thread_follow_available() {
            return;
        }
        let (rid, root) = (thread.read(cx).rid.clone(), thread.read(cx).root_id.clone());
        cx.work(async move { session.thread_following(&rid, &root).await }, move |_, following, cx| {
            if let Ok(following) = following {
                thread.update(cx, |thread, cx| {
                    thread.following = Some(following);
                    cx.notify();
                });
            }
        });
    }

    /// The account's threads changed; `root` just got a reply I have not read.
    pub fn on_threads(&mut self, root: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.thread.as_ref().map(|thread| thread.read(cx).root_id.clone());
        if root.is_some() && root == open {
            self.read_open_thread(window, cx);
        }
        if root.is_none() {
            self.refresh_thread_following(cx);
        }
        self.thread_inbox.update(cx, |inbox, cx| inbox.schedule_refresh(cx));
    }
}
