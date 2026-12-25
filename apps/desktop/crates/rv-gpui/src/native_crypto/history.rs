//! The history another device of mine shares with this one: asked here,
//! reviewed and shared there.

use std::cell::RefCell;
use std::collections::BTreeMap;

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::history::{HistoryApproval, HistoryOffer, ImportProgress};
use rv_core::native::crypto::enrollment::{Access, Stage};
use rv_desktop::i18n::{t, tf, tn};

use super::Page;
use crate::native_form as form;
use crate::ui;

pub(super) struct State {
    title: &'static str,
    detail: String,
    /// The devices asking, each taken once it is reviewed.
    offers: Vec<Option<HistoryOffer>>,
}

impl Default for State {
    fn default() -> Self {
        State { title: "crypto.history_idle", detail: String::new(), offers: Vec::new() }
    }
}

pub(super) enum Action {
    Request,
    Import,
    Offers,
    Preview(Box<HistoryOffer>),
    Share(Box<HistoryApproval>, bool),
    Resume,
}

pub(super) enum Outcome {
    Requested(String),
    Imported(ImportProgress),
    Offers(Vec<HistoryOffer>),
    Preview(Box<HistoryApproval>),
    Shared,
    Resumed(bool),
}

const ACTIONS: [&str; 4] =
    ["crypto.history_request", "crypto.history_import", "crypto.history_offers", "crypto.history_resume"];

pub(super) async fn perform(access: &Access, action: Action) -> Result<Outcome, Error> {
    Ok(match action {
        Action::Request => Outcome::Requested(access.request_history().await?),
        Action::Import => Outcome::Imported(access.import_history().await?),
        Action::Offers => Outcome::Offers(access.history_offers().await?),
        Action::Preview(offer) => Outcome::Preview(Box::new(access.preview_history(*offer).await?)),
        Action::Share(approval, delegate) => {
            access.share_history(*approval, delegate).await?;
            Outcome::Shared
        }
        Action::Resume => Outcome::Resumed(access.resume_history_share().await?),
    })
}

impl Page {
    pub(super) fn show_history(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        let (title, detail) = match outcome {
            Outcome::Requested(fingerprint) => ("crypto.history_requested", fingerprint),
            Outcome::Imported(ImportProgress::Idle) => ("crypto.history_idle", String::new()),
            Outcome::Imported(ImportProgress::Waiting { request }) => ("crypto.history_waiting", request),
            Outcome::Imported(ImportProgress::Done { request }) => ("crypto.history_done", request),
            Outcome::Offers(offers) => {
                self.history.offers = offers.into_iter().map(Some).collect();
                let none = self.history.offers.is_empty();
                (if none { "crypto.history_no_offers" } else { "crypto.history_offers" }, String::new())
            }
            Outcome::Preview(approval) => return self.confirm_history(*approval, window, cx),
            Outcome::Shared => {
                self.history.offers.clear();
                ("crypto.history_shared", String::new())
            }
            Outcome::Resumed(resumed) => {
                (if resumed { "crypto.history_shared" } else { "crypto.history_idle" }, String::new())
            }
        };
        (self.history.title, self.history.detail) = (title, detail);
    }

    /// The rooms by their names when this device knows them.
    fn shared_rooms(&self, approval: &HistoryApproval) -> String {
        let rooms = self.keys.session.store.rooms().unwrap_or_default();
        let names: BTreeMap<String, String> = rooms.into_iter().map(|room| (room.id, room.name)).collect();
        let line = |room: &String, documents: u64| {
            let count = tn("crypto.history_messages", i64::try_from(documents).unwrap_or(i64::MAX));
            format!("{} · {count}", names.get(room).unwrap_or(room))
        };
        approval.periods.iter().map(|period| line(&period.room, period.documents)).collect::<Vec<_>>().join("\n")
    }

    fn confirm_history(&mut self, approval: HistoryApproval, window: &mut Window, cx: &mut Context<Self>) {
        if approval.periods.is_empty() {
            return ui::notice(t("crypto.history_share"), t("crypto.history_nothing"), t("actions.cancel"), window, cx);
        }
        let delegable = approval.can_delegate;
        let mut body = format!(
            "{}\n\n{}\n{}\n\n{}",
            t("crypto.history_share_body"),
            approval.device,
            approval.fingerprint,
            self.shared_rooms(&approval)
        );
        if delegable {
            body = format!("{body}\n\n{}", t("crypto.history_delegate_body"));
        }
        let (page, epoch) = (cx.weak_entity(), self.epoch);
        let staged = std::rc::Rc::new(RefCell::new(Some(approval)));
        let share = move |delegate: bool| {
            let (page, staged) = (page.clone(), staged.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                window.close_dialog(cx);
                let Some(approval) = staged.take() else { return };
                let action = super::Action::History(Action::Share(Box::new(approval), delegate));
                let _ = page.update(cx, |page, cx| page.run_if(epoch, action, window, cx));
            }
        };
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title(t("crypto.history_share"))
                .w(px(460.).min(window.viewport_size().width - px(32.)))
                .overlay_closable(true)
                .child(form::note(body.clone()))
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancel")
                                .label(t("actions.cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .when(delegable, |footer| {
                            footer.child(
                                Button::new("delegate")
                                    .label(t("crypto.history_share_delegate"))
                                    .danger()
                                    .on_click(share(true)),
                            )
                        })
                        .child(Button::new("share").label(t("crypto.history_share")).primary().on_click(share(false))),
                )
        });
    }

    fn press_history(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let action = match index {
            0 => Action::Request,
            1 => Action::Import,
            2 => Action::Offers,
            _ => Action::Resume,
        };
        self.run(super::Action::History(action), window, cx);
    }

    pub(super) fn history_rows(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.view.as_ref().filter(|view| view.stage == Stage::Ready)?;
        let offers = self.history.offers.iter().enumerate().filter_map(|(at, offer)| {
            let offer = offer.as_ref()?;
            let row = form::row(tf("crypto.history_offer", &[("device", &offer.device)]), offer.fingerprint.clone());
            Some(row.child(form::button(
                ("history-review", at),
                t("crypto.history_review"),
                self.idle(),
                cx.listener(move |this, _, window, cx| {
                    if this.idle()
                        && let Some(offer) = this.history.offers.get_mut(at).and_then(Option::take)
                    {
                        this.run(super::Action::History(Action::Preview(Box::new(offer))), window, cx);
                    }
                }),
            )))
        });
        let offers: Vec<_> = offers.collect();
        let buttons = ACTIONS.iter().enumerate().map(|(index, key)| {
            form::button(
                ("history-action", index),
                t(key),
                self.idle(),
                cx.listener(move |this, _, window, cx| this.press_history(index, window, cx)),
            )
        });
        let buttons: Vec<_> = buttons.collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(form::section(t("crypto.history_title")))
                .child(form::note(t("crypto.history_explanation")))
                .child(form::value("history-state", t(self.history.title), self.history.detail.clone()))
                .children(offers)
                .child(div().flex().flex_wrap().gap(px(8.)).children(buttons)),
        )
    }
}
