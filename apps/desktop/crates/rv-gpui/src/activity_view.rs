//! What concerns me: in every account (`rv_core::activity`, read from the
//! stored messages by the window, which holds the accounts), or in a Teams
//! account's own activity feed.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::activity::{Item, Kind, Merged, RoomMentions};
use rv_core::session::{Session, SessionInfo};
use rv_desktop::i18n::{t, tf, tn};

use crate::panels::{self, Hit};
use crate::style::{self, fs};
use crate::ui::{self, Tasks};

/// Where an entry leads: the account, the room, the message (None: the
/// room itself) and the thread it replies in.
#[derive(Clone)]
pub struct Target {
    pub account: SessionInfo,
    pub rid: String,
    pub message: Option<String>,
    pub thread: Option<String>,
}

type Go = Rc<dyn Fn(Target, &mut Window, &mut App)>;

struct Row {
    target: Target,
    hit: Hit,
    unread: bool,
    mention: bool,
    tag: bool,
}

enum Feed {
    Loading,
    Failed,
    Ready,
}

struct Activity {
    rooms: Vec<(Target, SharedString, SharedString)>,
    rows: Vec<Row>,
    feed: Feed,
    /// The Teams feed's filters, Unread, Mentions and Tags; None for every account's.
    filters: Option<[bool; 3]>,
    scroll: ScrollHandle,
    go: Go,
}

/// The room's name, after its server when several accounts are shown.
fn whereabouts(info: &SessionInfo, room: &str, several: bool) -> SharedString {
    if several {
        format!("{} · {room}", rv_core::supervisor::server_label(info)).into()
    } else {
        room.to_owned().into()
    }
}

fn mentions(info: SessionInfo, room: RoomMentions, several: bool) -> (Target, SharedString, SharedString) {
    let place = whereabouts(&info, &room.room, several);
    let count = tn("activity.room_mentions", room.count).into();
    (Target { account: info, rid: room.rid, message: None, thread: None }, place, count)
}

fn row(info: SessionInfo, item: Item, several: bool) -> Row {
    let message = item.message;
    let what = match item.kind {
        Kind::Mention => t("activity.mention").to_owned(),
        Kind::Reply => t("activity.reply").to_owned(),
        Kind::Reaction => {
            let emojis: Vec<&str> =
                item.emojis.iter().map(|code| rv_core::emoji::unicode(code).unwrap_or(code.as_str())).collect();
            tf("activity.reaction", &[("names", &item.reactors.join(", ")), ("emojis", &emojis.join(" "))])
        }
    };
    let author = item.author_label.or_else(|| message.author.clone()).unwrap_or_default();
    // An encrypted message's words were opened by the session; its stored `md` is the server's.
    let md = message.md.as_deref().filter(|_| message.system_type.is_none());
    Row {
        hit: Hit {
            id: format!("activity-item-{}", message.id).into(),
            place: Some(whereabouts(&info, &item.room, several)),
            head: what.into(),
            aside: (item.kind != Kind::Reaction).then(|| author.into()),
            date: panels::date(message.ts),
            bodies: panels::words(&message, md, &info.username, None),
            unread: false,
        },
        unread: false,
        mention: item.kind == Kind::Mention,
        tag: false,
        target: Target { account: info, rid: message.rid, message: Some(message.id), thread: message.thread_id },
    }
}

