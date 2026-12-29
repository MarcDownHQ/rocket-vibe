//! The account's threads, in place of the room list: those I follow, those
//! with replies I have not read, "mark all as read". A thread picked opens in
//! the content pane, the list staying beside it.

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::thread_inbox::{self, Entry, Filter, Participant, Scope, Totals};
use rv_desktop::i18n::{t, tn};

use crate::assets::icon;
use crate::panels;
use crate::rows::short_time;
use crate::style::{self, fs, readable};
use crate::threads::preview;
use crate::ui::{self, Pressable, Tasks};
use crate::widgets::{self, TileSize};

const AVATARS: usize = 3;
const REFRESH_DELAY: u64 = 400;
const POLL: u64 = 30_000;

pub enum InboxEvent {
    /// The panel opened (true) or went back to the room list (false).
    Shown(bool),
    /// A thread picked: its room and its root.
    Open(String, String),
    Failed(String),
    /// A Teams account's activity feed was asked for.
    Activity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Loading,
    List,
    Empty,
    Failed,
}

pub struct ThreadInbox {
    source: Option<Chat>,
    available: bool,
    shown: bool,
    stage: Stage,
    filter: Filter,
    scope: Scope,
    entries: Vec<Entry>,
    next: Option<String>,
    selected: Option<String>,
    totals: Totals,
    marking: bool,
    loading: bool,
    sync_cursor: Option<String>,
    /// The reader asked for more: a refresh leaves the list as it is, as
    /// reading it again would throw them back to the top.
    read_further: bool,
    extra_pages: u32,
    account: u64,
    polling: u64,
    generation: u64,
    refresh_generation: u64,
    scroll: ScrollHandle,
}

impl EventEmitter<InboxEvent> for ThreadInbox {}

fn empty_title(filter: Filter, scope: Scope) -> &'static str {
    match (scope, filter) {
        (Scope::All, Filter::Followed) => "thread_inbox.none_followed",
        (Scope::All, Filter::Unread) => "thread_inbox.none_unread",
        (Scope::Participated, _) => "thread_inbox.none_participated",
        (Scope::Mentioned, _) => "thread_inbox.none_mentioned",
        (Scope::Others, _) => "thread_inbox.none_others",
    }
}

/// What stands on screen for `shown` rows through the chip: past the bound of
/// the pages read by itself, the list with its load-more button.
fn stage(shown: usize, has_next: bool, reads_on: bool) -> Stage {
    match (shown, has_next) {
        (1.., _) => Stage::List,
        (0, true) if reads_on => Stage::Loading,
        (0, true) => Stage::List,
        (0, false) => Stage::Empty,
    }
}

impl ThreadInbox {
    pub fn new(_: &mut Context<Self>) -> Self {
        ThreadInbox {
            source: None,
            available: false,
            shown: false,
            stage: Stage::Loading,
            filter: Filter::Followed,
            scope: Scope::All,
            entries: Vec::new(),
            next: None,
            selected: None,
            totals: Totals::default(),
            marking: false,
            loading: false,
            sync_cursor: None,
            read_further: false,
            extra_pages: 0,
            account: 0,
            polling: 0,
            generation: 0,
            refresh_generation: 0,
            scroll: ScrollHandle::new(),
        }
    }

    /// The account on screen, whichever kind of session speaks for it.
    pub fn set_source(&mut self, source: Option<Chat>, cx: &mut Context<Self>) {
        self.source = source;
        self.available = self.available_source().is_some();
        self.sync_cursor = None;
        self.account += 1;
        self.generation += 1;
        self.entries.clear();
        self.next = None;
        self.selected = None;
        self.read_further = false;
        self.scope = Scope::All;
        self.totals = Totals::default();
        self.marking = false;
        self.toggle(false, cx);
        self.refresh_totals(cx);
        cx.notify();
    }

    fn toggle(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.polling += 1;
        cx.emit(InboxEvent::Shown(shown));
        if shown {
            self.reload(cx);
            self.poll(cx);
        }
    }

    fn polled(&self) -> bool {
        self.source.as_ref().is_some_and(Chat::thread_inbox_polled)
    }

