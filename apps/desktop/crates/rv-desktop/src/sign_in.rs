//! Signing in, without its page: what is asked of a server, what its answers
//! mean in words, and the server proposed first.

use rv_core::native::authentication_vault::Prepared;
use rv_core::native::factor_email::Intent;
use rv_core::native::{self, ServerKind, authentication};
use rv_core::rest::{RestError, TwoFactorCode};
use rv_core::server::ServerProfile;
use rv_core::session::{self, SessionInfo};

use crate::i18n::{t, tf};
use crate::{config_dir, secrets};

const DEFAULT_SERVER: &str = "https://chat.barrut.me";

fn last_server_file() -> std::path::PathBuf {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.join("last-server")
}

/// The address of the last server signed in to.
pub fn last_server() -> String {
    let last = std::fs::read_to_string(last_server_file()).unwrap_or_else(|_| DEFAULT_SERVER.to_owned());
    last.trim().to_owned()
}

/// `info`'s server becomes the one proposed first, and its account the one opened at startup.
pub fn remember(info: &SessionInfo) {
    let _ = std::fs::write(last_server_file(), &info.base_url);
    secrets::remember_server(&info.base_url);
    secrets::set_active(info);
}

/// What the page asked for.
pub struct Attempt {
    pub server: url::Url,
    pub kind: ServerKind,
    pub user: String,
    pub password: String,
    pub two_factor: Option<TwoFactorCode>,
    pub invitation: Option<String>,
    pub recovery_code: Option<String>,
}

pub enum Outcome {
    /// Signed in, not saved yet.
    Session(Box<SessionInfo>),
    /// A Vibez server's answer: signed in, or one more factor to give.
    Native(Box<Prepared>),
}

pub async fn sign_in(attempt: Attempt) -> Result<Outcome, RestError> {
    let Attempt { server, kind, user, password, two_factor, invitation, recovery_code } = attempt;
    if let Some(discovery) = native::probe_as(&server, kind).await.map_err(native::rest_error)? {
        let step = if let Some(code) = recovery_code {
            authentication::start_account_code(&server, &discovery, &user, &password, &code, true).await
        } else if let Some(invitation) = invitation {
            authentication::start_account_code(&server, &discovery, &user, &password, &invitation, false).await
        } else {
            authentication::start(&server, &discovery, &user, &password).await
        }
        .map_err(native::rest_error)?;
        let prepared = secrets::authentication_vault().prepare(step).await.map_err(native::rest_error)?;
        Ok(Outcome::Native(Box::new(prepared)))
    } else if recovery_code.is_some() {
        Err(native::rest_error(native::Error::Protocol("recovery_unavailable")))
    } else if invitation.is_some() {
        Err(native::rest_error(native::Error::Protocol("invitation_unavailable")))
    } else {
        session::login_as(&server, kind, &user, &password, two_factor)
            .await
            .map(|info| Outcome::Session(Box::new(info)))
    }
}

/// Why a sign-in was refused.
pub fn describe(e: &RestError, asking_code: bool, recovering: bool) -> String {
    match e.error.as_deref() {
        Some("not_native") => return t("login.not_vibez").into(),
        Some("factor_rejected" | "invalid_factor_code") => return t("login.bad_code").into(),
        Some("factor_expired") => return t("login.factor_expired").into(),
        Some("factor_unavailable") => return t("login.factor_unavailable").into(),
        Some("secure_storage_unavailable") => return t("login.secure_storage").into(),
        Some("recovery_rejected") => return t("login.recovery_rejected").into(),
        Some("invitation_rejected") => return t("login.invitation_rejected").into(),
        Some("invalid_request") => {
            return t(if recovering { "login.recovery_help" } else { "login.invitation_help" }).into();
        }
        _ => {}
    }
    match e.status {
        0 => t("login.unreachable").into(),
        401 if asking_code => t("login.bad_code").into(),
        401 => t("login.rejected").into(),
        429 => t("login.too_many").into(),
        _ => e.message.clone(),
    }
}

/// Why Microsoft's sign-in ended without an account.
pub fn teams_failed(e: &RestError) -> String {
    match e.error.as_deref() {
        Some("expired") => t("teams.expired").to_owned(),
        Some("declined") => t("teams.declined").to_owned(),
        Some(code) => tf("teams.failedCode", &[("code", code)]),
        None => tf("teams.failedCode", &[("code", &e.status.to_string())]),
    }
}

