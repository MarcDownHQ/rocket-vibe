//! Scheduled messages on a Vibez server (`scheduled_messages`): the "Send
//! later" menu by the send button, the list of the ones waiting, and "Pick a
//! time". The rule every app follows is in `brain/features/scheduled-messages.md`;
//! times and words come from `rv_core::native::scheduled`.

use std::rc::Rc;
use std::sync::Arc;

use chrono::{DateTime, Datelike, Days, Duration, Local, Months, NaiveDate, TimeZone, Timelike, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::{NativeSession, scheduled};
use rv_desktop::i18n::{self, t};

use crate::style::{self, fs, readable};
use crate::ui::{self, MenuItem, Pressable, Tasks, icon_button};

/// How often the list is read again: a message that left does so silently.
const REFRESH_MILLIS: u64 = 60_000;

pub enum SchedulerEvent {
    Report(SharedString),
    /// This text is scheduled: the field may let go of it.
    Scheduled(String),
}

/// One composer's scheduled messages: its room's (or its thread's only).
pub struct Scheduler {
    session: Arc<NativeSession>,
    room: String,
    root: Option<String>,
    items: Vec<scheduled::ScheduledMessage>,
    /// Being cancelled.
    leaving: Vec<String>,
    /// Reads in flight: only the latest one's answer is shown.
    reads: u64,
}

impl EventEmitter<SchedulerEvent> for Scheduler {}

impl Scheduler {
    pub fn new(session: Arc<NativeSession>, room: &str, root: Option<&str>, cx: &mut Context<Self>) -> Self {
        let mut this = Scheduler {
            session,
            room: room.to_owned(),
            root: root.map(str::to_owned),
            items: Vec::new(),
            leaving: Vec::new(),
            reads: 0,
        };
        this.refresh(cx);
        this.again(cx);
        this
    }

    fn again(&mut self, cx: &mut Context<Self>) {
        cx.later(REFRESH_MILLIS, |this, cx| {
            this.refresh(cx);
            this.again(cx);
        });
    }

    pub fn serves(&self, session: &Arc<NativeSession>, room: &str, root: Option<&str>) -> bool {
        Arc::ptr_eq(&self.session, session) && self.room == room && self.root.as_deref() == root
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    /// Reads the list from the server.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reads += 1;
        let (read, session, room) = (self.reads, self.session.clone(), self.room.clone());
        cx.work(async move { session.scheduled_messages(&room).await }, move |this, list, cx| {
            // Offline or refused: the last list stays.
            if let Ok(list) = list
                && this.reads == read
            {
                let root = &this.root;
                this.items = list.into_iter().filter(|m| root.is_none() || m.reply_to == *root).collect();
                this.leaving.clear();
                cx.notify();
            }
        });
    }

    fn cancel(&mut self, id: String, cx: &mut Context<Self>) {
        self.leaving.push(id.clone());
        let session = self.session.clone();
        cx.work(async move { session.cancel_scheduled(&id).await }, |this, done, cx| {
            if let Err(error) = done {
                this.leaving.clear();
                cx.emit(SchedulerEvent::Report(t(scheduled::error_key(error.code())).into()));
            }
            this.refresh(cx);
        });
        cx.notify();
    }

    pub fn schedule(&mut self, text: String, at: DateTime<Utc>, cx: &mut Context<Self>) {
        let (session, room, root, sent) = (self.session.clone(), self.room.clone(), self.root.clone(), text.clone());
        cx.work(
            async move { session.schedule_message(&room, root.as_deref(), &text, at).await },
            move |this, made, cx| {
                let notice = match made {
                    Ok(made) => {
                        cx.emit(SchedulerEvent::Scheduled(sent));
                        scheduled::scheduled_notice(scheduled::send_at(&made).unwrap_or(at))
                    }
                    Err(error) => t(scheduled::error_key(error.code())).to_owned(),
                };
                cx.emit(SchedulerEvent::Report(notice.into()));
                this.refresh(cx);
            },
        );
    }
}

/// The messages waiting: time, text, and Cancel; a failed one says it could
/// not be sent (and why) and offers Remove.
struct Waiting(Entity<Scheduler>);

/// Opens the list over `at`; a click outside closes it with nothing cancelled.
pub fn open_list(scheduler: &Entity<Scheduler>, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    scheduler.update(cx, |scheduler, cx| scheduler.refresh(cx));
    let list = cx.new(|cx| {
        cx.observe_in(scheduler, window, |_, scheduler, window, cx| {
            if scheduler.read(cx).items.is_empty() {
                ui::close_popup(window, cx);
            }
            cx.notify();
        })
        .detach();
        Waiting(scheduler.clone())
    });
    ui::popover(at, Anchor::BottomLeft, list, window, cx);
}

/// What a waiting message's first line says.
fn heading(item: &scheduled::ScheduledMessage, in_thread: bool, now: &DateTime<Local>) -> (String, bool) {
    if item.state == scheduled::ScheduledState::Failed {
        let failed = t("scheduled.failed");
        let words = match scheduled::failure_key(item.error.as_deref()) {
            Some(reason) => format!("{failed}: {}", t(reason)),
            None => failed.to_owned(),
        };
        return (words, true);
    }
    let when = scheduled::send_at(item).map(|at| scheduled::when(at, now)).unwrap_or_else(|| item.send_at.clone());
    match item.reply_to {
        Some(_) if !in_thread => (format!("{when} · {}", t("scheduled.thread")), false),
        _ => (when, false),
    }
}

impl Render for Waiting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scheduler = self.0.read(cx);
        let now = Local::now();
        let rows: Vec<AnyElement> = scheduler
            .items
            .iter()
            .enumerate()
            .map(|(at, item)| {
                let (when, failed) = heading(item, scheduler.root.is_some(), &now);
                let (this, id) = (self.0.clone(), item.id.clone());
                let leaving = scheduler.leaving.contains(&item.id);
                line(at, when.into(), None, item.text.clone().into())
                    .when(failed, |row| row.text_color(rgb(style::DANGER)))
                    .child(
                        Button::new(("scheduled-cancel", at))
                            .ghost()
                            .small()
                            .label(t(if failed { "scheduled.remove" } else { "scheduled.cancel" }))
                            .disabled(leaving)
                            .on_click(move |_, _, cx| this.update(cx, |this, cx| this.cancel(id.clone(), cx))),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .w(px(380.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(fs(14.)).font_weight(style::BLACK).child(readable(t("scheduled.title"))))
            .child(div().max_h(px(360.)).overflow_y_scrollbar().flex().flex_col().gap(px(4.)).children(rows))
    }
}

/// A row of a list of what is to come: when, about what, its words.
pub fn line(at: usize, when: SharedString, about: Option<SharedString>, words: SharedString) -> Stateful<Div> {
    div()
        .id(("to-come", at))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(rgb(style::RAISED))
        .text_color(rgb(style::CYAN))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(fs(12.5)).font_weight(style::BOLD).child(readable(when)))
                .children(about.map(|about| {
                    div().truncate().text_size(fs(12.5)).text_color(rgb(style::MUTED)).child(readable(about))
                }))
                .child(div().text_size(fs(13.5)).text_color(rgb(style::TEXT)).line_clamp(2).child(readable(words))),
        )
}

/// The "Send later" choices, over the chevron by the send button.
pub fn menu(
    at: Point<Pixels>,
    choose: impl Fn(DateTime<Utc>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let choose: Chosen = Rc::new(choose);
    let (hour, morning, pick) = (choose.clone(), choose.clone(), choose);
    let items = [
        MenuItem::heading(t("scheduled.send_later")),
        MenuItem::plain(t("scheduled.in_hour"), move |window, cx| hour(scheduled::in_one_hour(Utc::now()), window, cx)),
        MenuItem::plain(t("scheduled.tomorrow_morning"), move |window, cx| {
            morning(scheduled::tomorrow_morning(&Local::now()), window, cx);
        }),
        MenuItem::plain(t("scheduled.pick"), move |window, cx| {
            let words = PickWords {
                heading: t("scheduled.pick"),
                hint: t("scheduled.pick_hint"),
                cancel: t("scheduled.cancel"),
                confirm: t("scheduled.schedule"),
            };
            pick_time(words, scheduled::accepted, pick.clone(), window, cx);
        }),
    ];
    ui::popup(at, Anchor::BottomRight, move |_, _| ui::menu_rows(&items), window, cx);
}

pub type Chosen = Rc<dyn Fn(DateTime<Utc>, &mut Window, &mut App)>;

/// The words of a "Pick a time" dialog.
#[derive(Clone, Copy)]
pub struct PickWords {
    pub heading: &'static str,
    pub hint: &'static str,
    pub cancel: &'static str,
    pub confirm: &'static str,
}

/// A date and a time, the confirming button on while `accepted(at, now)`
/// holds; also the reminders' (`crate::reminders`).
pub fn pick_time(
    words: PickWords,
    accepted: fn(DateTime<Utc>, DateTime<Utc>) -> bool,
    chosen: Chosen,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| TimePicker::new(words, accepted, chosen, window, cx));
    ui::dialog(words.heading, 360., view, window, cx);
}

struct TimePicker {
    words: PickWords,
    accepted: fn(DateTime<Utc>, DateTime<Utc>) -> bool,
    chosen: Chosen,
    day: NaiveDate,
    /// The first day of the month on show.
    month: NaiveDate,
    hour: Entity<InputState>,
    minute: Entity<InputState>,
}

/// An hour from now, on the next quarter.
fn proposed(now: DateTime<Local>) -> DateTime<Local> {
    let start = now + Duration::hours(1);
    start + Duration::minutes(i64::from((15 - start.minute() % 15) % 15))
}

/// The weeks shown for a month, Monday first, its neighbours' days filling them.
fn weeks(month: NaiveDate) -> Vec<NaiveDate> {
    let first = month - Days::new(u64::from(month.weekday().num_days_from_monday()));
    let next = month + Months::new(1);
    let days: Vec<NaiveDate> = first.iter_days().take(42).collect();
    let shown = if days[35] >= next { 35 } else { 42 };
    days[..shown].to_vec()
}

fn instant(day: NaiveDate, hour: &str, minute: &str) -> Option<DateTime<Utc>> {
    let naive = day.and_hms_opt(hour.trim().parse().ok()?, minute.trim().parse().ok()?, 0)?;
    Local.from_local_datetime(&naive).earliest().map(|at| at.with_timezone(&Utc))
}

impl TimePicker {
    fn new(
        words: PickWords,
        accepted: fn(DateTime<Utc>, DateTime<Utc>) -> bool,
        chosen: Chosen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let start = proposed(Local::now());
        let day = start.date_naive();
        let mut field = |value: u32| {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(format!("{value:02}")));
            cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.confirm(window, cx),
                _ => {}
            })
            .detach();
            field
        };
        let (hour, minute) = (field(start.hour()), field(start.minute()));
        TimePicker { words, accepted, chosen, day, month: day.with_day(1).unwrap_or(day), hour, minute }
    }

    fn instant(&self, cx: &App) -> Option<DateTime<Utc>> {
        instant(self.day, &self.hour.read(cx).value(), &self.minute.read(cx).value())
            .filter(|at| (self.accepted)(*at, Utc::now()))
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.instant(cx) else { return };
        window.close_dialog(cx);
        (self.chosen)(at, window, cx);
    }

    fn turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        let one = Months::new(1);
        self.month = if forward { self.month + one } else { self.month - one };
        cx.notify();
    }

    fn clock(&self, id: &'static str, field: &Entity<InputState>, limit: u32) -> impl IntoElement {
        let name = t(if limit == 24 { "scheduled.hour" } else { "scheduled.minute" });
        let step = |id: &'static str, face: IconName, by: u32| {
            let field = field.clone();
            let sign = if by == 1 { '+' } else { '-' };
            icon_button(id, face, format!("{name} {sign}")).xsmall().on_click(move |_, window, cx| {
                field.update(cx, |field, cx| {
                    let now = field.value().trim().parse::<u32>().unwrap_or(0);
                    field.set_value(format!("{:02}", (now + by) % limit), window, cx);
                    cx.notify();
                });
            })
        };
        let (up, down) = if limit == 24 { ("hour-up", "hour-down") } else { ("minute-up", "minute-down") };
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(2.))
            .child(div().w(px(48.)).child(Input::new(field).aria_label(name)))
            .child(div().flex().flex_col().child(step(up, IconName::ChevronUp, 1)).child(step(
                down,
                IconName::ChevronDown,
                limit - 1,
            )))
    }
}

