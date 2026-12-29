//! The security of a Vibez account: proving who I am, the authenticator, its
//! backup codes and the email address. What it shows is forgotten with it.

use std::cell::RefCell;
use std::sync::Arc;

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::native::NativeSession;
use rv_core::native::authentication::{SecondFactor, method_name};
use rv_core::native::factor_email::Intent;
use rv_core::native::security::email::{self, EmailDeliveryState};
use rv_core::native::security::{
    EmailFactorExpectation, FactorAction, FactorState, Guard, PendingFactor, ProofState, Scope, Status,
};
use rv_desktop::i18n::{t, tn};
use rv_desktop::secrets;

use crate::form::Host;
use crate::style;
use crate::totp_qr::Matrix;
use crate::ui::{self, Tasks};
use crate::{native_form as form, widgets};

mod work;

use work::{Copied, Loaded, Work, error_key};

/// The account is no longer the one the page was opened for: whatever holds
/// the page closes.
pub struct Closed;

pub struct Page {
    session: Arc<NativeSession>,
    guard: Guard,
    busy: bool,
    failed: bool,
    password: Entity<InputState>,
    proof_code: Entity<InputState>,
    setup_code: Entity<InputState>,
    address: Entity<InputState>,
    email_code: Entity<InputState>,
    /// The second factor picked among those the server takes.
    method: usize,
    proof: ProofState,
    factor: FactorState,
    status: Option<Status>,
    email: Option<email::View>,
    /// Moves with what is known of the email: a question about an older state
    /// is no longer answered.
    revision: u64,
    scope: Option<Scope>,
}

impl EventEmitter<Closed> for Page {}

impl Drop for Page {
    fn drop(&mut self) {
        self.guard.cancel();
    }
}

thread_local! {
    static SHOWN: RefCell<Option<WeakEntity<Page>>> = const { RefCell::new(None) };
}

/// The Security page of the settings. Closing the settings drops it.
pub fn page(host: &Host, session: Arc<NativeSession>, window: &mut Window, cx: &mut App) -> Entity<Page> {
    let page = cx.new(|cx| Page::new(session, window, cx));
    let host = host.clone();
    window.subscribe(&page, cx, move |_, _: &Closed, window, cx| host.close(window, cx)).detach();
    SHOWN.set(Some(page.downgrade()));
    page
}

/// The window goes out of sight: the page does not wait there.
pub fn hidden(window: &mut Window, cx: &mut App) {
    if let Some(page) = SHOWN.take().and_then(|page| page.upgrade()) {
        page.update(cx, |page, cx| page.close(window, cx));
    }
}

pub fn email_delivery_text(intent: Option<&Intent>) -> &'static str {
    let Some(intent) = intent else { return t("email.request_code") };
    t(intent.status.as_ref().map_or("email.delivery_unknown", |status| delivery_key(&status.delivery)))
}

fn delivery_key(delivery: &EmailDeliveryState) -> &'static str {
    match delivery {
        EmailDeliveryState::Queued => "email.queued",
        EmailDeliveryState::Sending => "email.sending",
        EmailDeliveryState::Deferred => "email.deferred",
        EmailDeliveryState::Accepted => "email.accepted",
        EmailDeliveryState::Exhausted => "email.exhausted",
    }
}

fn group(title: &'static str) -> Div {
    div().flex().flex_col().gap(px(8.)).child(form::section(t(title)))
}

