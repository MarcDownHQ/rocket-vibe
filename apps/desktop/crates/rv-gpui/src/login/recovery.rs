//! Asking a Vibez server to mail a recovery code. The page shows only the
//! anonymous request's safe view.

use std::sync::Arc;

use gpui_kit::*;
use rv_core::native::email_recovery::{Form, FormView, Scope};
use rv_core::native::rest_error;
use rv_core::session;
use rv_desktop::i18n::{t, tf};
use rv_desktop::secrets;

use super::{LoginPage, Mode};
use crate::ui::Tasks;

#[derive(Default)]
pub(super) struct RecoveryEmail {
    /// The address and the username typed can have one.
    pub shown: bool,
    form: Option<Arc<Form>>,
    /// Bumped when what is typed changes: the answer to an earlier request is dropped.
    generation: u64,
    pub busy: bool,
    pub error: Option<&'static str>,
}

impl Drop for RecoveryEmail {
    fn drop(&mut self) {
        self.close();
    }
}

impl RecoveryEmail {
    pub fn close(&mut self) {
        self.generation += 1;
        if let Some(form) = self.form.take() {
            form.close();
        }
        self.busy = false;
        self.shown = false;
        self.error = None;
    }

    pub fn view(&self) -> Option<FormView> {
        self.form.as_ref().and_then(|form| form.view())
    }
}

/// Where the request stands, and how long to wait before the next one.
pub(super) fn status(view: Option<&FormView>) -> String {
    let Some(view) = view else { return t("recovery_email.loading").to_owned() };
    let text = t(if view.identity_changed {
        "recovery_email.changed"
    } else if view.expired {
        "recovery_email.expired"
    } else if view.accepted {
        "recovery_email.accepted"
    } else if view.requested {
        "recovery_email.pending"
    } else {
        "recovery_email.help"
    });
    match view.retry_after_seconds {
        0 => text.to_owned(),
        seconds => format!("{text}\n{}", tf("recovery_email.wait", &[("seconds", &seconds.to_string())])),
    }
}

pub(super) fn can_send(view: &FormView) -> bool {
    !view.accepted && !view.expired && !view.identity_changed
}

impl LoginPage {
    /// The address, the username or the mode changed: the request on this
    /// device for them, a moment after the typing stops.
    pub(super) fn look_for_recovery_email(&mut self, cx: &mut Context<Self>) {
        self.recovery.close();
        cx.notify();
        if self.mode != Mode::Recover {
            return;
        }
        let Some((base, identity)) = self.probe.as_ref().and_then(|probe| probe.recovery_mail.clone()) else { return };
        let typed = session::normalize_server(&self.server.read(cx).value());
        if typed.is_none_or(|url| url.as_str().trim_end_matches('/') != base) {
            return;
        }
        let Ok(scope) = Scope::from_identity(&base, self.user.read(cx).value().trim(), &identity) else { return };
        self.recovery.shown = true;
        let generation = self.recovery.generation;
        cx.later(350, move |this, cx| {
            if this.recovery.generation != generation {
                return;
            }
            let open = async move { Form::open(secrets::email_recovery_vault(), scope).await };
            cx.work(open, move |this, opened, cx| {
                if this.recovery.generation != generation {
                    if let Ok(form) = opened {
                        form.close();
                    }
                    return;
                }
                match opened {
                    Ok(form) => {
                        this.recovery.form = Some(Arc::new(form));
                        this.count_down(generation, cx);
                    }
                    Err(_) => this.recovery.error = Some("recovery_email.storage"),
                }
                cx.notify();
            });
        });
    }

    /// Draws the seconds left to wait for as long as the form is there.
    fn count_down(&mut self, generation: u64, cx: &mut Context<Self>) {
        cx.later(1000, move |this, cx| {
            if this.recovery.generation == generation {
                cx.notify();
                this.count_down(generation, cx);
            }
        });
    }

    /// Asks for the code, or forgets the request.
    pub(super) fn recovery_email(&mut self, forget: bool, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Some((form, view)) = self.recovery.form.clone().zip(self.recovery.view()) else { return };
        if !forget && (!can_send(&view) || view.retry_after_seconds > 0) {
            return;
        }
        self.recovery.busy = true;
        self.recovery.error = None;
        cx.notify();
        let generation = self.recovery.generation;
        let act =
            async move { if forget { form.forget(view.revision).await } else { form.submit(view.revision).await } };
        cx.work(act, move |this, done, cx| {
            if this.recovery.generation != generation {
                return;
            }
            this.recovery.busy = false;
            this.recovery.error = done.err().map(|error| {
                let error = rest_error(error);
                match error.error.as_deref() {
                    _ if error.status == 429 => "recovery_email.limited",
                    Some("server_identity_changed") => "recovery_email.changed",
                    Some("secure_storage_unavailable") => "recovery_email.storage",
                    _ => "recovery_email.failed",
                }
            });
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_request_says_where_it_stands_and_when_to_ask_again() {
        let mut view = FormView {
            revision: 0,
            username: "alice".into(),
            requested: false,
            accepted: false,
            expired: false,
            retry_after_seconds: 0,
            identity_changed: false,
        };
        assert_eq!(status(None), t("recovery_email.loading"));
        assert_eq!(status(Some(&view)), t("recovery_email.help"));
        assert!(can_send(&view));
        view.requested = true;
        view.retry_after_seconds = 12;
        assert!(status(Some(&view)).starts_with(t("recovery_email.pending")));
        assert!(status(Some(&view)).contains("12"));
        view.accepted = true;
        assert!(!can_send(&view));
        view.identity_changed = true;
        assert!(status(Some(&view)).starts_with(t("recovery_email.changed")));
    }
}
