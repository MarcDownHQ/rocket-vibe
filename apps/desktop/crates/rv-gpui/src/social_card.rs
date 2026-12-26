//! What a Vibez message shares beside words: a GIF or a sticker, a poll, a
//! game night. Votes and answers go to the server, whose new version of the
//! message shows them.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::sync::Arc;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::social::{AnswerSocial, ClosePoll, SaveSticker, SocialCard};
use rv_core::native::{Error, NativeSession, room_operation_id};
use rv_core::store::MessageRow;
use rv_desktop::i18n::{locale, t};

use crate::media;
use crate::pictures::room;
use crate::rows::{Emit, RowCx, RowEvent};
use crate::style::{self, fs, readable};
use crate::ui::{Pressable, Tasks};

/// The longest side a GIF's or a sticker's picture is kept at.
const PICTURE: u32 = 512;

struct Card {
    session: Arc<NativeSession>,
    message: String,
    reminder: Option<rv_core::reminders::GameReminder>,
    mine: bool,
    emit: Emit,
    card: SocialCard,
    /// What is ticked in a poll and not sent yet.
    ticked: Option<BTreeSet<u32>>,
    picture: Option<Arc<RenderImage>>,
    busy: bool,
    saved: bool,
    error: Option<String>,
}

/// The choices of a poll not sent yet, and the votes they were made on.
type Choices = (BTreeSet<u32>, BTreeSet<u32>);

thread_local! {
    /// By message: a room left and opened again still shows them.
    static CHOICES: RefCell<HashMap<String, Choices>> = RefCell::default();
}

/// What was ticked on `message` since the votes `now` it holds.
fn kept_choices(message: &str, now: &BTreeSet<u32>) -> Option<BTreeSet<u32>> {
    CHOICES.with_borrow(|all| all.get(message).filter(|(votes, _)| votes == now).map(|(_, ticked)| ticked.clone()))
}

pub fn draw(
    session: &Arc<NativeSession>,
    row: &MessageRow,
    card: &SocialCard,
    cx_: &RowCx,
    cx: &mut App,
) -> AnyElement {
    let (from, shown, emit) = (session.clone(), card.clone(), cx_.emit.clone());
    let (message, mine) = (row.id.clone(), row.author_id == session.info.user_id);
    let ticked = kept_choices(&message, &voted(card, &session.info.user_id));
    let reminder = rv_core::reminders::GameReminder::from_row(row);
    let view = cx_.kept.get(&cx_.id, "social", cx, move |cx| {
        let mut view = Card {
            session: from,
            message,
            reminder: None,
            mine,
            emit,
            card: shown,
            ticked,
            picture: None,
            busy: false,
            saved: false,
            error: None,
        };
        view.load(cx);
        view
    });
    view.update(cx, |view, _| {
        view.reminder = reminder;
        if view.card != *card {
            let me = &view.session.info.user_id;
            if voted(&view.card, me) != voted(card, me) {
                view.ticked = None;
                CHOICES.with_borrow_mut(|all| all.remove(&view.message));
            }
            view.card = card.clone();
        }
    });
    view.into_any_element()
}

/// What `me` voted for in a poll.
fn voted(card: &SocialCard, me: &str) -> BTreeSet<u32> {
    let SocialCard::Poll { options, .. } = card else { return BTreeSet::new() };
    (0u32..).zip(options).filter(|(_, option)| option.voters.iter().any(|id| id == me)).map(|(at, _)| at).collect()
}

