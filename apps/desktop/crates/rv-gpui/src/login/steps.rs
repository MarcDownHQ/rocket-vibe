//! The code asked after the password, and a Vibez server's second factors.

use gpui_kit::*;
use rv_core::native::ServerKind;
use rv_core::native::authentication::{LoginChallenge, method_name};
use rv_core::native::credentials::Record;
use rv_core::native::rest_error;
use rv_desktop::i18n::t;
use rv_desktop::secrets;
use rv_desktop::sign_in::describe;

use super::{LoginPage, Pending, Step, fill, picked, set};
use crate::ui::Tasks;

impl LoginPage {
    /// The factor whose code is asked for now.
    pub(super) fn method(&self, cx: &App) -> Option<&str> {
        match &self.step {
            Step::Credentials => None,
            Step::Code(_, method) => Some(method),
            Step::Factor(saved) => {
                let at = picked(&self.methods, cx);
                saved.challenge.methods.get(at).map(|method| method_name(*method))
            }
        }
    }

    /// The code's field, empty, as its factor wants it.
    pub(super) fn prepare_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (secret, sample) = match self.method(cx) {
            Some("password" | "recovery_code") => (true, ""),
            Some("email") => (false, "12345678"),
            _ => (false, "123456"),
        };
        self.code.update(cx, |code, cx| {
            code.set_value("", window, cx);
            code.set_masked(secret, window, cx);
            code.set_placeholder(sample, window, cx);
            code.set_text_align(if secret { TextAlign::Left } else { TextAlign::Center }, cx);
            code.focus(window, cx);
        });
        cx.notify();
    }

    /// Asks for one of the factors `saved` accepts, the one chosen before if it still does.
    pub(super) fn ask_factor(&mut self, saved: LoginChallenge, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.method(cx).map(str::to_owned);
        let methods: Vec<&str> = saved.challenge.methods.iter().map(|method| method_name(*method)).collect();
        if methods.is_empty() {
            self.step = Step::Credentials;
            return self.fail(t("login.factor_unavailable"), cx);
        }
        let at = methods.iter().position(|method| Some(*method) == chosen.as_deref()).unwrap_or(0);
        let labels = methods.iter().map(|method| {
            t(match *method {
                "recovery_code" => "login.factor_backup",
                "email" => "login.factor_email",
                _ => "login.factor_totp",
            })
            .into()
        });
        fill(&self.methods, labels.collect(), at, window, cx);
        self.step = Step::Factor(Box::new(saved));
        self.prepare_code(window, cx);
    }

    /// The challenge as it is now, unless another one was started meanwhile.
    fn follow_challenge(&mut self, next: LoginChallenge, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Factor(saved) = &self.step else { return };
        let same = next.challenge.challenge_id == saved.challenge.challenge_id
            && next.identity == saved.identity
            && next.user.id == saved.user.id;
        if same {
            self.ask_factor(next, window, cx);
        }
    }

    pub(super) fn rocket_email(&self) -> Option<&Pending> {
        match &self.step {
            Step::Code(pending, method)
                if method == "email" && matches!(pending.kind, ServerKind::Auto | ServerKind::RocketChat) =>
            {
                Some(pending)
            }
            _ => None,
        }
    }

    pub(super) fn send_mail(&mut self, resend: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || self.method(cx) != Some("email") {
            return;
        }
        if let Some(pending) = self.rocket_email() {
            let (server, user, generation) = (pending.server.clone(), pending.user.clone(), self.generation);
            self.busy = true;
            if resend {
                self.error = None;
            }
            cx.notify();
            let send = async move { rv_core::session::request_email_code(&server, &user).await };
            return cx.work_in(window, send, move |this, result, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(()) if resend => crate::ui::toast(t("email.code_requested"), window, cx),
                    Ok(()) => {}
                    Err(error) => this.error = Some(describe(&error, false, false).into()),
                }
                cx.notify();
            });
        }
        let Step::Factor(saved) = &self.step else { return };
        let (saved, guard, generation) = ((**saved).clone(), self.guard.clone(), self.generation);
        set(&self.code, "", window, cx);
        self.busy = true;
        self.error = None;
        cx.notify();
        let send = async move {
            let vault = secrets::authentication_vault();
            let sent = vault.send_email(&saved, resend, &guard).await;
            let latest = if sent.is_err() && guard.alive() {
                vault.load(&saved.base_url, &saved.user.username).await.ok().flatten()
            } else {
                None
            };
            (sent, latest)
        };
        cx.work_in(window, send, move |this, (sent, latest), window, cx| {
            if this.generation != generation {
                return;
            }
            this.busy = false;
            let (next, error) = match sent {
                Ok(next) => (Some(next), None),
                Err(error) => (latest, Some(describe(&rest_error(error), true, false))),
            };
            if let Some(next) = next {
                this.follow_challenge(next, window, cx);
            }
            this.error = error.map(Into::into);
            cx.notify();
        });
    }

    pub(super) fn submit_factor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = picked(&self.methods, cx);
        let Step::Factor(saved) = &self.step else { return };
        let Some(method) = saved.challenge.methods.get(at).copied() else { return };
        let (saved, code, generation) = ((**saved).clone(), self.code.read(cx).value().to_string(), self.generation);
        self.busy = true;
        let finish = async move {
            let vault = secrets::authentication_vault();
            match vault.finish(&saved, method, &code).await {
                Ok(record) => Ok((record, saved)),
                Err(error) => {
                    let latest = vault.load(&saved.base_url, &saved.user.username).await.ok().flatten();
                    Err((describe(&rest_error(error), true, false), latest))
                }
            }
        };
        cx.work_in(window, finish, move |this, answer, window, cx| {
            if this.generation != generation {
                return;
            }
            this.busy = false;
            match answer {
                Ok((record, saved)) => this.install(record, Some(saved), window, cx),
                Err((error, latest)) => {
                    if let Some(latest) = latest {
                        this.follow_challenge(latest, window, cx);
                    }
                    this.fail(error, cx);
                }
            }
        });
    }

    /// A Vibez account signed in: its credentials saved, then opened.
    pub(super) fn install(
        &mut self,
        record: Record,
        proof: Option<LoginChallenge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        cx.notify();
        let (info, generation) = (record.info.clone(), self.generation);
        let guard = self.guard.clone();
        let save = async move {
            secrets::save_native_login(&record).await?;
            if let Some(proof) = proof.filter(|_| guard.alive()) {
                secrets::complete_native_login(&proof).await;
            }
            Ok(())
        };
        cx.work_in(window, save, move |this, saved, window, cx| {
            if this.generation != generation {
                return;
            }
            match saved {
                Ok(()) => {
                    rv_desktop::sign_in::remember(&info);
                    this.leave(window, cx);
                    cx.emit(super::LoginEvent::SignedIn(Box::new(info)));
                }
                Err(error) => this.fail(describe(&rest_error(error), true, false), cx),
            }
        });
    }
}
