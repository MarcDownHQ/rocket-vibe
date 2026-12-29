//! What the security page asks of the server. An operation is written down
//! before it leaves, and a page closed midway leaves it to be resumed.

use std::sync::Arc;
use std::time::Duration;

use rv_core::native::authentication::SecondFactor;
use rv_core::native::security::email::{self, EmailStatus};
use rv_core::native::security::{
    Access, EmailFactorExpectation, FactorAction, FactorState, Guard, ProofAttempt, ProofState, Remote, Scope, Setup,
    Status, Vault,
};
use rv_core::native::{Error, NativeSession};
use rv_core::session::Connection;

#[derive(Clone, Copy, PartialEq)]
pub enum Copied {
    Secret,
    Uri,
    Codes,
}

pub enum Work {
    Refresh,
    Password(String),
    Proof(ProofAttempt, SecondFactor, String),
    ProofMail(ProofAttempt, bool),
    Start(FactorAction),
    EmailFactor(EmailFactorExpectation),
    Enable(Setup, String),
    Clear(String),
    Copy(Copied),
    EmailStart(String, EmailStatus),
    EmailRemove(EmailStatus),
    EmailConfirm(String, String),
    EmailCancel(String),
    EmailAck(String),
}

pub struct Loaded {
    pub access: Access,
    pub proof: Option<ProofState>,
    pub factor: Option<FactorState>,
    pub status: Status,
    /// Whether I proved who I am lately.
    pub recent: bool,
    pub clipboard: Option<String>,
    pub email: Option<email::View>,
}

impl Work {
    /// Whether it was written down before it left, so that a refresh goes on with it.
    pub fn resumable(&self) -> bool {
        !matches!(self, Work::Refresh | Work::Password(_) | Work::Proof(..) | Work::ProofMail(..) | Work::Copy(_))
    }
}

fn supported(known: bool) -> Result<(), Error> {
    if known { Ok(()) } else { Err(Error::Protocol("unsupported_feature")) }
}

/// What to put in the clipboard, if what is on screen is still what the server holds.
fn copied(fresh: &FactorState, kind: Copied, shown: Option<&str>) -> Option<String> {
    match (fresh, kind) {
        (FactorState::Setup(setup), Copied::Secret) if shown == Some(&setup.setup_id) => Some(setup.secret.clone()),
        (FactorState::Setup(setup), Copied::Uri) if shown == Some(&setup.setup_id) => {
            Some(setup.provisioning_uri.clone())
        }
        (FactorState::Codes { receipt_id, codes }, Copied::Codes) if shown == Some(receipt_id) => {
            Some(codes.codes.join("\n"))
        }
        _ => None,
    }
}