/// Whether a poll takes no more votes.
fn ended(closed: bool, closes_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> bool {
    closed || closes_at.is_some_and(|at| chrono::DateTime::parse_from_rfc3339(at).is_ok_and(|at| at <= now))
}

/// The choices once the one `at` is pressed: added or taken out where several
/// are allowed, else alone.
fn ticked(mut choices: BTreeSet<u32>, at: u32, multiple: bool) -> BTreeSet<u32> {
    if !multiple {
        return BTreeSet::from([at]);
    }
    if !choices.remove(&at) {
        choices.insert(at);
    }
    choices
}

impl Card {
    fn load(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.card, SocialCard::Image { .. }) {
            return;
        }
        let (session, message) = (self.session.clone(), self.message.clone());
        let picture = async move {
            let bytes = session.card_image(&message).await.ok()?.bytes;
            tokio::task::spawn_blocking(move || media::decode(&bytes, PICTURE)).await.ok().flatten()
        };
        cx.work(picture, |this: &mut Self, picture, cx| {
            this.picture = picture;
            cx.notify();
        });
    }

    fn ask<R: Send + 'static>(
        &mut self,
        ask: impl Future<Output = Result<R, Error>> + Send + 'static,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self) + 'static,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.work(ask, |this: &mut Self, answer, cx| {
            this.busy = false;
            match answer {
                Ok(_) => done(this),
                Err(error) => this.error = Some(error.to_string()),
            }
            cx.notify();
        });
    }

    fn answer(&mut self, choices: Vec<u32>, cx: &mut Context<Self>) {
        let (session, id) = (self.session.clone(), self.message.clone());
        let answer = AnswerSocial { operation_id: room_operation_id(), choices };
        self.ask(async move { session.answer_social(&id, &answer).await }, cx, |_| {});
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let (session, id) = (self.session.clone(), self.message.clone());
        let close = ClosePoll { operation_id: room_operation_id() };
        self.ask(async move { session.close_poll(&id, &close).await }, cx, |_| {});
    }

    fn save(&mut self, name: String, url: String, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let sticker = SaveSticker { operation_id: room_operation_id(), name, url };
        self.ask(async move { session.save_sticker(&sticker).await }, cx, |this| this.saved = true);
    }

    fn image(&self, title: &str, url: &str, by: Option<&str>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Its size is not known before it is here: its room does not change then.
        let frame =
            room("picture", 240., 200.).children(self.picture.clone().map(|picture| {
                img(picture).id("frames").absolute().inset_0().size_full().object_fit(ObjectFit::Contain)
            }));
        let (name, url) = (title.chars().take(100).collect::<String>(), url.to_owned());
        let words = t(if self.saved { "social.saved" } else { "social.save_to_sticker_shelf" });
        vec![
            frame.into_any_element(),
            heading(title).into_any_element(),
            line(by.map(|by| format!("Powered By {by}")).unwrap_or_default()).into_any_element(),
            Button::new("save")
                .label(words)
                .disabled(self.busy || self.saved)
                .on_click(cx.listener(move |this, _, _, cx| this.save(name.clone(), url.clone(), cx)))
                .into_any_element(),
        ]
    }

    fn poll(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let SocialCard::Poll { question, options, multiple, closes_at, closed } = &self.card else {
            return Vec::new();
        };
        let over = ended(*closed, closes_at.as_deref(), chrono::Utc::now());
        let me = &self.session.info.user_id;
        let chosen = self.ticked.clone().unwrap_or_else(|| voted(&self.card, me));
        let mut out = vec![heading(question).into_any_element()];
        for (at, option) in (0u32..).zip(options) {
            let (on, multiple, before) = (chosen.contains(&at), *multiple, chosen.clone());
            let words = format!("{} · {}", option.label, option.voters.len());
            out.push(
                pick(("option", at), words, None, on, multiple, over)
                    .when(!over, |row| {
                        row.on_click(cx.listener(move |this, _, _, cx| {
                            let now = ticked(before.clone(), at, multiple);
                            let votes = voted(&this.card, &this.session.info.user_id);
                            CHOICES.with_borrow_mut(|all| all.insert(this.message.clone(), (votes, now.clone())));
                            this.ticked = Some(now);
                            cx.notify();
                        }))
                    })
                    .into_any_element(),
            );
        }
        if over {
            out.push(line(t("social.closed")).into_any_element());
            return out;
        }
        let choices: Vec<u32> = chosen.into_iter().collect();
        out.push(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    Button::new("vote")
                        .primary()
                        .label(t("social.vote"))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, _, cx| this.answer(choices.clone(), cx))),
                )
                .child(
                    Button::new("clear")
                        .label(t("social.clear"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.answer(Vec::new(), cx))),
                )
                .when(self.mine, |row| {
                    row.child(
                        Button::new("close")
                            .label(t("social.close"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    )
                })
                .into_any_element(),
        );
        out
    }

    fn night(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let SocialCard::GameNight { title, starts_at, description, going, maybe, declined } = &self.card else {
            return Vec::new();
        };
        let at = chrono::DateTime::parse_from_rfc3339(starts_at).ok();
        let when = at.map(|at| at.with_timezone(&chrono::Local).format_localized("%a %d %b · %H:%M", locale()));
        let ahead = at.is_some_and(|at| at > chrono::Utc::now());
        let me = &self.session.info.user_id;
        let answers = [("social.going", going), ("social.maybe", maybe), ("social.declined", declined)];
        let buttons = (0u32..).zip(answers).map(|(choice, (words, people))| {
            Button::new(words)
                .label(format!("{} · {}", t(words), people.len()))
                .when(people.contains(me), |b| b.primary())
                .disabled(!ahead || self.busy)
                .on_click(cx.listener(move |this, _, _, cx| this.answer(vec![choice], cx)))
        });
        let mut out = vec![
            heading(title).into_any_element(),
            line(when.map_or_else(|| starts_at.clone(), |when| when.to_string())).into_any_element(),
            div().text_size(fs(14.)).line_height(fs(20.)).child(readable(description.clone())).into_any_element(),
            div().flex().flex_wrap().gap(px(8.)).children(buttons).into_any_element(),
        ];
        if let (Some(draft), Some(start)) = (self.reminder.clone(), at.map(|a| a.timestamp()))
            && rv_core::reminders::game_due(start, chrono::Utc::now().timestamp()).is_some()
        {
            let title = title.clone();
            out.push(
                Button::new("game-reminder")
                    .label(t("social.remind_me_beforehand"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let result = draft.save(&crate::reminders::store(), &this.session, &title, start);
                        crate::reminders::check(cx);
                        crate::ui::toast(result, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if self.session.voice_supported() {
            let emit = self.emit.clone();
            out.push(
                Button::new("voice")
                    .label(t("social.join_voice"))
                    .on_click(move |_, _, cx| emit.send(RowEvent::VoiceCall { ring: false }, cx))
                    .into_any_element(),
            );
        }
        out
    }
}

fn heading(text: &str) -> Div {
    div().text_size(fs(15.)).line_height(fs(21.)).font_weight(style::BLACK).child(readable(text.to_owned()))
}

fn line(text: impl Into<SharedString>) -> Div {
    div().text_size(fs(12.5)).line_height(fs(17.)).text_color(rgb(style::MUTED)).child(readable(text.into()))
}

/// A choice in a list: a box where several may be ticked, else a round one.
pub fn pick(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    detail: Option<String>,
    on: bool,
    several: bool,
    disabled: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let role = if several { Role::CheckBox } else { Role::RadioButton };
    let mark = div()
        .flex_none()
        .size(px(18.))
        .rounded(px(if several { 5. } else { 9. }))
        .border(px(1.5))
        .border_color(rgb(if on { style::PINK } else { style::FAINT }))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |mark| {
            mark.child(div().size(px(10.)).rounded(px(if several { 2. } else { 5. })).bg(rgb(style::PINK)))
        });
    div()
        .id(id)
        .role(role)
        .aria_label(label.clone())
        .aria_toggled(on.into())
        .aria_disabled(disabled)
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(6.))
        .py(px(4.))
        .rounded(px(8.))
        .text_size(fs(14.))
        .line_height(fs(20.))
        .map(|row| {
            if disabled {
                return row.opacity(0.7);
            }
            row.pressable(role).cursor_pointer().hover(|row| row.bg(rgb(style::RAISED)))
        })
        .child(mark)
        .child(div().flex_1().min_w_0().child(readable(label)).children(detail.map(line)))
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = match &self.card {
            SocialCard::Image { title, url, powered_by, .. } => self.image(title, url, powered_by.as_deref(), cx),
            SocialCard::Poll { .. } => self.poll(cx),
            SocialCard::GameNight { .. } => self.night(cx),
        };
        div()
            .mt(px(8.))
            .max_w(px(460.))
            .p(px(14.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(0x30294A))
            .bg(rgb(style::CARD))
            .text_color(rgb(style::TITLE))
            .children(parts)
            .children(self.error.clone().map(|error| line(error).text_color(rgb(style::DANGER))))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use rv_core::native::social::PollOption;

    use super::*;

    #[test]
    fn a_poll_ends_when_closed_or_past_its_time() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-25T12:00:00Z").unwrap().to_utc();
        assert!(ended(true, None, now));
        assert!(ended(false, Some("2026-12-25T12:00:00Z"), now));
        assert!(!ended(false, Some("2026-12-25T13:00:00Z"), now));
        assert!(!ended(false, Some("soon"), now));
    }

    #[test]
    fn my_vote_is_read_apart_from_the_others() {
        let poll = |voters: [&[&str]; 2]| SocialCard::Poll {
            question: "Lunch?".into(),
            options: voters
                .iter()
                .zip(["Pizza", "Curry"])
                .map(|(voters, label)| PollOption {
                    label: label.into(),
                    voters: voters.iter().map(|id| (*id).to_owned()).collect(),
                })
                .collect(),
            multiple: false,
            closes_at: None,
            closed: false,
        };
        assert_eq!(voted(&poll([&["me"], &[]]), "me"), voted(&poll([&["me", "you"], &[]]), "me"));
        assert_ne!(voted(&poll([&["me"], &[]]), "me"), voted(&poll([&[], &["me"]]), "me"));
    }

    #[test]
    fn one_choice_replaces_the_other_unless_several_are_allowed() {
        let one = BTreeSet::from([1]);
        assert_eq!(ticked(one.clone(), 2, false), BTreeSet::from([2]));
        assert_eq!(ticked(one.clone(), 2, true), BTreeSet::from([1, 2]));
        assert!(ticked(one, 1, true).is_empty());
    }
}