impl Render for TimePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let today = Local::now().date_naive();
        let days = weeks(self.month);
        let names: Vec<String> =
            days[..7].iter().map(|day| day.format_localized("%a", i18n::locale()).to_string()).collect();
        let cell = || div().h(px(32.)).flex_1().flex().items_center().justify_center().rounded(px(8.));
        let grid = days.chunks(7).enumerate().map(|(week, row)| {
            div().flex().gap(px(2.)).children(row.iter().enumerate().map(|(at, day)| {
                let (day, picked) = (*day, *day == self.day);
                cell()
                    .id(("day", week * 7 + at))
                    .pressable(Role::Button)
                    .aria_label(day.format_localized("%A %-d %B %Y", i18n::locale()).to_string())
                    .cursor_pointer()
                    .text_color(rgb(if day.month() == self.month.month() { style::TITLE } else { style::DIM }))
                    .when(day == today, |cell| cell.border_1().border_color(rgb(style::VIOLET)))
                    .map(|cell| match picked {
                        true => {
                            cell.bg(style::accent_gradient(135.)).text_color(rgb(style::INK)).font_weight(style::BLACK)
                        }
                        false => cell.hover(|cell| cell.bg(rgb(style::BORDER))),
                    })
                    .child(readable(day.day().to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.day = day;
                        cx.notify();
                    }))
            }))
        });
        let valid = self.instant(cx).is_some();
        let named = |month: NaiveDate| month.format_localized("%B %Y", i18n::locale()).to_string();
        let one = Months::new(1);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(fs(14.))
            .child(div().text_color(rgb(style::NAME)).child(readable(self.words.hint)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        icon_button("month-before", IconName::ChevronLeft, named(self.month - one))
                            .on_click(cx.listener(|this, _, _, cx| this.turn(false, cx))),
                    )
                    .child(div().flex_1().text_center().font_weight(style::BOLD).child(readable(named(self.month))))
                    .child(
                        icon_button("month-after", IconName::ChevronRight, named(self.month + one))
                            .on_click(cx.listener(|this, _, _, cx| this.turn(true, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .text_size(fs(13.))
                    .child(
                        div().flex().gap(px(2.)).text_color(rgb(style::MUTED)).children(
                            names.into_iter().enumerate().map(|(at, name)| cell().id(at).child(readable(name))),
                        ),
                    )
                    .children(grid),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .child(div().mr(px(6.)).child(readable(t("scheduled.time"))))
                    .child(self.clock("hour", &self.hour, 24))
                    .child(readable(":"))
                    .child(self.clock("minute", &self.minute, 60)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("pick-cancel")
                            .label(self.words.cancel)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("pick-confirm")
                            .primary()
                            .label(self.words.confirm)
                            .disabled(!valid)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn the_first_time_offered_is_a_quarter_at_least_an_hour_away() {
        let at = |h, m| Local.with_ymd_and_hms(2027, 1, 12, h, m, 0).unwrap();
        assert_eq!(proposed(at(9, 0)), at(10, 0));
        assert_eq!(proposed(at(9, 1)), at(10, 15));
        assert_eq!(proposed(at(9, 50)), at(11, 0));
    }

    #[test]
    fn a_month_shows_whole_weeks_from_monday() {
        // February 2027 starts on a Monday and fills four weeks.
        let february = weeks(day(2027, 2, 1));
        assert_eq!((february[0], february.len()), (day(2027, 2, 1), 35));
        // May 2027 starts on a Saturday and ends in a sixth week.
        let may = weeks(day(2027, 5, 1));
        assert_eq!((may[0], may.len()), (day(2027, 4, 26), 42));
        assert!(may.contains(&day(2027, 5, 31)));
    }

    #[test]
    fn a_time_that_is_none_stands_for_no_instant() {
        let monday = day(2027, 1, 11);
        let at = instant(monday, "08", "30").unwrap().with_timezone(&Local);
        assert_eq!((at.date_naive(), at.hour(), at.minute()), (monday, 8, 30));
        for (hour, minute) in [("24", "00"), ("8", "60"), ("", "00"), ("a", "1")] {
            assert!(instant(monday, hour, minute).is_none());
        }
    }
}