async fn once(
    session: &Arc<NativeSession>,
    guard: &Guard,
    vault: &Vault,
    pinned: &mut Option<Scope>,
    shown: Option<&str>,
    work: Work,
) -> Result<Loaded, Error> {
    let access = session.security(guard.clone()).await?;
    let scope = access.scope().clone();
    if pinned.as_ref().is_some_and(|expected| *expected != scope) {
        return Err(Error::Protocol("server_identity_changed"));
    }
    *pinned = Some(scope.clone());
    let factors = session.factors_supported() || session.email_factors_supported();
    let (mut proof, mut factor, mut clipboard, mut mail) = (None, None, None, None);
    match work {
        Work::Refresh => {
            proof = Some(vault.prepare(&scope, &access, "", guard).await?);
            if factors {
                factor = Some(vault.factor_resume(&scope, &access, guard).await?);
            }
        }
        Work::Password(password) => proof = Some(vault.prepare(&scope, &access, &password, guard).await?),
        Work::Proof(saved, method, code) => {
            proof = Some(vault.finish(&saved, &access, method, &code, guard).await?);
        }
        Work::ProofMail(saved, resend) => proof = Some(vault.send_email(&saved, &access, resend, guard).await?),
        Work::Start(action) => factor = Some(vault.factor_start(&scope, &access, action, guard).await?),
        Work::EmailFactor(expected) => {
            supported(session.email_factors_supported())?;
            factor = Some(vault.factor_email_start(&scope, &access, &expected, guard).await?);
        }
        Work::Enable(setup, code) => {
            factor = Some(vault.factor_enable(&scope, &access, &setup, &code, guard).await?);
        }
        Work::Clear(receipt) => {
            if vault.factor_clear(&scope, &receipt, guard).await? {
                factor = Some(FactorState::Idle);
            }
        }
        Work::Copy(kind) => {
            let fresh = vault.factor_resume(&scope, &access, guard).await?;
            clipboard = copied(&fresh, kind, shown);
            factor = Some(fresh);
        }
        Work::EmailStart(address, expected) => {
            supported(session.email_verification_supported())?;
            mail = Some(vault.email_start(&scope, &access, &address, &expected, guard).await?);
        }
        Work::EmailRemove(expected) => {
            supported(session.email_removal_supported())?;
            mail = Some(vault.email_remove(&scope, &access, &expected, guard).await?);
        }
        Work::EmailConfirm(receipt, code) => {
            mail = Some(vault.email_confirm(&scope, &access, &receipt, &code, guard).await?);
        }
        Work::EmailCancel(receipt) => mail = Some(vault.email_cancel(&scope, &access, &receipt, guard).await?),
        Work::EmailAck(receipt) => mail = Some(vault.email_acknowledge(&scope, &access, &receipt, guard).await?),
    }
    if factor.is_none() && matches!(proof, Some(ProofState::Ready)) && factors {
        factor = Some(vault.factor_resume(&scope, &access, guard).await?);
    }
    if mail.is_none() && session.email_supported() {
        mail = Some(vault.email_resume(&scope, &access, guard).await?);
    }
    let status = access.factor_status().await?;
    let recent = access.status().await?.recent;
    access.check()?;
    Ok(Loaded { access, proof, factor, status, recent, clipboard, email: mail })
}

/// Runs `work`. A refresh is asked again once the session is back online: it
/// only resumes what was written down. Nothing else is ever sent twice.
pub async fn run(
    session: Arc<NativeSession>,
    guard: Guard,
    vault: Vault,
    mut pinned: Option<Scope>,
    shown: Option<String>,
    work: Work,
) -> Result<Loaded, Error> {
    let refresh = matches!(work, Work::Refresh);
    let mut result = once(&session, &guard, &vault, &mut pinned, shown.as_deref(), work).await;
    for _ in 0..2 {
        let lost = result.as_ref().is_err_and(|error| matches!(error.code(), "offline" | "session_closed"));
        if !refresh || !lost || session.is_closed() {
            break;
        }
        for _ in 0..200 {
            guard.check()?;
            if session.is_closed() {
                return Err(Error::Protocol("session_closed"));
            }
            if session.status().connection == Connection::Online {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        result = once(&session, &guard, &vault, &mut pinned, shown.as_deref(), Work::Refresh).await;
    }
    result
}

pub fn error_key(code: &str) -> &'static str {
    match code {
        "invalid_email_address" => "email.invalid",
        "email_verification_rejected" => "email.rejected",
        "email_address_taken" => "email.taken",
        "email_removal_rejected" => "email.removal_stale",
        "email_queue_limit" | "email_delivery_limit" | "email_resend_cooldown" => "email.limited",
        "reauthentication_rejected" | "factor_rejected" => "security.rejected",
        "reauthentication_required" => "security.required",
        _ => "security.failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_what_to_do() {
        assert_eq!(error_key("email_resend_cooldown"), "email.limited");
        assert_eq!(error_key("factor_rejected"), "security.rejected");
        assert_eq!(error_key("offline"), "security.failed");
    }

    #[test]
    fn nothing_is_copied_once_what_was_shown_is_gone() {
        assert_eq!(copied(&FactorState::Idle, Copied::Secret, Some("setup")), None);
        let stale = FactorState::Stale { receipt_id: "receipt".into() };
        assert_eq!(copied(&stale, Copied::Codes, Some("receipt")), None);
    }
}