/// The dialog. An entry picked closes it and goes there (`go`); with
/// several accounts each entry names its server.
pub fn open(
    activity: Merged<SessionInfo>,
    go: impl Fn(Target, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Merged { rooms, items, several } = activity;
    let view = cx.new(|_| Activity {
        rooms: rooms.into_iter().map(|(info, room)| mentions(info, room, several)).collect(),
        rows: items.into_iter().map(|(info, item)| row(info, item, several)).collect(),
        feed: Feed::Ready,
        filters: None,
        scroll: ScrollHandle::new(),
        go: Rc::new(go),
    });
    ui::dialog(t("activity.title"), 480., view, window, cx);
}

/// A Teams account's activity feed, asked of the server.
pub fn teams(
    session: Arc<Session>,
    go: impl Fn(Target, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        let info = session.info.clone();
        cx.work(async move { session.teams_activity().await }, move |this: &mut Activity, feed, cx| {
            this.feed = match feed {
                Ok(entries) => {
                    this.rows = entries
                        .into_iter()
                        .map(|entry| {
                            let mut row = row(info.clone(), entry.item, false);
                            (row.unread, row.hit.unread, row.tag) = (entry.unread, entry.unread, entry.tag);
                            row
                        })
                        .collect();
                    Feed::Ready
                }
                Err(_) => Feed::Failed,
            };
            cx.notify();
        });
        Activity {
            rooms: Vec::new(),
            rows: Vec::new(),
            feed: Feed::Loading,
            filters: Some([false; 3]),
            scroll: ScrollHandle::new(),
            go: Rc::new(go),
        }
    });
    ui::dialog(t("activity.title"), 480., view, window, cx);
}

/// Whether a row, `[unread, mention, tag]`, passes the filters that are on.
fn passes(filters: Option<[bool; 3]>, row: [bool; 3]) -> bool {
    filters.unwrap_or_default().iter().zip(row).all(|(asked, is)| !asked || is)
}

impl Activity {
    fn opener(&self, target: &Target) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let (go, target) = (self.go.clone(), target.clone());
        move |_, window, cx| {
            window.close_dialog(cx);
            go(target.clone(), window, cx);
        }
    }

    fn filter_bar(&self, filters: [bool; 3], cx: &mut Context<Self>) -> Div {
        let names = ["thread_inbox.unread", "thread_inbox.scope_mentioned", "teams.tags"];
        div().flex_none().flex().justify_center().gap(px(6.)).children(names.into_iter().enumerate().map(
            |(at, name)| {
                panels::chip(name, t(name), filters[at]).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(filters) = &mut this.filters {
                        filters[at] = !filters[at];
                    }
                    cx.notify();
                }))
            },
        ))
    }
}

impl Render for Activity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = self.filters.map(|filters| self.filter_bar(filters, cx));
        let mut list = div().flex().flex_col();
        match self.feed {
            Feed::Loading => list = list.child(panels::loading()),
            Feed::Failed => list = list.child(panels::hint(t("info.failed"))),
            Feed::Ready => {
                let rooms: Vec<_> = self
                    .rooms
                    .iter()
                    .map(|(target, place, count)| {
                        let id = SharedString::from(format!("activity-room-{}-{place}", target.rid));
                        panels::entry(id, format!("{place}, {count}"), self.opener(target))
                            .child(panels::place(place.clone()))
                            .child(panels::author(count.clone()))
                    })
                    .collect();
                let rows: Vec<_> = self
                    .rows
                    .iter()
                    .filter(|row| passes(self.filters, [row.unread, row.mention, row.tag]))
                    .map(|row| row.hit.draw(None, self.opener(&row.target), window, cx))
                    .collect();
                let titled = self.filters.is_none();
                list = list
                    .when(rooms.is_empty() && rows.is_empty(), |list| list.child(panels::hint(t("activity.empty"))))
                    .when(!rooms.is_empty(), |list| list.child(panels::heading(t("activity.rooms"))))
                    .children(rooms)
                    .when(titled && !rows.is_empty(), |list| list.child(panels::heading(t("activity.recent"))))
                    .children(rows);
            }
        }
        panels::column(550.).line_height(fs(20.)).text_color(rgb(style::TITLE)).children(bar).child(panels::scroll(
            "activity",
            &self.scroll,
            list,
        ))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn every_filter_that_is_on_must_match() {
        assert!(passes(None, [false; 3]));
        assert!(passes(Some([false; 3]), [false; 3]));
        assert!(passes(Some([true, false, false]), [true, false, true]));
        assert!(!passes(Some([true, true, false]), [true, false, true]));
        assert!(!passes(Some([false, false, true]), [true, true, false]));
    }
}
