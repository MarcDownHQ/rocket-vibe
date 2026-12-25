//! Linking a WhatsApp account: its new sealed state, what the helper says
//! about it, and the one-time adoption of the device the pilot window linked,
//! without a new scan.

use std::sync::Arc;
use std::time::Duration;

use rv_core::session::SessionInfo;
use rv_core::whatsapp::{self, Connector, Snapshot};

use crate::i18n::t;
use crate::secrets;

fn data_dir() -> std::path::PathBuf {
    glib::user_data_dir().join("rocket-vibe-rs")
}

/// Starts the helper on the new state `state`.
pub async fn start(state: &str) -> Result<Arc<Connector>, String> {
    let (path, entry) = whatsapp::state_location(&data_dir(), state);
    let key = secrets::whatsapp_key(&entry, false).await?;
    Connector::start(&whatsapp::Runner::from_env(), &path, key).await
}

/// The link was given up: the helper stops and the half-made state goes.
pub async fn abandon(connector: Option<Arc<Connector>>, state: &str) {
    if let Some(connector) = connector {
        connector.stop();
        exited(&connector).await;
    }
    secrets::forget_whatsapp(&whatsapp::account_info(state, "", "")).await;
}

/// The phone linked `state`: saved, and its helper kept for the session to come.
pub async fn linked(state: &str, connector: Arc<Connector>, jid: &str, name: &str) -> SessionInfo {
    let info = whatsapp::account_info(state, jid, name);
    secrets::save(&info).await;
    rv_core::whatsapp_session::handoff(state, connector);
    info
}

/// Where the link stands, in words.
pub fn status(snapshot: &Snapshot) -> &'static str {
    match snapshot.error.as_deref() {
        Some("client_outdated") => t("wa.client_outdated"),
        Some(code) if number_refused(snapshot) => t(&format!("wa.{code}")),
        Some(_) if snapshot.state == "error" => t("wa.connection_failed"),
        _ => t(&format!("wa.{}", snapshot.state)),
    }
}

/// The phone number asked for a code cannot have one: another may be typed.
pub fn number_refused(snapshot: &Snapshot) -> bool {
    matches!(snapshot.error.as_deref(), Some("phone_invalid" | "pairing_code_failed"))
}

/// The link stopped where asking again may help.
pub fn can_retry(snapshot: &Snapshot) -> bool {
    matches!(snapshot.state.as_str(), "qr_expired" | "error" | "offline")
}

/// A pairing code as WhatsApp shows it: two groups of four.
pub fn pairing_code(code: &str) -> String {
    match code.split_at_checked(4) {
        Some((first, last)) if code.len() == 8 => format!("{first}-{last}"),
        _ => code.to_owned(),
    }
}

/// The device the pilot window linked, made an account once: its state and
/// key stay where they are. None when there is none, it is adopted already,
/// or it cannot start now (another app holds it, its key is missing): the
/// next launch tries again and nothing is deleted.
pub async fn adopt_pilot(accounts: &[SessionInfo]) -> Option<SessionInfo> {
    if accounts.iter().any(|a| whatsapp::state_id(&a.base_url) == Some(whatsapp::PILOT_STATE)) {
        return None;
    }
    let (path, entry) = whatsapp::state_location(&data_dir(), whatsapp::PILOT_STATE);
    if !path.exists() {
        return None;
    }
    crate::on_tokio(async move {
        let key = secrets::whatsapp_key(&entry, true).await.ok()?;
        let connector = Connector::start(&whatsapp::Runner::from_env(), &path, key).await.ok()?;
        let mut changes = connector.subscribe();
        let account = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let s = connector.snapshot();
                if let Some(account) = s.account {
                    return Some(account);
                }
                if s.exited || s.qr.is_some() || s.state == "error" {
                    return None;
                }
                changes.changed().await.ok()?;
            }
        })
        .await
        .ok()
        .flatten();
        let Some((jid, name)) = account else {
            connector.stop();
            return None;
        };
        Some(linked(whatsapp::PILOT_STATE, connector, &jid, &name).await)
    })
    .await
}

async fn exited(connector: &Connector) {
    let mut changes = connector.subscribe();
    let _ = tokio::time::timeout(Duration::from_secs(8), async {
        while !connector.exited() {
            if changes.changed().await.is_err() {
                return;
            }
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_code_reads_in_two_groups() {
        assert_eq!(pairing_code("ABCD1234"), "ABCD-1234");
        assert_eq!(pairing_code("ABC"), "ABC");
    }
}
