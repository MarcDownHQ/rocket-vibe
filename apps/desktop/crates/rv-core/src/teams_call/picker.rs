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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_distinct_work_accounts_outside_the_call_can_be_confirmed() {
        let snapshot = Snapshot { room: Some("Bea".into()), ..Default::default() };
        let results = json!({"Groups": [{"Type":"People", "Suggestions":[
            {"MRI":"8:orgid:me"}, {"MRI":"8:orgid:BEA"}, {"MRI":"4:+15550111"},
            {"MRI":"28:bot"}, {"MRI":"8:orgid:-bad"}, {"MRI":"8:orgid:bad/extra"},
            {"MRI":"8:orgid:group","PeopleSubtype":"UnifiedGroup"},
            {"MRI":"8:orgid:cal","DisplayName":"Cal","UserPrincipalName":"cal@example.test"},
            {"MRI":"8:orgid:CAL","DisplayName":"Duplicate"},
            {"ExternalDirectoryObjectId":"cam","DisplayName":"Cal"}
        ]}]});
        let found = targets(&snapshot, "8:orgid:ME", "8:orgid:Bea", &results);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "8:orgid:cal");
        assert_eq!(found[0].name, "Cal");
        assert!(found[0].confirmation.contains("Bea"));
        assert!(found[0].confirmation.contains("Cal · cal@example.test"));
        assert!(found[0].confirmation.contains("voicemail") || found[0].confirmation.contains("messagerie vocale"));
        assert!(found[1].confirmation.contains("Cal · 8:orgid:cam"));
    }
}
