//! A room's threads (Rocket.Chat), a tab for every thread and one for those
//! I follow, by pages of 50, the most recently answered first. A bell follows
//! or unfollows one; a click opens it.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::session::Session;
use rv_core::store::MessageRow;
use rv_desktop::i18n::{t, tf, tn};

use crate::panels;
use crate::rows::short_time;
use crate::style::{self, fs, readable};
use crate::ui::{self, Pressable, Tasks};

const PAGE: u32 = 50;

/// What a root says, on a few lines: its text, else that it is a file or locked.
pub fn preview(row: &MessageRow) -> String {
    match row.text.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => text.to_owned(),
        None if row.system_type.as_deref() == Some(rv_core::normalize::ENCRYPTED_TYPE) => {
            t("message.encrypted").to_owned()
        }
        None => t("marked.attachment").to_owned(),
    }
}

fn summary(row: &MessageRow) -> String {
    let time = row.thread_last.map(short_time).unwrap_or_default();
    let replies = tn("message.replies", row.thread_count);
    if time.is_empty() { replies } else { tf("threads.summary", &[("replies", &replies), ("time", &time)]) }
}

struct Thread {
    row: MessageRow,
    following: bool,
    busy: bool,
}

/// One tab's listing.
#[derive(Default)]
struct Listing {
    threads: Vec<Thread>,
    offset: u32,
    more: bool,
    loading: bool,
    started: bool,
    failed: bool,
    /// Bumped by `reset`: an answer for an earlier listing is dropped.
    generation: u64,
    scroll: ScrollHandle,
}

impl Listing {
    /// Forgets the listing: it starts over the next time its tab shows.
    fn reset(&mut self) {
        *self = Listing { generation: self.generation + 1, ..Default::default() };
    }

    /// A page read from `offset`: a thread that moved meanwhile is listed once.
    fn take(&mut self, rows: Vec<MessageRow>, total: u32, me: &str) {
        self.offset += rows.len() as u32;
        self.more = !rows.is_empty() && self.offset < total;
        for row in rows {
            if !self.threads.iter().any(|known| known.row.id == row.id) {
                let following = row.followed_by(me);
                self.threads.push(Thread { row, following, busy: false });
            }
        }
    }
}

struct Threads {
    session: Arc<Session>,
    rid: String,
    /// Every thread, then those I follow.
    listings: [Listing; 2],
    tab: usize,
    go: panels::Go,
}

/// The room's threads; `go` opens the one clicked, once the dialog closed.
pub fn open(
    session: Arc<Session>,
    rid: &str,
    go: impl Fn(&str, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        let mut view = Threads { session, rid: rid.to_owned(), listings: Default::default(), tab: 0, go: Rc::new(go) };
        view.show(0, window, cx);
        view
    });
    ui::dialog(t("threads.title"), 460., view, window, cx);
}

impl Threads {
    fn show(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        if !self.listings[tab].started {
            self.load(tab, window, cx);
        }
        cx.notify();
    }

