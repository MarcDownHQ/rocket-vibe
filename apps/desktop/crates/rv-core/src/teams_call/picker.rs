use std::collections::HashSet;

use super::{Backend, RestError, WindowCall};
use crate::i18n::tf;
use crate::teams::{calling::transfer::valid_target, service};
use crate::voice::Snapshot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferTarget {
    pub id: String,
    pub name: String,
    pub label: String,
    pub confirmation: String,
}

impl WindowCall {
    pub async fn transfer_targets(&self, snapshot: &Snapshot, query: &str) -> Result<Vec<TransferTarget>, RestError> {
        let Some(peer) = snapshot.transfer_peer() else { return Ok(Vec::new()) };
        let Backend::Teams(teams) = self.session.backend() else { return Ok(Vec::new()) };
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let results = teams.service.new_chat_suggestions(query).await?;
        Ok(targets(snapshot, teams.me(), peer, &results))
    }
}

fn targets(snapshot: &Snapshot, me: &str, peer: &str, results: &serde_json::Value) -> Vec<TransferTarget> {
    let source = snapshot
        .participants
        .iter()
        .find(|p| !p.local && p.identity.eq_ignore_ascii_case(peer))
        .and_then(|p| p.name.as_deref())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| snapshot.room.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or(peer);
    let mut seen = HashSet::new();
    service::people(results, me)
        .into_iter()
        .filter(|p| valid_target(me, peer, &p.mri) && seen.insert(p.mri.to_ascii_lowercase()))
        .map(|p| {
            let account = p.upn.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| p.mri.clone());
            let name = if p.name.trim().is_empty() || p.name == p.mri { account.clone() } else { p.name };
            let label = if name == account { name.clone() } else { format!("{name} · {account}") };
            let confirmation = tf("call.transfer_confirm", &[("peer", source), ("target", &label)]);
            TransferTarget { id: p.mri, name, label, confirmation }
        })
        .collect()
}