/// Why Slack's sign-in ended without an account.
pub fn slack_failed(code: &str) -> String {
    match code {
        "supported_browser_missing" => t("slack.browserMissing").to_owned(),
        "browser_closed" => t("slack.browserClosed").to_owned(),
        "timeout" => t("slack.browserTimeout").to_owned(),
        code => tf("slack.browserFailedCode", &[("code", code)]),
    }
}

/// What a server that answers is and offers, on one line; false when it cannot be signed in to here.
pub fn server_facts(profile: &ServerProfile) -> (String, bool) {
    if !profile.password_login {
        return (t("login.probe_no_password").to_owned(), false);
    }
    let product = rv_core::server::product(&profile.genre);
    let mut facts = vec![format!("{product} {}", profile.version).trim_end().to_owned()];
    if profile.genre == "kchat" {
        facts.push(t("login.kchat_help").to_owned());
    }
    if profile.two_factor {
        facts.push(t("login.probe_2fa").to_owned());
    }
    if profile.e2e {
        facts.push(t("login.probe_e2e").to_owned());
    }
    (facts.join(" · "), true)
}

/// Nothing answering as the chosen kind; under Auto, as any server the app speaks.
pub fn probe_failed(e: &RestError, kind: ServerKind) -> String {
    if e.error.as_deref() == Some("not_native") {
        return t("login.not_vibez").to_owned();
    }
    let product = match kind {
        ServerKind::RocketChat => "Rocket.Chat",
        ServerKind::Mattermost => "Mattermost",
        ServerKind::Kchat => "kChat",
        ServerKind::Vibez => "Vibez",
        _ => return t("login.probe_failed_any").to_owned(),
    };
    tf("login.probe_failed", &[("product", product)])
}

pub fn email_delivery_text(intent: Option<&Intent>) -> &'static str {
    use rv_core::native::security::email::EmailDeliveryState;
    t(match intent {
        None => "email.request_code",
        Some(intent) => match intent.status.as_ref().map(|s| &s.delivery) {
            None => "email.delivery_unknown",
            Some(EmailDeliveryState::Queued) => "email.queued",
            Some(EmailDeliveryState::Sending) => "email.sending",
            Some(EmailDeliveryState::Deferred) => "email.deferred",
            Some(EmailDeliveryState::Accepted) => "email.accepted",
            Some(EmailDeliveryState::Exhausted) => "email.exhausted",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, error: Option<&str>) -> RestError {
        RestError { status, error: error.map(str::to_owned), ..RestError::network("as said".into()) }
    }

    #[test]
    fn a_refusal_is_told_by_its_code_then_by_its_status() {
        assert_eq!(describe(&refused(400, Some("invalid_request")), false, true), t("login.recovery_help"));
        assert_eq!(describe(&refused(400, Some("invalid_request")), false, false), t("login.invitation_help"));
        assert_eq!(describe(&refused(401, None), true, false), t("login.bad_code"));
        assert_eq!(describe(&refused(401, None), false, false), t("login.rejected"));
        assert_eq!(describe(&refused(0, None), false, false), t("login.unreachable"));
        let silent = native::rest_error(native::Error::Protocol("discovery_unavailable"));
        assert_eq!(describe(&silent, false, false), t("login.unreachable"));
        assert_eq!(describe(&refused(500, None), false, false), "as said");
        assert_eq!(teams_failed(&refused(503, None)), tf("teams.failedCode", &[("code", "503")]));
        assert_eq!(slack_failed("timeout"), t("slack.browserTimeout"));
        assert!(probe_failed(&refused(0, None), ServerKind::Mattermost).contains("Mattermost"));
        assert_eq!(probe_failed(&refused(0, None), ServerKind::Auto), t("login.probe_failed_any"));
    }

    #[test]
    fn a_server_says_what_it_is_and_what_it_offers() {
        let mut profile = ServerProfile {
            genre: "rocketchat".into(),
            base_url: String::new(),
            version: "8.5".into(),
            password_login: true,
            two_factor: true,
            e2e: false,
            oauth: Vec::new(),
            account_invitations: false,
            account_recovery: false,
            email_recovery: false,
            native_identity: None,
        };
        assert_eq!(server_facts(&profile), (format!("Rocket.Chat 8.5 · {}", t("login.probe_2fa")), true));
        profile.password_login = false;
        assert_eq!(server_facts(&profile), (t("login.probe_no_password").to_owned(), false));
    }
}
