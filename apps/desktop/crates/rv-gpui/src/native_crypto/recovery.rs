//! The identity's backup: made behind a code, and restored with it on a
//! device that has none yet.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::recovery::{BackupApproval, RestoreApproval, Status};
use rv_core::native::crypto::enrollment::{Access, Stage};
use rv_desktop::i18n::t;
use zeroize::Zeroizing;

use super::Page;
use crate::{native_form as form, widgets};

pub(super) struct State {
    status: Option<Status>,
    secret: Zeroizing<String>,
    input: Entity<InputState>,
}

pub(super) enum Action {
    Review,
    Prepare(Box<BackupApproval>),
    Show,
    Saved,
    Resume,
    Cancel,
    ReviewRestore(Zeroizing<String>, String),
    Restore(Box<RestoreApproval>),
}

pub(super) enum Outcome {
    Status(Box<Status>),
    Code(Zeroizing<String>),
    Backup(Box<BackupApproval>),
    Restore(Box<RestoreApproval>),
}

const ACTIONS: [&str; 6] = [
    "crypto.backup_review",
    "crypto.backup_show_code",
    "crypto.backup_saved",
    "crypto.backup_resume",
    "crypto.backup_cancel",
    "crypto.restore_review",
];

/// Whether an action shows: `status` of my backup, or a device to restore.
fn offered(action: usize, status: Option<&Status>, restore: bool) -> bool {
    if restore {
        return action == 5;
    }
    let Some(status) = status.filter(|status| status.controls_root) else { return false };
    let (pending, saved, cancelling) = (status.pending, status.code_saved, status.cancel_requested);
    match action {
        0 => !pending,
        1 => pending,
        2 => pending && !saved,
        3 => pending && (saved || cancelling),
        4 => pending && !cancelling,
        _ => false,
    }
}

pub(super) async fn perform(access: &Access, action: Action) -> Result<super::Outcome, Error> {
    let status = |status| Outcome::Status(Box::new(status));
    let outcome = match action {
        Action::Review => Outcome::Backup(Box::new(access.preview_backup().await?)),
        Action::Prepare(approval) => status(access.prepare_backup(*approval).await?),
        Action::Show => Outcome::Code(access.backup_code().await?),
        Action::Saved => status(access.confirm_backup_code().await?),
        Action::Resume => status(access.resume_backup().await?),
        Action::Cancel => status(access.cancel_backup().await?),
        Action::ReviewRestore(code, fingerprint) => {
            Outcome::Restore(Box::new(access.preview_restore(code, fingerprint).await?))
        }
        Action::Restore(approval) => return access.restore_root(*approval).await.map(super::Outcome::View),
    };
    Ok(super::Outcome::Recovery(outcome))
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Page>) -> Self {
        State { status: None, secret: Default::default(), input: super::secret_field(window, cx) }
    }

    pub fn pending(&self) -> bool {
        self.status.as_ref().is_some_and(|status| status.pending)
    }

    pub fn clear_sensitive(&mut self, window: &mut Window, cx: &mut Context<Page>) {
        self.secret = Default::default();
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Page>) {
        self.clear_sensitive(window, cx);
        self.status = None;
    }
}