    /// Where nothing tells that the list changed, it is read again while on screen.
    fn poll(&mut self, cx: &mut Context<Self>) {
        if !self.polled() {
            return;
        }
        let polling = self.polling;
        cx.later(POLL, move |this, cx| {
            if this.polling == polling {
                this.schedule_refresh(cx);
                this.poll(cx);
            }
        });
    }

    /// Back in the app: where no event told, what changed meanwhile is read.
    pub fn on_window_active(&mut self, cx: &mut Context<Self>) {
        if self.polled() {
            self.schedule_refresh(cx);
        }
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.filter != filter {
            self.filter = filter;
            self.entries.clear();
            self.next = None;
            self.read_further = false;
            self.reload(cx);
        }
    }

    fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            self.extra_pages = 0;
            self.show_page(cx);
        }
    }

    fn visible(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| self.scope.matches(entry))
    }

    fn reads_on(&self, shown: usize) -> bool {
        thread_inbox::keep_fetching(shown, self.next.is_some(), self.extra_pages)
    }

    /// Shows what the chip lets through, and reads on, within bounds, when that
    /// does not fill the list. Past the bound the load-more button stays, so
    /// nothing silently goes missing.
    fn show_page(&mut self, cx: &mut Context<Self>) {
        let shown = self.visible().count();
        let reads_on = self.reads_on(shown);
        self.stage = stage(shown, self.next.is_some(), reads_on);
        if reads_on {
            self.extra_pages += 1;
            self.load(self.next.clone(), false, cx);
        }
        cx.notify();
    }

    fn available_source(&self) -> Option<Chat> {
        self.source.clone().filter(Chat::thread_inbox_available)
    }

    /// A Vibez account learns what its server offers after it is set, and no
    /// event names the threads: they are read again when its sync cursor moves.
    #[allow(dead_code, reason = "called by the Vibez account's part of the page")]
    pub fn on_sync(&mut self, cursor: Option<String>, cx: &mut Context<Self>) {
        let available = self.available_source().is_some();
        let appeared = available && !self.available;
        self.available = available;
        if self.sync_cursor != cursor || appeared {
            self.sync_cursor = cursor;
            self.schedule_refresh(cx);
        }
        cx.notify();
    }

    /// Something changed on the server: a burst of events reads once.
    pub fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_generation += 1;
        let generation = self.refresh_generation;
        cx.later(REFRESH_DELAY, move |this, cx| {
            if this.refresh_generation != generation {
                return;
            }
            this.refresh_totals(cx);
            if this.shown && !this.read_further {
                this.reload_quietly(cx);
            }
        });
    }

    fn refresh_totals(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.available_source() else { return };
        let account = self.account;
        cx.work(async move { source.thread_totals().await }, move |this, totals, cx| {
            if let (true, Ok(totals)) = (this.account == account, totals) {
                this.totals = totals;
                cx.notify();
            }
        });
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Loading;
        self.reload_quietly(cx);
        cx.notify();
    }

    fn reload_quietly(&mut self, cx: &mut Context<Self>) {
        self.extra_pages = 0;
        self.load(None, false, cx);
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.next.is_some() {
            self.extra_pages = 0;
            self.load(self.next.clone(), true, cx);
        }
    }

    /// `asked`: the reader pressed load more.
    fn load(&mut self, cursor: Option<String>, asked: bool, cx: &mut Context<Self>) {
        let Some(source) = self.available_source() else { return };
        self.generation += 1;
        let (generation, filter, appending) = (self.generation, self.filter, cursor.is_some());
        self.loading = appending;
        cx.notify();
        let page = async move { source.thread_inbox(filter, cursor.as_deref()).await };
        cx.work(page, move |this, page, cx| {
            if this.generation != generation {
                return;
            }
            this.loading = false;
            cx.notify();
            let page = match page {
                Ok(page) => page,
                Err(_) if appending || !this.entries.is_empty() => {
                    cx.emit(InboxEvent::Failed(t("info.failed").to_owned()));
                    this.stage = Stage::List;
                    return;
                }
                Err(_) => {
                    this.stage = Stage::Failed;
                    return;
                }
            };
            if !appending {
                this.entries.clear();
                this.read_further = false;
            }
            this.read_further |= asked;
            thread_inbox::append(&mut this.entries, page.entries);
            this.next = page.next;
            this.show_page(cx);
        });
    }

    fn pick(&mut self, rid: String, root: String, cx: &mut Context<Self>) {
        self.selected = Some(root.clone());
        cx.emit(InboxEvent::Open(rid, root));
        cx.notify();
    }

    fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.available_source() else { return };
        self.marking = true;
        cx.notify();
        let account = self.account;
        cx.work(async move { source.mark_all_threads_read().await }, move |this, done, cx| {
            if this.account != account {
                return;
            }
            this.marking = false;
            if done.is_err() {
                cx.emit(InboxEvent::Failed(t("info.failed").to_owned()));
            }
            this.refresh_totals(cx);
            if this.shown {
                this.reload_quietly(cx);
            }
            cx.notify();
        });
    }

    /// Its rows at the top of the room list.
    pub fn entries(&self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let entry = |id: &'static str, picture: IconName, name: &'static str| {
            div()
                .id(id)
                .pressable(Role::Button)
                .aria_label(name)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(8.))
                .mt(px(2.))
                .mb(px(4.))
                .px(px(10.))
                .min_h(px(36.))
                .rounded(px(12.))
                .cursor_pointer()
                .text_size(fs(14.))
                .font_weight(style::BOLD)
                .hover(|entry| entry.bg(rgb(style::RAISED)))
                .child(icon(picture).size(px(16.)))
                .child(div().flex_1().min_w_0().truncate().child(readable(name)))
        };
        let mut entries = Vec::new();
        if self.source.as_ref().and_then(Chat::legacy).is_some_and(|session| session.info.teams.is_some()) {
            entries.push(
                entry("activity-entry", IconName::Bell, t("activity.title"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(InboxEvent::Activity)))
                    .into_any_element(),
            );
        }
        if self.available {
            let Totals { unread_threads, unread_mentions } = self.totals;
            let count = if unread_threads > 99 { "99+".to_owned() } else { unread_threads.to_string() };
            entries.push(
                entry("threads-entry", IconName::MessagesSquare, t("threads.title"))
                    .when(unread_threads > 0, |entry| entry.child(badge(count, unread_mentions > 0)))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(true, cx)))
                    .into_any_element(),
            );
        }
        entries
    }

    fn head(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .child(
                ui::icon_button("inbox-back", IconName::ChevronLeft, t("thread_inbox.back"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(false, cx))),
            )
            .child(panels::heading(t("threads.title")).mt(px(0.)).flex_1().min_w_0().truncate())
            .child(
                ui::icon_button("inbox-mark-all", IconName::CheckCheck, t("thread_inbox.mark_all"))
                    .disabled(self.marking || self.totals.unread_threads == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.mark_all_read(cx))),
            )
    }

    fn row(&self, entry: &Entry, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let source = self.source.as_ref();
        let author = source
            .and_then(Chat::legacy)
            .and_then(|session| session.person_label(&entry.root.author_id))
            .or_else(|| entry.root.author.clone())
            .unwrap_or_default();
        let selected = self.selected.as_deref() == Some(entry.root.id.as_str());
        let unread = entry.unread_replies > 0;
        let (rid, root) = (entry.root.rid.clone(), entry.root.id.clone());
        let people: Vec<_> =
            entry.participants.iter().take(AVATARS).map(|person| participant(person, source, window, cx)).collect();
        div()
            .id(SharedString::from(format!("inbox-{}", entry.root.id)))
            .pressable(Role::Button)
            .aria_label(format!("{author}, {}", entry.room))
            .aria_selected(selected)
            .flex()
            .flex_col()
            .gap(px(4.))
            .mx(px(8.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(12.))
            .cursor_pointer()
            .map(|row| {
                if selected {
                    row.bg(rgb(style::RAISED))
                } else {
                    row.hover(|row| row.bg(style::alpha(style::RAISED, 0.6)))
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.pick(rid.clone(), root.clone(), cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(fs(14.))
                            .font_weight(style::BOLD)
                            .when(unread, |name| name.text_color(rgb(style::YELLOW)))
                            .child(readable(author)),
                    )
                    .when(!entry.room.is_empty(), |head| {
                        head.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .px(px(7.))
                                .py(px(1.))
                                .rounded(px(6.))
                                .bg(style::alpha(style::VIOLET, 0.18))
                                .text_size(fs(11.))
                                .font_weight(style::BOLD)
                                .text_color(rgb(0xC9B8FF))
                                .child(readable(entry.room.clone())),
                        )
                    })
                    .child(div().flex_1())
                    .child(panels::small(short_time(entry.last_reply))),
            )
            .child(
                div()
                    .text_size(fs(13.5))
                    .line_height(fs(19.))
                    .text_color(rgb(style::TEXT))
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(readable(preview(&entry.root))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(people)
                    .child(panels::small(tn("message.replies", entry.replies)).ml(px(4.)))
                    .child(div().flex_1())
                    .when(unread, |foot| {
                        foot.child(badge(entry.unread_replies.to_string(), entry.unread_mentions > 0))
                    }),
            )
    }
}

fn badge(count: String, mentions: bool) -> Div {
    widgets::count_badge(count, if mentions { style::PINK } else { style::YELLOW })
}

fn participant(person: &Participant, source: Option<&Chat>, window: &Window, cx: &mut App) -> Div {
    let name = if person.label.is_empty() { &person.username } else { &person.label };
    let photo =
        source.and_then(|chat| widgets::person_photo(chat, &person.username, person.photo.as_deref(), window, cx));
    widgets::tile(&person.username, widgets::initial(name), TileSize::Mini, false, photo)
}

impl Render for ThreadInbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let tabs = panels::tabs(
            vec![
                ("inbox-followed", None, t("thread_inbox.followed").into()),
                ("inbox-unread", None, t("thread_inbox.unread").into()),
            ],
            usize::from(self.filter == Filter::Unread),
            move |tab, _, cx| {
                let filter = if tab == 1 { Filter::Unread } else { Filter::Followed };
                let _ = this.update(cx, |this, cx| this.set_filter(filter, cx));
            },
        );
        let scopes = [
            ("thread_inbox.scope_all", Scope::All),
            ("thread_inbox.scope_participated", Scope::Participated),
            ("thread_inbox.scope_mentioned", Scope::Mentioned),
            ("thread_inbox.scope_others", Scope::Others),
        ];
        let chips = div().flex_none().flex().flex_wrap().justify_center().gap(px(4.)).px(px(12.)).children(scopes.map(
            |(key, scope)| {
                panels::chip(key, t(key), self.scope == scope)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_scope(scope, cx)))
            },
        ));
        let content = match self.stage {
            Stage::Loading => panels::loading().into_any_element(),
            Stage::Failed => panels::failed(cx.listener(|this, _, _, cx| this.reload(cx))).into_any_element(),
            Stage::Empty => {
                let caught_up = self.scope == Scope::All && self.filter == Filter::Unread;
                panels::blank(
                    if caught_up { IconName::CheckCheck } else { IconName::MessagesSquare },
                    t(empty_title(self.filter, self.scope)),
                )
                .when(caught_up, |page| page.child(panels::sub(t("thread_inbox.caught_up")).text_center()))
                .into_any_element()
            }
            Stage::List => {
                let rows: Vec<_> = self.visible().map(|entry| self.row(entry, window, cx)).collect();
                let more = self
                    .next
                    .is_some()
                    .then(|| panels::more(self.loading, cx.listener(|this, _, _, cx| this.load_more(cx))));
                panels::scroll(
                    "inbox-rows",
                    &self.scroll,
                    div().flex().flex_col().gap(px(2.)).pb(px(8.)).children(rows).children(more),
                )
                .into_any_element()
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(6.))
            .child(self.head(cx))
            .child(div().px(px(12.)).child(tabs))
            .child(chips)
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_list_the_chip_empties_reads_on_before_it_says_so() {
        assert_eq!(stage(3, true, true), Stage::List);
        assert_eq!(stage(0, true, true), Stage::Loading);
        assert_eq!(stage(0, true, false), Stage::List, "the load-more button is still to press");
        assert_eq!(stage(0, false, false), Stage::Empty);
    }

    #[test]
    fn a_chip_names_its_own_emptiness_in_both_tabs() {
        assert_eq!(empty_title(Filter::Unread, Scope::All), "thread_inbox.none_unread");
        assert_eq!(empty_title(Filter::Followed, Scope::All), "thread_inbox.none_followed");
        assert_eq!(empty_title(Filter::Unread, Scope::Others), empty_title(Filter::Followed, Scope::Others));
    }
}