    fn load(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        let listing = &mut self.listings[tab];
        if listing.loading {
            return;
        }
        (listing.started, listing.loading, listing.failed) = (true, true, false);
        let (offset, generation) = (listing.offset, listing.generation);
        let (session, rid) = (self.session.clone(), self.rid.clone());
        cx.notify();
        cx.work_in(
            window,
            async move {
                let (rows, total) = session.threads(&rid, tab == 1, offset, PAGE).await?;
                let rows: Vec<_> = rows.into_iter().map(|row| session.open_row(row)).collect();
                Ok::<_, rv_core::rest::RestError>((rows, total))
            },
            move |this, page, window, cx| {
                let me = this.session.info.user_id.clone();
                let listing = &mut this.listings[tab];
                if listing.generation != generation {
                    return;
                }
                listing.loading = false;
                match page {
                    Ok((rows, total)) => listing.take(rows, total, &me),
                    Err(_) if offset == 0 => listing.failed = true,
                    Err(_) => {
                        // Asked again by the button, not by the scroll that stays at the end.
                        listing.failed = true;
                        ui::toast(t("info.failed"), window, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn follow(&mut self, tab: usize, root: String, window: &mut Window, cx: &mut Context<Self>) {
        let find = move |this: &mut Self, root: &str| -> Option<usize> {
            this.listings[tab].threads.iter().position(|thread| thread.row.id == root)
        };
        let Some(at) = find(self, &root) else { return };
        let thread = &mut self.listings[tab].threads[at];
        if std::mem::replace(&mut thread.busy, true) {
            return;
        }
        let on = !thread.following;
        cx.notify();
        let (session, asked) = (self.session.clone(), root.clone());
        cx.work_in(window, async move { session.follow_thread(&asked, on).await }, move |this, done, window, cx| {
            if let Some(at) = find(this, &root) {
                let thread = &mut this.listings[tab].threads[at];
                thread.busy = false;
                if done.is_ok() {
                    thread.following = on;
                }
            }
            if done.is_ok() {
                // The other tab is out of date.
                this.listings[1 - tab].reset();
                if this.tab != tab {
                    this.load(this.tab, window, cx);
                }
            }
            ui::toast(
                t(match (done.is_ok(), on) {
                    (false, _) => "thread.follow_failed",
                    (true, true) => "thread.followed",
                    (true, false) => "thread.unfollowed",
                }),
                window,
                cx,
            );
            cx.notify();
        });
    }

    fn row(&self, tab: usize, thread: &Thread, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = &thread.row;
        let author = row.author.clone().unwrap_or_default();
        let (go, root, followed) = (self.go.clone(), row.id.clone(), row.id.clone());
        div()
            .id(SharedString::from(format!("thread-{}", row.id)))
            .pressable(Role::Button)
            .aria_label(author.clone())
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(style::RAISED)))
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                go(&root, window, cx);
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(7.))
                            .child(panels::author(author))
                            .child(panels::small(panels::date(row.ts))),
                    )
                    .child(
                        div()
                            .text_size(fs(14.))
                            .line_height(fs(20.))
                            .text_color(rgb(style::TEXT))
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(readable(preview(row))),
                    )
                    .child(panels::small(summary(row))),
            )
            .child(
                ui::icon_button(
                    SharedString::from(format!("follow-{}", row.id)),
                    if thread.following { IconName::Bell } else { IconName::BellOff },
                    t(if thread.following { "thread.unfollow" } else { "thread.follow" }),
                )
                .disabled(thread.busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.follow(tab, followed.clone(), window, cx);
                })),
            )
    }
}

impl Render for Threads {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab;
        let listing = &self.listings[tab];
        if listing.more && !listing.loading && !listing.failed && panels::near_end(&listing.scroll) {
            cx.defer_in(window, move |this, window, cx| this.load(tab, window, cx));
        }
        let this = cx.weak_entity();
        let tabs = panels::tabs(
            vec![
                ("threads-all", Some(IconName::MessagesSquare), t("threads.all").into()),
                ("threads-following", Some(IconName::Bell), t("threads.following").into()),
            ],
            tab,
            move |tab, window, cx| {
                let _ = this.update(cx, |this, cx| this.show(tab, window, cx));
            },
        );
        let content = if !listing.threads.is_empty() {
            let last = listing.threads.len() - 1;
            let rows: Vec<_> = listing
                .threads
                .iter()
                .enumerate()
                .map(|(at, thread)| {
                    div().child(self.row(tab, thread, cx)).when(at < last, |row| row.child(panels::line()))
                })
                .collect();
            let more = listing.more.then(|| {
                panels::more(listing.loading, cx.listener(move |this, _, window, cx| this.load(tab, window, cx)))
            });
            panels::scroll("threads", &listing.scroll, div().child(panels::boxed().children(rows)).children(more))
                .into_any_element()
        } else if listing.loading {
            panels::loading().into_any_element()
        } else if listing.failed {
            panels::failed(cx.listener(move |this, _, window, cx| {
                this.listings[tab].reset();
                this.load(tab, window, cx);
            }))
            .into_any_element()
        } else {
            let (picture, none) = if tab == 1 {
                (IconName::Bell, "threads.none_following")
            } else {
                (IconName::MessagesSquare, "threads.none")
            };
            panels::blank(picture, t(none)).into_any_element()
        };
        panels::column(530.).child(tabs).child(content)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn row(id: &str) -> MessageRow {
        MessageRow { id: id.to_owned(), ..Default::default() }
    }

    #[test]
    fn pages_follow_each_other_without_repeating_a_thread() {
        let mut listing = Listing::default();
        listing.take(vec![row("a"), row("b")], 4, "me");
        assert!(listing.more);
        listing.take(vec![row("b"), row("c")], 4, "me");
        assert!(!listing.more);
        assert_eq!(listing.threads.iter().map(|t| t.row.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        listing.reset();
        assert!(listing.threads.is_empty() && !listing.started);
        assert_eq!((listing.offset, listing.generation), (0, 1));
    }

    #[test]
    fn a_page_that_comes_back_empty_ends_the_list() {
        let mut listing = Listing::default();
        listing.take(vec![row("a")], 9, "me");
        listing.take(Vec::new(), 9, "me");
        assert!(!listing.more);
    }
}
