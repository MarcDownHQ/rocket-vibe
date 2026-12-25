//! This device's keys on a Vibez server: its identity, its approval, its
//! withdrawal, and the backups of both the identity and the history.

use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::storage::StorageStatus;
use rv_core::native::crypto::enrollment::{Access, Approval, Stage, View, revocations};
use rv_core::native::security::Guard;
use rv_desktop::i18n::t;

use crate::ui::{self, Tasks};
use crate::{native_form as form, widgets};

mod history;
mod history_backup;
mod peers;
mod recovery;
mod rooms;

#[allow(unused_imports)]
pub use peers::profile_button;
pub use rooms::room_button;

async fn unlock(session: &Arc<NativeSession>, guard: Guard) -> Result<Access, Error> {
    let directory = rv_desktop::accounts::data_dir().join("native-crypto");
    session.crypto_settings(guard, directory, Arc::new(rv_crypto::protected::system::Keyring)).await
}

/// This device's keys, for as long as the caller holds what it opens with them.
pub(crate) async fn access(session: &Arc<NativeSession>) -> Result<Access, Error> {
    unlock(session, Guard::new()).await
}

/// This device's keys for one screen: closed with it, whatever still runs.
struct Keys {
    session: Arc<NativeSession>,
    guard: Guard,
    access: Option<Access>,
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.close();
    }
}

impl Keys {
    fn new(session: Arc<NativeSession>) -> Self {
        Keys { session, guard: Guard::new(), access: None }
    }

    fn close(&mut self) {
        self.guard.cancel();
        if let Some(access) = self.access.take() {
            access.close();
        }
    }

    /// The access already open, else a new one, closed at once if the screen
    /// went meanwhile.
    fn open(&self) -> impl Future<Output = Result<Access, Error>> + Send + 'static {
        let (session, guard, held) = (self.session.clone(), self.guard.clone(), self.access.clone());
        async move {
            if let Some(access) = held {
                return Ok(access);
            }
            let access = unlock(&session, guard.clone()).await?;
            if !guard.alive() {
                access.close();
            }
            Ok(access)
        }
    }

    /// Keeps what an action opened, unless the server or the session closed it.
    fn keep(&mut self, access: Option<Access>) {
        if access.is_some() {
            self.access = access;
        }
        if self.access.as_ref().is_some_and(|access| access.check().is_err()) {
            self.access = None;
        }
    }
}

enum Action {
    Refresh,
    Begin,
    Renew,
    OwnPreview,
    Preview(String),
    Approve(Box<Approval>),
    Install(String),
    Resume,
    Withdrawals,
    WithdrawalPreview(String, String),
    Withdraw(Box<revocations::Approval>),
    ResumeWithdrawal,
    Recovery(recovery::Action),
    History(history::Action),
    HistoryBackup(history_backup::Action),
    RenewStorage,
}

enum Outcome {
    View(View),
    Preview(Box<Approval>),
    Grant(String),
    Withdrawals(revocations::Status),
    WithdrawalPreview(Box<revocations::Approval>),
    Recovery(recovery::Outcome),
    History(history::Outcome),
    HistoryBackup(history_backup::Outcome),
    Storage(StorageStatus),
}

/// What an action did, in the order to show it, and what is known again of
/// the device after a refusal.
struct Answer {
    access: Option<Access>,
    outcomes: Vec<Outcome>,
    error: Option<Error>,
}

/// The keys of this device, for the settings. Dropping it forgets every
/// secret it held.
pub struct Page {
    keys: Keys,
    /// Moves as the keys are closed: a question asked before is no longer answered.
    epoch: u64,
    view: Option<View>,
    preview: Option<Approval>,
    busy: bool,
    status: &'static str,
    code: Entity<InputState>,
    output: String,
    withdrawals: Option<revocations::Status>,
    recovery: recovery::State,
    history: history::State,
    history_backup: history_backup::State,
    storage: Option<StorageStatus>,
}

/// The Encryption page of the settings. Closing the settings, or leaving the
/// page, drops it.
pub fn page(session: Arc<NativeSession>, window: &mut Window, cx: &mut App) -> Entity<Page> {
    cx.new(|cx| Page::new(session, window, cx))
}