impl Page {
    pub(super) fn show_recovery(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            Outcome::Status(status) => {
                self.recovery.clear_sensitive(window, cx);
                self.recovery.status = Some(*status);
            }
            Outcome::Code(code) => self.recovery.secret = code,
            Outcome::Backup(preview) => {
                let body = format!(
                    "{}\n\n{}\n{} : {}",
                    t("crypto.backup_replace"),
                    preview.root_fingerprint,
                    t("crypto.backup_version"),
                    preview.backup_revision.as_deref().unwrap_or(t("crypto.backup_none"))
                );
                let prepare = super::Action::Recovery(Action::Prepare(preview));
                self.ask("crypto.backup_prepare", body, false, prepare, window, cx);
            }
            Outcome::Restore(preview) => {
                let body =
                    format!("{}\n\n{}\n{}", t("crypto.restore_compare"), preview.root_fingerprint, preview.backup_id);
                let restore = super::Action::Recovery(Action::Restore(preview));
                self.ask("crypto.restore_confirm", body, false, restore, window, cx);
            }
        }
    }

    fn press_recovery(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let action = match index {
            0 => Action::Review,
            1 => Action::Show,
            2 => Action::Saved,
            3 => Action::Resume,
            4 => {
                self.recovery.clear_sensitive(window, cx);
                let cancel = super::Action::Recovery(Action::Cancel);
                let body = t("crypto.backup_cancel_body").to_owned();
                return self.ask("crypto.backup_cancel", body, true, cancel, window, cx);
            }
            _ => {
                let fingerprint = self.view.as_ref().map(|view| view.remote_fingerprint.clone()).unwrap_or_default();
                let code = Zeroizing::new(self.recovery.input.read(cx).value().to_string());
                Action::ReviewRestore(code, fingerprint)
            }
        };
        self.run(super::Action::Recovery(action), window, cx);
    }

    pub(super) fn recovery_rows(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let state = &self.recovery;
        let restore =
            self.view.as_ref().is_some_and(|view| view.stage == Stage::Missing && !view.remote_fingerprint.is_empty());
        let status = state.status.as_ref();
        if status.is_none() && !restore {
            return None;
        }
        let title = match status {
            Some(status) if status.cancel_requested => "crypto.backup_cancelling",
            Some(status) if status.pending => "crypto.backup_pending",
            _ => "crypto.backup_version",
        };
        let version = status.and_then(|status| Some(status.receipt.as_ref()?.backup_revision.clone()));
        let buttons =
            ACTIONS.iter().enumerate().filter(|(index, _)| offered(*index, status, restore)).map(|(index, key)| {
                form::button(
                    ("recovery-action", index),
                    t(key),
                    self.idle() && (index != 2 || !state.secret.is_empty()),
                    cx.listener(move |this, _, window, cx| this.press_recovery(index, window, cx)),
                )
            });
        let buttons: Vec<_> = buttons.collect();
        let explanation = if restore { "crypto.restore_explanation" } else { "crypto.backup_explanation" };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(form::section(t("crypto.backup_title")))
                .child(form::note(t(explanation)))
                .when(!restore, |group| {
                    group.child(form::row(t(title), version.unwrap_or_else(|| t("crypto.backup_none").into())))
                })
                .when(!state.secret.is_empty(), |group| {
                    group.child(form::value("recovery-code", t("crypto.backup_code"), state.secret.to_string()))
                })
                .when(restore, |group| {
                    group.child(widgets::pill_field(t("crypto.backup_code"), &state.input, window, cx))
                })
                .child(div().flex().flex_wrap().gap(px(8.)).children(buttons)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn shown(status: Option<&Status>, restore: bool) -> Vec<usize> {
        (0..ACTIONS.len()).filter(|action| offered(*action, status, restore)).collect()
    }

    #[test]
    fn a_backup_goes_through_its_code() {
        let mut status = Status {
            controls_root: true,
            root_fingerprint: "ab".repeat(32),
            receipt: None,
            pending: false,
            code_saved: false,
            cancel_requested: false,
        };
        assert_eq!(shown(Some(&status), false), [0]);
        status.pending = true;
        assert_eq!(shown(Some(&status), false), [1, 2, 4]);
        status.code_saved = true;
        assert_eq!(shown(Some(&status), false), [1, 3, 4]);
        status.cancel_requested = true;
        assert_eq!(shown(Some(&status), false), [1, 3]);
        status.controls_root = false;
        assert!(shown(Some(&status), false).is_empty());
    }

    #[test]
    fn a_device_without_identity_only_restores() {
        assert_eq!(shown(None, true), [5]);
        assert!(shown(None, false).is_empty());
    }
}