impl Page {
    fn new(session: Arc<NativeSession>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |masked: bool,
                     enter: fn(&mut Self, &mut Window, &mut Context<Self>),
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let input = cx.new(|cx| InputState::new(window, cx).masked(masked));
            cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    enter(this, window, cx);
                }
            })
            .detach();
            input
        };
        let mut page = Page {
            session,
            guard: Guard::new(),
            busy: false,
            failed: false,
            password: field(true, Self::submit_password, window, cx),
            proof_code: field(false, Self::submit_proof, window, cx),
            setup_code: field(false, Self::enable, window, cx),
            address: field(false, Self::start_email, window, cx),
            email_code: field(true, Self::confirm_email, window, cx),
            method: 0,
            proof: ProofState::Password,
            factor: FactorState::Idle,
            status: None,
            email: None,
            revision: 0,
            scope: None,
        };
        page.run(Work::Refresh, window, cx);
        page
    }

    /// What was typed in a field, which is emptied.
    fn take(&self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) -> String {
        input.update(cx, |input, cx| {
            let text = input.value().to_string();
            input.set_value("", window, cx);
            text
        })
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.password, &self.proof_code, &self.setup_code, &self.address, &self.email_code] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.proof = ProofState::Password;
        self.factor = FactorState::Idle;
        self.status = None;
        self.email = None;
        self.revision += 1;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.guard.cancel();
        self.clear(window, cx);
        cx.emit(Closed);
    }

    fn idle(&self) -> bool {
        !self.busy && self.guard.alive()
    }

    fn run(&mut self, work: Work, window: &mut Window, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        self.busy = true;
        cx.notify();
        let shown = match &self.factor {
            FactorState::Setup(setup) => Some(setup.setup_id.clone()),
            FactorState::Codes { receipt_id, .. } => Some(receipt_id.clone()),
            _ => None,
        };
        let (mailed, resumable) = (matches!(work, Work::ProofMail(..)), work.resumable());
        let work = work::run(
            self.session.clone(),
            self.guard.clone(),
            secrets::security_vault(),
            self.scope.clone(),
            shown,
            work,
        );
        cx.work_in(window, work, move |this, result, window, cx| {
            if !this.guard.alive() {
                return;
            }
            this.busy = false;
            this.failed = result.is_err();
            cx.notify();
            match result {
                Ok(loaded) => this.loaded(loaded, window, cx),
                Err(error) => this.refused(error.code(), mailed, resumable, window, cx),
            }
        });
    }

    fn loaded(&mut self, loaded: Loaded, window: &mut Window, cx: &mut Context<Self>) {
        if loaded.access.check().is_err() {
            if self.session.is_closed() {
                return self.close(window, cx);
            }
            self.clear(window, cx);
            return self.run(Work::Refresh, window, cx);
        }
        self.scope = Some(loaded.access.scope().clone());
        if let Some(proof) = loaded.proof {
            self.proof = proof;
        }
        if let Some(factor) = loaded.factor {
            self.factor = factor;
        }
        self.status = Some(loaded.status);
        self.take(&self.email_code.clone(), window, cx);
        self.email = loaded.email;
        self.revision += 1;
        if !loaded.recent && matches!(self.proof, ProofState::Ready) {
            self.proof = ProofState::Password;
        }
        if let ProofState::Challenge(saved) = &self.proof {
            let known = saved.challenge().map_or(0, |challenge| challenge.methods.len());
            if self.method >= known {
                self.method = 0;
            }
        }
        if let Some(text) = loaded.clipboard {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            ui::toast(t("security.copied"), window, cx);
        }
    }

    fn refused(&mut self, code: &str, mailed: bool, resumable: bool, window: &mut Window, cx: &mut Context<Self>) {
        if code == "reauthentication_required" {
            self.proof = ProofState::Password;
        }
        if matches!(code, "server_identity_changed" | "session_rejected")
            || (code == "session_closed" && self.session.is_closed())
        {
            return self.close(window, cx);
        }
        // Another connection took over, as after a factor changed: what is
        // shown is no longer known to be true.
        if code == "session_closed" {
            self.clear(window, cx);
            if resumable {
                return self.run(Work::Refresh, window, cx);
            }
        }
        ui::toast(t(error_key(code)), window, cx);
        if mailed {
            self.run(Work::Refresh, window, cx);
        }
    }

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = self.take(&self.password.clone(), window, cx);
        self.run(Work::Password(password), window, cx);
    }

    fn chosen(&self) -> Option<SecondFactor> {
        match &self.proof {
            ProofState::Challenge(saved) => saved.challenge()?.methods.get(self.method).copied(),
            _ => None,
        }
    }

    fn submit_proof(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.take(&self.proof_code.clone(), window, cx);
        if let (Some(method), ProofState::Challenge(saved)) = (self.chosen(), &self.proof) {
            self.run(Work::Proof((**saved).clone(), method, code), window, cx);
        }
    }

    fn mail_proof(&mut self, resend: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.take(&self.proof_code.clone(), window, cx);
        if let ProofState::Challenge(saved) = &self.proof {
            self.run(Work::ProofMail((**saved).clone(), resend), window, cx);
        }
    }

    fn enable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.take(&self.setup_code.clone(), window, cx);
        if let FactorState::Setup(setup) = &self.factor {
            self.run(Work::Enable((**setup).clone(), code), window, cx);
        }
    }

    /// Ends what is kept of a factor: codes written down, a setup outdated or given up.
    fn clear_factor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let FactorState::Codes { receipt_id, .. }
        | FactorState::Stale { receipt_id }
        | FactorState::Pending { receipt_id, .. } = &self.factor
        {
            self.run(Work::Clear(receipt_id.clone()), window, cx);
        }
    }

    /// Goes on with what waits for a proof of who I am, or asks for it.
    fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = match &self.proof {
            ProofState::Ready => return self.run(Work::Refresh, window, cx),
            ProofState::Password => &self.password,
            ProofState::Challenge(_) => &self.proof_code,
        };
        field.update(cx, |input, cx| input.focus(window, cx));
        ui::toast(t("security.required"), window, cx);
    }

    /// Asks before `work`, which only runs on what was on screen when asked.
    fn ask(
        &mut self,
        title: &'static str,
        body: String,
        danger: bool,
        work: Work,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.idle() {
            return;
        }
        let (page, revision, work) = (cx.weak_entity(), self.revision, RefCell::new(Some(work)));
        let run = move |window: &mut Window, cx: &mut App| {
            let Some(work) = work.take() else { return };
            let _ = page.update(cx, |page, cx| {
                if page.revision == revision {
                    page.run(work, window, cx);
                }
            });
        };
        ui::confirm(t(title), body, t(title), danger, run, window, cx);
    }

    fn contact(&self) -> Option<&email::EmailStatus> {
        let view = self.email.as_ref()?;
        (matches!(view.state, email::State::Idle) && view.status.address.is_some()).then_some(&view.status)
    }

    fn change_email_factor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(contact), Some(factors)) = (self.contact().cloned(), self.status.clone()) else { return };
        let enabled = !factors.email;
        let (key, body) = if enabled {
            ("email.factor_enable", "email.factor_enable_body")
        } else {
            ("email.factor_disable", "email.factor_disable_body")
        };
        let body = format!("{}\n\n{}", contact.address.as_deref().unwrap_or_default(), t(body));
        let work = Work::EmailFactor(EmailFactorExpectation { contact, factors, enabled });
        self.ask(key, body, !enabled, work, window, cx);
    }

    fn start_email(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.take(&self.address.clone(), window, cx).trim().to_owned();
        if let Some(view) = &self.email
            && matches!(view.state, email::State::Idle)
        {
            self.run(Work::EmailStart(address, view.status.clone()), window, cx);
        }
    }

    fn remove_email(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(contact) = self.contact().cloned() else { return };
        let body = format!("{}\n\n{}", contact.address.as_deref().unwrap_or_default(), t("email.remove_body"));
        self.ask("email.remove", body, true, Work::EmailRemove(contact), window, cx);
    }

    fn confirm_email(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.take(&self.email_code.clone(), window, cx).trim().to_owned();
        if let Some(email::View { state: email::State::Pending { receipt_id, .. }, .. }) = &self.email {
            self.run(Work::EmailConfirm(receipt_id.clone(), code), window, cx);
        }
    }

    fn end_email(&mut self, acknowledge: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.take(&self.email_code.clone(), window, cx);
        let receipt = self.email.as_ref().and_then(|view| view.state.receipt()).map(str::to_owned);
        if let Some(receipt) = receipt {
            let work = if acknowledge { Work::EmailAck(receipt) } else { Work::EmailCancel(receipt) };
            self.run(work, window, cx);
        }
    }

    fn button(
        &self,
        id: &'static str,
        key: &'static str,
        enabled: bool,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        form::button(id, t(key), enabled && self.idle(), cx.listener(move |this, _, window, cx| run(this, window, cx)))
    }

    fn status_row(&self) -> Stateful<Div> {
        let supported = self.session.factors_supported() || self.session.email_factors_supported();
        let enabled = self.status.as_ref().filter(|status| status.totp || status.email);
        let title = match (&self.status, self.failed) {
            (None, false) => "security.loading",
            (Some(_), _) if supported => {
                if enabled.is_some() {
                    "security.enabled"
                } else {
                    "security.disabled"
                }
            }
            _ => "security.title",
        };
        let detail = match enabled {
            Some(status) => tn("security.remaining", i64::from(status.backup_codes_remaining)),
            None if matches!(self.proof, ProofState::Ready) => t("security.ready").into(),
            None => t("security.required").into(),
        };
        form::row(t(title), detail)
    }

    fn proof_rows(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let saved = match &self.proof {
            ProofState::Ready => return None,
            ProofState::Password => {
                return (self.status.is_some() || self.failed).then(|| {
                    group("security.required")
                        .child(widgets::pill_field(t("login.password"), &self.password, window, cx))
                        .child(self.button("password-submit", "security.verify", true, Self::submit_password, cx))
                });
            }
            ProofState::Challenge(saved) => saved,
        };
        let methods = saved.challenge().map(|challenge| challenge.methods.clone()).unwrap_or_default();
        let chosen = methods.get(self.method).map_or("", |method| method_name(*method));
        let caption = match chosen {
            "recovery_code" => "login.code_recovery_code",
            "email" => "email.code",
            _ => "login.code_totp",
        };
        let choices: Vec<_> = methods
            .iter()
            .enumerate()
            .map(|(at, method)| {
                let key = match method_name(*method) {
                    "recovery_code" => "login.factor_backup",
                    "email" => "login.factor_email",
                    _ => "login.factor_totp",
                };
                let pick = cx.listener(move |this, _, window, cx| {
                    this.method = at;
                    this.take(&this.proof_code.clone(), window, cx);
                    cx.notify();
                });
                form::button(("proof-method", at), t(key), self.idle(), pick)
                    .when(at == self.method, |button| button.primary())
            })
            .collect();
        let intent = saved.email();
        let delivers = self.session.email_factor_delivery_supported();
        let send = if intent.is_some() { "email.resume_delivery" } else { "email.send_code" };
        Some(
            group("security.required")
                .when(methods.len() > 1, |rows| {
                    rows.child(form::note(t("security.method"))).child(div().flex().gap(px(8.)).children(choices))
                })
                .when(chosen == "email", |rows| {
                    rows.child(form::row(t("email.code"), email_delivery_text(intent)))
                        .child(self.button(
                            "proof-mail",
                            send,
                            intent.is_some() || delivers,
                            |this, window, cx| this.mail_proof(false, window, cx),
                            cx,
                        ))
                        .when(intent.is_some_and(|intent| intent.status.is_some()), |rows| {
                            rows.child(self.button(
                                "proof-mail-again",
                                "email.resend_code",
                                delivers,
                                |this, window, cx| this.mail_proof(true, window, cx),
                                cx,
                            ))
                        })
                })
                .child(widgets::pill_field(t(caption), &self.proof_code, window, cx))
                .child(self.button("proof-submit", "security.verify", true, Self::submit_proof, cx)),
        )
    }

    fn factor_rows(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let totp = self.session.factors_supported();
        let copy = |id, key, kind, cx: &mut Context<Self>| {
            self.button(id, key, true, move |this, window, cx| this.run(Work::Copy(kind), window, cx), cx)
        };
        let private = |text: String| form::note(text).font_family(style::mono()).p(px(8.));
        match &self.factor {
            FactorState::Setup(setup) if totp => Some(
                group("security.setup")
                    .child(form::note(t("security.setup_body")))
                    .children(Matrix::totp(&setup.provisioning_uri).map(|matrix| matrix.draw(t("security.qr"))))
                    .child(private(setup.secret.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(8.))
                            .child(copy("copy-secret", "security.copy_secret", Copied::Secret, cx))
                            .child(copy("copy-uri", "security.copy_uri", Copied::Uri, cx)),
                    )
                    .child(widgets::pill_field(t("login.code_totp"), &self.setup_code, window, cx))
                    .child(self.button("factor-enable", "security.enable", true, Self::enable, cx)),
            ),
            FactorState::Codes { codes, .. } => Some(
                group("security.codes")
                    .child(form::note(t("security.codes_body")))
                    .child(private(codes.codes.join("\n")))
                    .child(copy("copy-codes", "security.copy_codes", Copied::Codes, cx))
                    .child(self.button("codes-saved", "security.saved", true, Self::clear_factor, cx)),
            ),
            FactorState::Pending { action, .. } => {
                let title = match action {
                    PendingFactor::Setup => "security.setup",
                    PendingFactor::Regenerate => "security.regenerate",
                    PendingFactor::Disable => "security.disable",
                    PendingFactor::EmailEnable => "email.factor_enable",
                    PendingFactor::EmailDisable => "email.factor_disable",
                };
                Some(
                    group(title)
                        .child(form::note(t("security.pending_body")))
                        .child(self.button("factor-continue", "security.continue", true, Self::resume, cx))
                        .child(self.button("factor-cancel", "security.cancel_pending", true, Self::clear_factor, cx)),
                )
            }
            FactorState::Stale { .. } => {
                Some(div().flex().flex_col().gap(px(8.)).child(form::note(t("security.stale"))).child(self.button(
                    "factor-discard",
                    "security.discard",
                    true,
                    Self::clear_factor,
                    cx,
                )))
            }
            FactorState::Idle if totp => {
                let status = self.status.as_ref()?;
                let enabled = status.totp || status.email;
                let start = |action| {
                    move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.run(Work::Start(action), window, cx);
                    }
                };
                Some(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .when(!status.totp, |row| {
                            let setup = start(FactorAction::Setup);
                            row.child(self.button("factor-setup", "security.setup", true, setup, cx))
                        })
                        .when(enabled, |row| {
                            row.child(self.button(
                                "factor-regenerate",
                                "security.regenerate",
                                true,
                                |this, window, cx| {
                                    let work = Work::Start(FactorAction::Regenerate);
                                    let body = t("security.regenerate_body").to_owned();
                                    this.ask("security.regenerate", body, true, work, window, cx);
                                },
                                cx,
                            ))
                        })
                        .when(status.totp, |row| {
                            row.child(
                                self.button(
                                    "factor-disable",
                                    "security.disable",
                                    true,
                                    |this, window, cx| {
                                        let work = Work::Start(FactorAction::Disable);
                                        let body = t("security.disable_body").to_owned();
                                        this.ask("security.disable", body, true, work, window, cx);
                                    },
                                    cx,
                                )
                                .danger(),
                            )
                        }),
                )
            }
            _ => None,
        }
    }

    fn email_rows(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (status, view) = (self.status.as_ref()?, self.email.as_ref()?);
        if !self.session.email_supported() {
            return None;
        }
        let ready = matches!(self.proof, ProofState::Ready);
        let known = view.status.address.is_some();
        let current = if known { "email.current" } else { "email.none" };
        let rows = group("email.title")
            .child(form::note(t("email.private")))
            .child(form::row(t(current), view.status.address.clone().unwrap_or_default()))
            .when(self.session.email_factors_supported(), |rows| {
                let (title, detail) = if status.email {
                    ("email.factor_enabled", t("email.factor_contact"))
                } else {
                    ("email.factor_disabled", "")
                };
                rows.child(form::row(t(title), detail))
            });
        let cancel = |key, cx: &mut Context<Self>| {
            self.button("email-cancel", key, true, |this, window, cx| this.end_email(false, window, cx), cx)
        };
        let done = |cx: &mut Context<Self>| {
            self.button("email-done", "email.done", true, |this, window, cx| this.end_email(true, window, cx), cx)
        };
        Some(match &view.state {
            email::State::Idle => {
                let verifies = !status.email && self.session.email_verification_supported();
                let factor =
                    self.session.email_factors_supported() && known && matches!(self.factor, FactorState::Idle);
                let key = if status.email { "email.factor_disable" } else { "email.factor_enable" };
                let allowed = ready && (status.email || self.session.email_factor_delivery_supported());
                rows.when(factor, |rows| {
                    rows.child(self.button("email-factor", key, allowed, Self::change_email_factor, cx))
                })
                .when(verifies, |rows| {
                    rows.child(widgets::pill_field(t("email.address"), &self.address, window, cx)).child(self.button(
                        "email-start",
                        "email.start",
                        ready,
                        Self::start_email,
                        cx,
                    ))
                })
                .when(self.session.email_removal_supported() && !status.email && known, |rows| {
                    rows.child(self.button("email-remove", "email.remove", ready, Self::remove_email, cx).danger())
                })
            }
            email::State::Pending { address, delivery, .. } => rows
                .child(form::row(t("email.pending"), format!("{address}\n{}", t(delivery_key(delivery)))))
                .child(widgets::pill_field(t("email.code"), &self.email_code, window, cx))
                .child(self.button("email-confirm", "email.confirm", ready, Self::confirm_email, cx))
                .child(cancel("email.cancel", cx)),
            email::State::AwaitingProof { address, .. } => rows
                .child(form::row(t("email.pending"), format!("{address}\n{}", t("email.awaiting_proof"))))
                .child(self.button("email-continue", "security.continue", true, Self::resume, cx))
                .child(cancel("email.cancel", cx)),
            email::State::RemovalPending { .. } => rows
                .child(form::row(t("email.removal_pending"), ""))
                .child(self.button("email-continue", "security.continue", true, Self::resume, cx))
                .child(cancel("email.cancel_removal", cx)),
            email::State::Verified { .. } => rows.child(form::row(t("email.verified"), "")).child(done(cx)),
            email::State::Removed { .. } => rows.child(form::row(t("email.removed"), "")).child(done(cx)),
            email::State::Stale { .. } => {
                rows.child(form::row(t("email.stale"), "")).child(cancel("email.restart", cx))
            }
            email::State::RemovalStale { .. } => {
                rows.child(form::row(t("email.removal_stale"), "")).child(cancel("email.close_removal", cx))
            }
        })
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::form::page()
            .gap(px(10.))
            .child(self.status_row())
            .children(self.proof_rows(window, cx))
            .children(self.factor_rows(window, cx))
            .children(self.email_rows(window, cx))
            .when(self.failed, |body| {
                body.child(self.button(
                    "security-refresh",
                    "security.retry",
                    true,
                    |this, window, cx| this.run(Work::Refresh, window, cx),
                    cx,
                ))
            })
    }
}
