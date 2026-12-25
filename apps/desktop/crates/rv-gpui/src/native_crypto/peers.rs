//! Someone else's keys: checking who they are, and approving each device they
//! read private rooms with.

use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::Access;
use rv_core::native::crypto::enrollment::peers::{Approval, RootChoice, Trust, View};
use rv_desktop::i18n::t;

use super::Keys;
use crate::ui::Tasks;
use crate::{native_form as form, widgets};

/// The button of a profile that opens this person's keys, over `parent`.
pub fn profile_button<P: 'static>(parent: &Entity<P>, session: Arc<NativeSession>, user: String) -> Button {
    let parent = parent.downgrade();
    form::button("native-crypto-peer", t("crypto.peer_title"), true, move |_, window, cx| {
        let Some(parent) = parent.upgrade() else { return };
        let view = cx.new(|cx| Peer::new(session.clone(), user.clone(), window, cx));
        form::over(&parent, t("crypto.peer_title"), 560., &view, window, cx);
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    First,
    Verify,
    Replace,
    Refresh,
}

const STEPS: [(Step, &str); 4] = [
    (Step::First, "crypto.peer_first"),
    (Step::Verify, "crypto.peer_verify"),
    (Step::Replace, "crypto.peer_replace"),
    (Step::Refresh, "crypto.refresh"),
];

enum Action {
    Step(Step),
    Preview(String),
    Approve(Box<Approval>),
}

enum Outcome {
    View(Box<View>),
    Approval(Box<Approval>),
}

struct Peer {
    keys: Keys,
    user: String,
    busy: bool,
    view: Option<View>,
    approval: Option<Approval>,
    failed: bool,
    confirmed: Entity<InputState>,
    old: Entity<InputState>,
}

fn offered(step: Step, trust: Option<Trust>) -> bool {
    match step {
        Step::Refresh => true,
        Step::First => trust == Some(Trust::Unknown),
        Step::Verify => trust == Some(Trust::Unverified),
        Step::Replace => trust == Some(Trust::Changed),
    }
}

/// What to do next about this person, from their devices approved or not.
fn next_step(trust: Trust, approved: &[bool]) -> Option<&'static str> {
    match trust {
        Trust::Unknown => Some("crypto.peer_next_pin"),
        Trust::Changed => None,
        _ if approved.is_empty() => Some("crypto.peer_no_devices"),
        _ if approved.contains(&false) => Some("crypto.peer_next_devices"),
        _ => Some("crypto.peer_all_approved"),
    }
}

async fn act(
    access: &Access,
    user: String,
    action: Action,
    view: Option<View>,
    confirmed: String,
    old: String,
) -> Result<Outcome, Error> {
    let view = view.ok_or(Error::Session(rv_core::native::Error::Protocol("crypto_peer_changed")));
    let pinned = match action {
        Action::Step(Step::Refresh) => access.peer(user).await?,
        Action::Step(Step::First) => {
            let view = view?;
            let code = view.fingerprint.clone();
            access.pin_peer(view, RootChoice::FirstContact, code, String::new()).await?
        }
        Action::Step(Step::Verify) => access.pin_peer(view?, RootChoice::Verify, confirmed, old).await?,
        Action::Step(Step::Replace) => access.pin_peer(view?, RootChoice::Replace, confirmed, old).await?,
        Action::Preview(device) => {
            return access.preview_peer_device(view?, device).await.map(|v| Outcome::Approval(Box::new(v)));
        }
        Action::Approve(approval) => access.approve_peer_device(*approval).await?,
    };
    Ok(Outcome::View(Box::new(pinned)))
}

impl Peer {
    fn new(session: Arc<NativeSession>, user: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut peer = Peer {
            keys: Keys::new(session),
            user,
            busy: false,
            view: None,
            approval: None,
            failed: false,
            confirmed: cx.new(|cx| InputState::new(window, cx)),
            old: cx.new(|cx| InputState::new(window, cx)),
        };
        peer.run(Action::Step(Step::Refresh), window, cx);
        peer
    }

    fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let view = if matches!(action, Action::Step(Step::Refresh)) { None } else { self.view.take() };
        self.approval = None;
        let typed = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let (confirmed, old) = (typed(&self.confirmed), typed(&self.old));
        let (opening, user) = (self.keys.open(), self.user.clone());
        let work = async move {
            let access = opening.await?;
            let outcome = act(&access, user, action, view, confirmed, old).await;
            Ok::<_, Error>((access, outcome))
        };
        cx.work_in(window, work, |this, result, window, cx| {
            this.busy = false;
            cx.notify();
            let outcome = match result {
                Ok((access, outcome)) => {
                    this.keys.keep(Some(access));
                    outcome
                }
                Err(error) => Err(error),
            };
            this.failed = outcome.is_err();
            (this.view, this.approval) = match outcome {
                Ok(Outcome::View(view)) => (Some(*view), None),
                Ok(Outcome::Approval(approval)) => return this.approval = Some(*approval),
                Err(_) => (None, None),
            };
            for input in [&this.confirmed, &this.old] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        });
    }

    fn device_rows(&self, view: &View, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let reviewable = matches!(view.trust, Trust::Unverified | Trust::Verified);
        let rows = view.devices.iter().enumerate().map(|(at, device)| {
            let row = form::row(device.id.clone(), device.fingerprint.clone());
            if device.approved || !reviewable {
                let state = if device.approved { "crypto.peer_approved" } else { "crypto.peer_pending" };
                return row.child(form::note(t(state)));
            }
            let id = device.id.clone();
            row.child(form::button(
                ("peer-review", at),
                t("crypto.peer_review"),
                !self.busy,
                cx.listener(move |this, _, window, cx| this.run(Action::Preview(id.clone()), window, cx)),
            ))
        });
        rows.collect()
    }
}