/// What each action of the device needs of it.
fn offered(action: usize, view: Option<&View>, previewed: bool, held_up: bool) -> bool {
    let Some(view) = view else { return action == 0 };
    match action {
        0 => true,
        1 => matches!(view.stage, Stage::Missing | Stage::IdentityCreated | Stage::WaitingForApproval),
        2 => view.controls_root && !view.request_code.is_empty(),
        3 => view.controls_root,
        4 => previewed,
        5 => matches!(view.stage, Stage::IdentityCreated | Stage::WaitingForApproval | Stage::Renewing),
        6 => view.stage == Stage::Registering,
        7 => matches!(view.stage, Stage::Ready | Stage::Expired | Stage::Renewing) && !held_up,
        8 => matches!(view.stage, Stage::Ready | Stage::Expired),
        _ => false,
    }
}

const ACTIONS: [&str; 9] = [
    "crypto.refresh",
    "crypto.begin",
    "crypto.own_preview",
    "crypto.preview",
    "crypto.approve",
    "crypto.install",
    "crypto.resume",
    "crypto.renew",
    "crypto.withdrawals",
];

async fn act(access: &Access, action: Action, fingerprint: String, own: String) -> Result<Outcome, Error> {
    match action {
        Action::Refresh => access.refresh().await.map(Outcome::View),
        Action::Begin => access.begin(fingerprint).await.map(Outcome::View),
        Action::Renew => access.renew(fingerprint).await.map(Outcome::View),
        Action::OwnPreview => access.preview(own).await.map(|preview| Outcome::Preview(Box::new(preview))),
        Action::Preview(code) => access.preview(code).await.map(|preview| Outcome::Preview(Box::new(preview))),
        Action::Approve(preview) => access.approve(*preview).await.map(Outcome::Grant),
        Action::Install(code) => access.install(code).await.map(Outcome::View),
        Action::Resume => access.resume().await.map(Outcome::View),
        Action::Withdrawals => access.withdrawals().await.map(Outcome::Withdrawals),
        Action::WithdrawalPreview(device, fingerprint) => access
            .preview_withdrawal(device, fingerprint)
            .await
            .map(|preview| Outcome::WithdrawalPreview(Box::new(preview))),
        Action::Withdraw(preview) => access.withdraw_device(*preview).await.map(Outcome::Withdrawals),
        Action::ResumeWithdrawal => access.resume_withdrawal().await.map(Outcome::Withdrawals),
        Action::Recovery(action) => recovery::perform(access, action).await,
        Action::History(action) => history::perform(access, action).await.map(Outcome::History),
        Action::HistoryBackup(action) => history_backup::perform(access, action).await.map(Outcome::HistoryBackup),
        Action::RenewStorage => access.renew_storage().await.map(Outcome::Storage),
    }
}

/// What comes with a view of the device: its other devices, its backups and
/// the age of its storage key.
async fn around(access: &Access, view: View) -> Result<Vec<Outcome>, Error> {
    let (known, ready) = (view.stage != Stage::Missing, matches!(view.stage, Stage::Ready | Stage::Expired));
    let mut outcomes = vec![Outcome::View(view)];
    if known && let Ok(status) = access.storage_status().await {
        outcomes.push(Outcome::Storage(status));
    }
    if ready {
        outcomes.push(Outcome::Withdrawals(access.withdrawals().await?));
        let backup = access.backup_status().await?;
        outcomes.push(Outcome::Recovery(recovery::Outcome::Status(Box::new(backup))));
        if let Ok(status) = access.history_backup_status().await {
            outcomes.push(Outcome::HistoryBackup(history_backup::Outcome::Status(Box::new(status))));
        }
    }
    Ok(outcomes)
}

async fn perform(
    opening: impl Future<Output = Result<Access, Error>>,
    action: Action,
    fingerprint: String,
    own: String,
) -> Answer {
    let access = match opening.await {
        Ok(access) => access,
        Err(error) => return Answer { access: None, outcomes: Vec::new(), error: Some(error) },
    };
    let registering = matches!(action, Action::Install(_) | Action::Resume);
    let withdrawing = matches!(action, Action::Withdraw(_) | Action::ResumeWithdrawal);
    let recovering = matches!(action, Action::Recovery(_));
    let done = match act(&access, action, fingerprint, own).await {
        Ok(Outcome::View(view)) => around(&access, view).await,
        done => done.map(|outcome| vec![outcome]),
    };
    let (outcomes, error) = match done {
        Ok(outcomes) => (outcomes, None),
        Err(error) => {
            let mut known = Vec::new();
            if recovering && let Ok(status) = access.backup_status().await {
                known.push(Outcome::Recovery(recovery::Outcome::Status(Box::new(status))));
            }
            if withdrawing && let Ok(status) = access.withdrawals().await {
                known.push(Outcome::Withdrawals(status));
            }
            if registering && let Ok(view) = access.refresh().await {
                known.push(Outcome::View(view));
            }
            (known, Some(error))
        }
    };
    Answer { access: Some(access), outcomes, error }
}

