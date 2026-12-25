//! Search across rooms, on the device: the words of every message the local
//! store holds (`Session::search_local`), newest first, each under its room's
//! name. `chat.search` takes one room at a time, and asking every room would
//! spend the REST rate limit; the desktop store keeps every message it saw.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;

use crate::panels::{self, Hit};
use crate::style;
use crate::ui::Tasks;

type Go = Rc<dyn Fn(&str, &str, Option<&str>, &mut Window, &mut App)>;

struct LocalSearch {
    session: Arc<Session>,
    field: Entity<InputState>,
    hits: Vec<(MessageRow, Hit)>,
    none: bool,
    /// A later query wins: the answer for "a" never replaces the one for "ab".
    generation: u64,
    scroll: ScrollHandle,
    go: Go,
}

/// Hits as you type; one picked closes the dialog and goes there: `go(rid,
/// message id, thread root)`.
pub fn open(
    session: Arc<Session>,
    go: impl Fn(&str, &str, Option<&str>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let field = panels::field(t("local_search.placeholder"), window, cx);
    let view = cx.new(|cx| {
        cx.subscribe(&field, |this: &mut LocalSearch, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                this.typed(cx);
            }
        })
        .detach();
        LocalSearch {
            session,
            field: field.clone(),
            hits: Vec::new(),
            none: false,
            generation: 0,
            scroll: ScrollHandle::new(),
            go: Rc::new(go),
        }
    });
    panels::open(t("local_search.title"), 460., view, &field, window, cx);
}

impl LocalSearch {
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        cx.later(300, move |this, cx| {
            if this.generation != generation {
                return;
            }
            let query = this.field.read(cx).value().trim().to_owned();
            if query.is_empty() {
                this.hits.clear();
                this.none = false;
                return cx.notify();
            }
            let session = this.session.clone();
            cx.work(async move { session.search_local(&query) }, move |this, found, cx| {
                if this.generation == generation {
                    this.none = found.is_empty();
                    this.hits = found.into_iter().map(|row| this.hit(row)).collect();
                    this.scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }
            });
        });
    }

    fn hit(&self, row: MessageRow) -> (MessageRow, Hit) {
        let session = &self.session;
        let room = session.store.room_name(&row.rid).map_or_else(|| "…".to_owned(), |(name, _)| name);
        let author = session.person_label(&row.author_id).or_else(|| row.author.clone()).unwrap_or_default();
        // An encrypted message's words were opened by the session; its stored `md` is the server's.
        let md = row.md.as_deref().filter(|_| row.system_type.is_none());
        let bodies = panels::words(&row, md, &session.info.username, Some(&Chat::Legacy(session.clone())));
        let hit = Hit {
            id: format!("local-hit-{}", row.id).into(),
            place: Some(room.into()),
            head: author.into(),
            aside: None,
            date: panels::date(row.ts),
            bodies,
            unread: false,
        };
        (row, hit)
    }
}

impl Render for LocalSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chat = Chat::Legacy(self.session.clone());
        let hits: Vec<_> = self
            .hits
            .iter()
            .map(|(row, hit)| {
                let (rid, id, thread, go) = (row.rid.clone(), row.id.clone(), row.thread_id.clone(), self.go.clone());
                let open = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    window.close_dialog(cx);
                    go(&rid, &id, thread.as_deref(), window, cx);
                };
                hit.draw(Some(&chat), open, window, cx)
            })
            .collect();
        panels::column(530.)
            .child(panels::search_box(&self.field, t("local_search.placeholder")))
            .child(panels::sub(t("local_search.scope")).flex_none())
            .children(self.none.then(|| panels::hint(t("local_search.none"))))
            .child(panels::scroll("local-hits", &self.scroll, div().flex().flex_col().children(hits)))
            .line_height(style::fs(20.))
    }
}