impl Render for Peer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = form::body("native-crypto-peer-dialog").child(form::note(t("crypto.peer_help")));
        if let Some(approval) = &self.approval {
            return body
                .child(form::row(t("crypto.peer_device_help"), approval.device.clone()))
                .child(form::value("peer-root", t("crypto.root"), approval.root_fingerprint.clone()))
                .child(form::value("peer-certificate", t("crypto.peer_review"), approval.fingerprint.clone()))
                .child(form::button(
                    "peer-approve",
                    t("crypto.peer_approve"),
                    !self.busy,
                    cx.listener(|this, _, window, cx| {
                        if let Some(approval) = this.approval.take() {
                            this.run(Action::Approve(Box::new(approval)), window, cx);
                        }
                    }),
                ));
        }
        let trust = self.view.as_ref().map(|view| view.trust);
        let status = match (&self.view, self.failed) {
            (_, true) => form::row(t("crypto.failed"), t("crypto.peer_prepare")),
            (Some(view), _) => {
                let approved: Vec<_> = view.devices.iter().map(|device| device.approved).collect();
                let title = match view.trust {
                    Trust::Unknown => "crypto.peer_unknown",
                    Trust::Unverified => "crypto.peer_unverified",
                    Trust::Verified => "crypto.peer_verified",
                    Trust::Changed => "crypto.peer_changed",
                };
                form::row(t(title), next_step(view.trust, &approved).map(t).unwrap_or_default())
            }
            (None, false) => form::row(t("crypto.loading"), ""),
        };
        let steps = STEPS.into_iter().filter(|(step, _)| offered(*step, trust)).enumerate().map(|(at, (step, key))| {
            form::button(
                ("peer-step", at),
                t(key),
                !self.busy,
                cx.listener(move |this, _, window, cx| this.run(Action::Step(step), window, cx)),
            )
        });
        let steps: Vec<_> = steps.collect();
        let changed = trust == Some(Trust::Changed);
        body.child(status)
            .when_some(self.view.as_ref(), |body, view| {
                body.child(form::value("peer-root", t("crypto.root"), view.fingerprint.clone())).when(changed, |body| {
                    body.child(form::value(
                        "peer-previous",
                        t("crypto.peer_previous"),
                        view.previous_fingerprint.clone(),
                    ))
                })
            })
            .when(changed, |body| body.child(widgets::pill_field(t("crypto.peer_previous"), &self.old, window, cx)))
            .when(matches!(trust, Some(Trust::Unverified | Trust::Changed)), |body| {
                body.child(widgets::pill_field(t("crypto.peer_confirm"), &self.confirmed, window, cx))
            })
            .child(div().flex().flex_wrap().gap(px(8.)).children(steps))
            .when_some(self.view.as_ref(), |body, view| {
                body.child(form::section(t("crypto.title"))).children(self.device_rows(view, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_person_is_pinned_then_verified_and_a_change_is_never_silent() {
        let offers = |trust| STEPS.into_iter().filter(move |(step, _)| offered(*step, trust)).map(|(_, key)| key);
        assert_eq!(offers(None).collect::<Vec<_>>(), ["crypto.refresh"]);
        assert_eq!(offers(Some(Trust::Unknown)).collect::<Vec<_>>(), ["crypto.peer_first", "crypto.refresh"]);
        assert_eq!(offers(Some(Trust::Changed)).collect::<Vec<_>>(), ["crypto.peer_replace", "crypto.refresh"]);
        assert_eq!(offers(Some(Trust::Verified)).collect::<Vec<_>>(), ["crypto.refresh"]);
    }

    #[test]
    fn the_next_step_follows_the_devices() {
        assert_eq!(next_step(Trust::Unknown, &[false]), Some("crypto.peer_next_pin"));
        assert_eq!(next_step(Trust::Verified, &[]), Some("crypto.peer_no_devices"));
        assert_eq!(next_step(Trust::Unverified, &[true, false]), Some("crypto.peer_next_devices"));
        assert_eq!(next_step(Trust::Verified, &[true]), Some("crypto.peer_all_approved"));
        assert_eq!(next_step(Trust::Changed, &[true]), None);
    }
}