impl Page {
    fn new(session: Arc<NativeSession>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let code = cx.new(|cx| InputState::new(window, cx));
        // The codes shown here must not stay behind another window.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                if !this.keys.guard.alive() {
                    this.keys = Keys::new(this.keys.session.clone());
                    this.run(Action::Refresh, window, cx);
                }
            } else {
                this.forget(window, cx);
            }
        })
        .detach();
        let mut page = Page {
            keys: Keys::new(session),
            epoch: 0,
            view: None,
            preview: None,
            busy: false,
            status: "crypto.loading",
            code,
            output: String::new(),
            withdrawals: None,
            recovery: recovery::State::new(window, cx),
            history: Default::default(),
            history_backup: history_backup::State::new(window, cx),
            storage: None,
        };
        page.run(Action::Refresh, window, cx);
        page
    }

    /// Closes the keys and forgets what they showed.
    fn forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keys.close();
        self.epoch += 1;
        self.busy = false;
        self.status = "crypto.loading";
        self.clear(window, cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = None;
        self.preview = None;
        self.output.clear();
        self.code.update(cx, |input, cx| input.set_value("", window, cx));
        self.withdrawals = None;
        self.recovery.reset(window, cx);
        self.history = Default::default();
        self.history_backup.reset(window, cx);
        self.storage = None;
        cx.notify();
    }

    fn idle(&self) -> bool {
        !self.busy && self.keys.guard.alive()
    }

    fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.busy = true;
        self.recovery.clear_sensitive(window, cx);
        // The code stays shown until the user confirmed saving it.
        if !matches!(action, Action::HistoryBackup(history_backup::Action::Saved)) {
            self.history_backup.secret = Default::default();
        }
        cx.notify();
        let (fingerprint, own) = self
            .view
            .as_ref()
            .map(|view| (view.remote_fingerprint.clone(), view.request_code.clone()))
            .unwrap_or_default();
        let epoch = self.epoch;
        let work = perform(self.keys.open(), action, fingerprint, own);
        cx.work_in(window, work, move |this, answer, window, cx| {
            if this.epoch != epoch {
                return;
            }
            this.busy = false;
            cx.notify();
            let failed = answer.error.is_some();
            this.keys.keep(answer.access);
            for outcome in answer.outcomes {
                this.show(outcome, window, cx);
            }
            if let Some(error) = answer.error {
                this.preview = None;
                if this.keys.access.is_none() {
                    this.clear(window, cx);
                }
                let asks = matches!(&error, Error::Session(error) if error.code() == "reauthentication_required");
                this.status = if asks { "devices.reauth" } else { "crypto.failed" };
            }
            if failed {
                this.recovery.clear_sensitive(window, cx);
            }
        });
    }

    /// `run`, from a question asked before the keys may have been closed.
    fn run_if(&mut self, epoch: u64, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.epoch == epoch {
            self.run(action, window, cx);
        }
    }

    fn show(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            Outcome::View(view) => {
                self.withdrawals = None;
                self.recovery.reset(window, cx);
                self.history = Default::default();
                self.history_backup.reset(window, cx);
                self.preview = None;
                self.status = match view.stage {
                    Stage::Missing => "crypto.missing",
                    Stage::IdentityCreated => "crypto.created",
                    Stage::WaitingForApproval => "crypto.waiting",
                    Stage::Registering => "crypto.registering",
                    Stage::Ready => "crypto.ready",
                    Stage::Expired => "crypto.expired",
                    Stage::Renewing => "crypto.renewing",
                };
                self.output = view.request_code.clone();
                self.view = Some(view);
            }
            Outcome::Preview(preview) => {
                self.status = "crypto.compare";
                self.preview = Some(*preview);
            }
            Outcome::Grant(code) => {
                self.preview = None;
                self.code.update(cx, |input, cx| input.set_value(code.clone(), window, cx));
                self.output = code;
                self.status = "crypto.grant_ready";
            }
            Outcome::Withdrawals(status) => self.withdrawals = Some(status),
            Outcome::WithdrawalPreview(preview) => self.confirm_withdrawal(*preview, window, cx),
            Outcome::Recovery(outcome) => self.show_recovery(outcome, window, cx),
            Outcome::History(outcome) => self.show_history(outcome, window, cx),
            Outcome::HistoryBackup(outcome) => self.show_history_backup(outcome, window, cx),
            Outcome::Storage(status) => self.storage = Some(status),
        }
    }

    /// Asks before running an action made of what was reviewed.
    fn ask(
        &mut self,
        title: &'static str,
        body: String,
        danger: bool,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (page, epoch) = (cx.weak_entity(), self.epoch);
        let action = std::cell::RefCell::new(Some(action));
        let run = move |window: &mut Window, cx: &mut App| {
            if let Some(action) = action.take() {
                let _ = page.update(cx, |page, cx| page.run_if(epoch, action, window, cx));
            }
        };
        ui::confirm(t(title), body, t(title), danger, run, window, cx);
    }

    fn confirm_withdrawal(&mut self, preview: revocations::Approval, window: &mut Window, cx: &mut Context<Self>) {
        let body = format!(
            "{}\n\n{}\n{}\n{}\n{}",
            t("crypto.withdrawal_body"),
            preview.device,
            preview.fingerprint,
            preview.incarnation,
            preview.root_fingerprint
        );
        self.ask("crypto.withdrawal_confirm", body, true, Action::Withdraw(Box::new(preview)), window, cx);
    }

    fn press(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let code = || self.code.read(cx).value().trim().to_owned();
        let action = match index {
            0 => Action::Refresh,
            1 => Action::Begin,
            2 => Action::OwnPreview,
            3 => Action::Preview(code()),
            4 => match self.preview.take() {
                Some(preview) => Action::Approve(Box::new(preview)),
                None => return,
            },
            5 => Action::Install(code()),
            6 => Action::Resume,
            7 => Action::Renew,
            _ => Action::Withdrawals,
        };
        self.run(action, window, cx);
    }

    fn association(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let held_up =
            self.withdrawals.as_ref().is_some_and(|status| status.pending.is_some()) || self.recovery.pending();
        let buttons = ACTIONS.iter().enumerate().map(|(index, key)| {
            let enabled = self.idle() && offered(index, self.view.as_ref(), self.preview.is_some(), held_up);
            form::button(
                ("crypto-action", index),
                t(key),
                enabled,
                cx.listener(move |this, _, window, cx| this.press(index, window, cx)),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(form::section(t("crypto.association")))
            .child(form::note(t("crypto.compare")))
            .child(widgets::pill_field(t("crypto.code"), &self.code, window, cx))
            .when(!self.output.is_empty(), |group| {
                group.child(form::value("crypto-output", t("crypto.copy"), self.output.clone()))
            })
            .child(div().flex().flex_wrap().gap(px(8.)).children(buttons))
    }

    fn withdrawal_rows(&self, status: &revocations::Status, cx: &mut Context<Self>) -> Div {
        let reviewable = status.controls_root && status.pending.is_none();
        let devices = status.devices.iter().enumerate().map(|(at, device)| {
            let line = format!("{} · {}", device.fingerprint, device.incarnation);
            let (id, fingerprint) = (device.device.clone(), device.fingerprint.clone());
            form::row(device.device.clone(), line).when(reviewable, |row| {
                row.child(form::button(
                    ("withdrawal-review", at),
                    t("crypto.withdrawal_review"),
                    self.idle(),
                    cx.listener(move |this, _, window, cx| {
                        this.run(Action::WithdrawalPreview(id.clone(), fingerprint.clone()), window, cx);
                    }),
                ))
            })
        });
        let devices: Vec<_> = devices.collect();
        let pending = status.pending.as_ref().map(|pending| {
            form::row(t("crypto.withdrawal_pending"), pending.device.clone()).child(form::button(
                "withdrawal-resume",
                t("crypto.withdrawal_resume"),
                self.idle(),
                cx.listener(|this, _, window, cx| this.run(Action::ResumeWithdrawal, window, cx)),
            ))
        });
        let explanation = if status.controls_root { "crypto.withdrawal_body" } else { "crypto.withdrawal_root_only" };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(form::section(t("crypto.withdrawals")))
            .child(form::note(t(explanation)))
            .children(devices)
            .children(pending)
            .children(
                status.withdrawn.iter().map(|device| {
                    form::row(t("crypto.withdrawn"), format!("{} · {}", device.device, device.incarnation))
                }),
            )
    }

    fn storage_rows(&self, status: &StorageStatus, cx: &mut Context<Self>) -> Div {
        let line = |key: &'static str, at: Option<u64>| {
            at.and_then(|at| form::date(at, false)).map(|at| format!("{} {at}", t(key)))
        };
        let title =
            line("crypto.storage_renewed", status.rotated_at).unwrap_or_else(|| t("crypto.storage_never").into());
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(form::section(t("crypto.storage_title")))
            .child(form::note(t("crypto.storage_explanation")))
            .child(form::row(title, line("crypto.storage_due", status.due_at).unwrap_or_default()))
            .child(form::button(
                "storage-renew",
                t("crypto.storage_renew"),
                self.idle(),
                cx.listener(|this, _, window, cx| this.run(Action::RenewStorage, window, cx)),
            ))
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view.as_ref();
        let expires = view
            .and_then(|view| form::date(view.certificate_expires_at?, true))
            .map(|date| format!("{} : {date}", t("crypto.expires")))
            .unwrap_or_default();
        let (root, request, device) = match (&self.preview, view) {
            (Some(preview), _) => {
                (preview.root_fingerprint.clone(), preview.request_fingerprint.clone(), preview.device.clone())
            }
            (None, Some(view)) => {
                let root =
                    if view.root_fingerprint.is_empty() { &view.remote_fingerprint } else { &view.root_fingerprint };
                (root.clone(), view.request_fingerprint.clone(), String::new())
            }
            (None, None) => Default::default(),
        };
        let open = view.is_some_and(|view| view.stage != Stage::Missing);
        let storage = self.storage.as_ref().filter(|_| open).map(|status| self.storage_rows(status, cx));
        let withdrawals = self.withdrawals.as_ref().map(|status| self.withdrawal_rows(status, cx));
        crate::form::page()
            .gap(px(10.))
            .child(form::note(t("crypto.explanation")))
            .child(form::row(t(self.status), expires))
            .child(form::value("crypto-root", t("crypto.root"), root))
            .child(form::value("crypto-proof", t("crypto.proof"), request))
            .child(form::value("crypto-device", t("crypto.device"), device))
            .child(self.association(window, cx))
            .children(withdrawals)
            .children(self.recovery_rows(window, cx))
            .children(self.history_rows(cx))
            .children(self.history_backup_rows(window, cx))
            .children(storage)
    }
}

/// A field for a code: hidden, and never written anywhere.
fn secret_field(window: &mut Window, cx: &mut Context<Page>) -> Entity<InputState> {
    let input = cx.new(|cx| InputState::new(window, cx).masked(true));
    cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    })
    .detach();
    input
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn view(stage: Stage) -> View {
        View {
            stage,
            root_fingerprint: "ab".repeat(32),
            request_fingerprint: "cd".repeat(32),
            request_code: "fixture-public-request".into(),
            controls_root: true,
            remote_fingerprint: String::new(),
            certificate_expires_at: None,
        }
    }

    fn enabled(view: Option<&View>, previewed: bool, held_up: bool) -> Vec<usize> {
        (0..ACTIONS.len()).filter(|action| offered(*action, view, previewed, held_up)).collect()
    }

    #[test]
    fn each_stage_offers_its_own_steps() {
        assert_eq!(enabled(None, true, false), [0]);
        assert_eq!(enabled(Some(&view(Stage::IdentityCreated)), false, false), [0, 1, 2, 3, 5]);
        assert_eq!(enabled(Some(&view(Stage::IdentityCreated)), true, false), [0, 1, 2, 3, 4, 5]);
        assert_eq!(enabled(Some(&view(Stage::Registering)), false, false), [0, 2, 3, 6]);
        let ready = View { request_code: String::new(), ..view(Stage::Ready) };
        assert_eq!(enabled(Some(&ready), false, false), [0, 3, 7, 8]);
    }

    #[test]
    fn a_renewal_waits_for_what_is_under_way() {
        assert!(!offered(7, Some(&view(Stage::Ready)), false, true));
        assert!(offered(7, Some(&view(Stage::Expired)), false, false));
    }

    #[test]
    fn a_device_that_does_not_control_the_root_approves_nobody() {
        let other = View { controls_root: false, ..view(Stage::WaitingForApproval) };
        assert_eq!(enabled(Some(&other), false, false), [0, 1, 5]);
    }
}
