//! The search of the open room, as you type: the server's, or this device's
//! for an encrypted Vibez room. A result picked closes the dialog and goes to it.

use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use rv_core::native::crypto::enrollment::rooms::messages::Access;
use rv_core::normalize::Message;
use rv_core::provider::Chat;
use rv_desktop::i18n::t;

use super::WIDTH;
use crate::chat::ChatPage;
use crate::panels::{self, Hit};
use crate::ui::Tasks;

const DEBOUNCE_MS: u64 = 350;
const VERSION_POLL_MS: u64 = 200;

struct Found {
    id: String,
    thread: Option<String>,
    hit: Hit,
}

struct Search {
    page: WeakEntity<ChatPage>,
    chat: Chat,
    /// What the open private view reads its room with.
    private: Option<Access>,
    rid: String,
    field: Entity<InputState>,
    found: Vec<Found>,
    status: Option<&'static str>,
    generation: u64,
    /// The Vibez server's search version: results go stale when it moves.
    version: Option<String>,
    scroll: ScrollHandle,
}

pub fn search(page: &mut ChatPage, chat: Chat, rid: &str, window: &mut Window, cx: &mut Context<ChatPage>) {
    let private = page.native_session().and_then(|_| page.crypto.access());
    let field = panels::field(t("search.placeholder"), window, cx);
    let page = cx.weak_entity();
    let view = cx.new(|cx| {
        cx.subscribe(&field, |this: &mut Search, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.typed(DEBOUNCE_MS, cx),
            InputEvent::PressEnter { .. } => this.typed(0, cx),
            _ => {}
        })
        .detach();
        let mut view = Search {
            page,
            chat,
            private,
            rid: rid.to_owned(),
            field: field.clone(),
            found: Vec::new(),
            status: None,
            generation: 0,
            version: None,
            scroll: ScrollHandle::new(),
        };
        view.version = view.source_version();
        if view.version.is_some() {
            view.watch(cx);
        }
        view
    });
    panels::open(t("search.title"), WIDTH, view, &field, window, cx);
}

impl Search {
    fn source_version(&self) -> Option<String> {
        if self.private.is_some() {
            return None;
        }
        self.chat.native().map(|session| session.search_version().unwrap_or_else(|_| "unavailable".into()))
    }

    fn watch(&self, cx: &mut Context<Self>) {
        cx.later(VERSION_POLL_MS, |this, cx| {
            let version = this.source_version();
            if version != this.version {
                this.version = version;
                this.generation += 1;
                this.found.clear();
                this.status = Some("search.changed");
                cx.notify();
            }
            this.watch(cx);
        });
    }

    fn typed(&mut self, wait: u64, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        cx.later(wait, move |this, cx| {
            if this.generation == generation {
                this.ask(cx);
            }
        });
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let query = self.field.read(cx).value().trim().to_owned();
        self.found.clear();
        self.status = None;
        cx.notify();
        if query.is_empty() {
            return;
        }
        let (generation, version) = (self.generation, self.source_version());
        let (chat, private, rid) = (self.chat.clone(), self.private.clone(), self.rid.clone());
        cx.work(
            async move {
                match private {
                    Some(access) => {
                        access.search(query).await.ok().map(|found| found.into_iter().map(message).collect())
                    }
                    None => chat.search(&rid, &query).await.ok(),
                }
            },
            move |this, found: Option<Vec<Message>>, cx| {
                if this.generation != generation || this.source_version() != version {
                    return;
                }
                this.status = match &found {
                    Some(found) => found.is_empty().then_some("search.none"),
                    None => Some("search.failed"),
                };
                this.found = found.unwrap_or_default().into_iter().map(|message| this.found(message)).collect();
                this.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            },
        );
    }

    fn found(&self, message: Message) -> Found {
        let me = &self.chat.info().username;
        let bodies = panels::said(message.md.as_deref(), message.text.as_deref(), me, Some(&self.chat));
        let hit = Hit {
            id: format!("found-{}", message.id).into(),
            place: None,
            head: message.author_name.unwrap_or_default().into(),
            aside: None,
            date: panels::date(message.ts),
            bodies,
            unread: false,
        };
        Found { id: message.id, thread: message.thread_id, hit }
    }

    fn go(&mut self, id: &str, thread: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        let (chat, private) = (self.chat.clone(), self.private.is_some());
        let _ = self.page.update(cx, |page, cx| {
            if !page.shows(&chat) || page.current_rid().as_deref() != Some(&self.rid) {
                return;
            }
            match thread {
                Some(root) if private => page.open_native_thread(root, window, cx),
                Some(root) => page.open_thread(root, window, cx),
                None => page.jump_to(id, cx),
            }
        });
    }
}

/// A message found on this device, as the server's search would give it.
fn message(found: rv_core::native::crypto::enrollment::rooms::messages::Message) -> Message {
    let row = found.row;
    Message {
        id: row.id,
        rid: row.rid,
        text: row.text,
        ts: row.ts,
        author_id: row.author_id,
        author_name: row.author,
        thread_id: row.thread_id,
        md: row.md,
        ..Default::default()
    }
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let rows: Vec<_> = self
            .found
            .iter()
            .map(|found| {
                let (this, id, thread) = (this.clone(), found.id.clone(), found.thread.clone());
                let open = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.go(&id, thread.as_deref(), window, cx));
                };
                found.hit.draw(Some(&self.chat), open, window, cx)
            })
            .collect();
        panels::column(500.)
            .child(panels::search_box(&self.field, t("search.placeholder")))
            .children(self.status.map(|key| panels::hint(t(key))))
            .child(panels::scroll("room-search", &self.scroll, div().children(rows)))
    }
}
