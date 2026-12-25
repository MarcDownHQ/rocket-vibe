//! The history's backup on the server, behind a code of its own.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::crypto::Error;
use rv_core::native::crypto::enrollment::history_backup::{HistoryBackupApproval, HistoryBackupStatus};
use rv_core::native::crypto::enrollment::{Access, Stage};
use rv_desktop::i18n::{t, tn};
use zeroize::Zeroizing;

use super::Page;
use crate::{native_form as form, widgets};

pub(super) struct State {
    status: Option<HistoryBackupStatus>,
    title: &'static str,
    detail: String,
    pub secret: Zeroizing<String>,
    input: Entity<InputState>,
}

pub(super) enum Action {
    Review,
    Prepare(Box<HistoryBackupApproval>),
    Show,
    Saved,
    Resume,
    Cancel,
    Join(Zeroizing<String>),
    Sync,
    Restore,
}

pub(super) enum Outcome {
    Status(Box<HistoryBackupStatus>),
    Review(Box<HistoryBackupApproval>),
    /// The code, and the backup under way it opens.
    Code(Zeroizing<String>, Option<Box<HistoryBackupStatus>>),
    Synced(u64),
    Restored(u64),
}

const ACTIONS: [&str; 8] = [
    "crypto.history_backup_enable",
    "crypto.history_backup_show_code",
    "crypto.history_backup_saved",
    "crypto.history_backup_resume",
    "crypto.history_backup_cancel",
    "crypto.history_backup_join",
    "crypto.history_backup_sync",
    "crypto.history_backup_restore",
];

fn offered(action: usize, status: &HistoryBackupStatus) -> bool {
    let (pending, saved, cancelling) = (status.pending, status.code_saved, status.cancel_requested);
    match action {
        0 | 5 => !pending,
        1 => pending,
        2 => pending && !saved,
        3 => pending && (saved || cancelling),
        4 => pending && !cancelling,
        _ => status.holds_key && !pending,
    }
}

async fn code(access: &Access) -> Result<Outcome, Error> {
    let code = access.history_backup_code().await?;
    Ok(Outcome::Code(code, access.history_backup_status().await.ok().map(Box::new)))
}

pub(super) async fn perform(access: &Access, action: Action) -> Result<Outcome, Error> {
    let status = |status| Outcome::Status(Box::new(status));
    Ok(match action {
        Action::Review => Outcome::Review(Box::new(access.preview_history_backup().await?)),
        Action::Prepare(approval) => {
            access.prepare_history_backup(*approval).await?;
            code(access).await?
        }
        Action::Show => code(access).await?,
        Action::Saved => status(access.confirm_history_backup_code().await?),
        Action::Resume => status(access.resume_history_backup().await?),
        Action::Cancel => status(access.cancel_history_backup().await?),
        Action::Join(code) => status(access.join_history_backup(code).await?),
        Action::Sync => Outcome::Synced(access.sync_history_backup().await?),
        Action::Restore => Outcome::Restored(access.restore_history_backup().await?),
    })
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Page>) -> Self {
        State {
            status: None,
            title: "crypto.history_backup_off",
            detail: String::new(),
            secret: Default::default(),
            input: super::secret_field(window, cx),
        }
    }

    pub fn clear_sensitive(&mut self, window: &mut Window, cx: &mut Context<Page>) {
        self.secret = Default::default();
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Page>) {
        self.clear_sensitive(window, cx);
        self.status = None;
        self.title = "crypto.history_backup_off";
        self.detail.clear();
    }
}

impl Page {
    pub(super) fn show_history_backup(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        let count = |key, count| tn(key, i64::try_from(count).unwrap_or(i64::MAX));
        let state = &mut self.history_backup;
        match outcome {
            Outcome::Status(status) => {
                state.clear_sensitive(window, cx);
                state.title = if status.pending {
                    "crypto.history_backup_pending"
                } else if status.holds_key {
                    "crypto.history_backup_on"
                } else {
                    "crypto.history_backup_off"
                };
                state.detail = status.generation.clone().unwrap_or_default();
                state.status = Some(*status);
            }
            Outcome::Review(approval) => {
                let body = t(if approval.generation_revision.is_some() {
                    "crypto.history_backup_replace"
                } else {
                    "crypto.history_backup_explanation"
                });
                let prepare = super::Action::HistoryBackup(Action::Prepare(approval));
                self.ask("crypto.history_backup_enable", body.to_owned(), false, prepare, window, cx);
            }
            Outcome::Code(code, status) => {
                state.secret = code;
                if let Some(status) = status {
                    state.status = Some(*status);
                    state.title = "crypto.history_backup_pending";
                }
            }
            Outcome::Synced(pages) => state.detail = count("crypto.history_backup_synced", pages),
            Outcome::Restored(records) => state.detail = count("crypto.history_backup_restored", records),
        }
    }

    fn press_history_backup(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let action = match index {
            0 => Action::Review,
            1 => Action::Show,
            2 => Action::Saved,
            3 => Action::Resume,
            4 => Action::Cancel,
            5 => {
                let code = Zeroizing::new(self.history_backup.input.read(cx).value().trim().to_owned());
                self.history_backup.clear_sensitive(window, cx);
                Action::Join(code)
            }
            6 => Action::Sync,
            _ => Action::Restore,
        };
        self.run(super::Action::HistoryBackup(action), window, cx);
    }

    pub(super) fn history_backup_rows(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        self.view.as_ref().filter(|view| view.stage == Stage::Ready)?;
        let state = &self.history_backup;
        let status = state.status.as_ref()?;
        let buttons = ACTIONS.iter().enumerate().filter(|(index, _)| offered(*index, status)).map(|(index, key)| {
            let key = if index == 0 && status.holds_key { "crypto.history_backup_rotate" } else { key };
            form::button(
                ("history-backup-action", index),
                t(key),
                self.idle() && (index != 2 || !state.secret.is_empty()),
                cx.listener(move |this, _, window, cx| this.press_history_backup(index, window, cx)),
            )
        });
        let buttons: Vec<_> = buttons.collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(form::section(t("crypto.history_backup_title")))
                .child(form::note(t("crypto.history_backup_explanation")))
                .child(form::row(t(state.title), state.detail.clone()))
                .when(!state.secret.is_empty(), |group| {
                    group.child(form::value(
                        "history-backup-code",
                        t("crypto.history_backup_code"),
                        state.secret.to_string(),
                    ))
                })
                .when(!status.pending, |group| {
                    group.child(widgets::pill_field(t("crypto.history_backup_code"), &state.input, window, cx))
                })
                .child(div().flex().flex_wrap().gap(px(8.)).children(buttons)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn shown(status: &HistoryBackupStatus) -> Vec<usize> {
        (0..ACTIONS.len()).filter(|action| offered(*action, status)).collect()
    }

    #[test]
    fn a_backup_is_joined_or_enabled_then_kept_up() {
        let mut status = HistoryBackupStatus {
            holds_key: false,
            generation: None,
            receipt: None,
            pending: false,
            code_saved: false,
            cancel_requested: false,
        };
        assert_eq!(shown(&status), [0, 5]);
        status.pending = true;
        assert_eq!(shown(&status), [1, 2, 4]);
        status.code_saved = true;
        assert_eq!(shown(&status), [1, 3, 4]);
        (status.pending, status.holds_key) = (false, true);
        assert_eq!(shown(&status), [0, 5, 6, 7]);
    }
}
