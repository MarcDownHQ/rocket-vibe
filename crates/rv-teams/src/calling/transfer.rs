use super::hold::{LocalHold, Phase as HoldPhase};
use super::{Caller, LegLinks, calling_url, pushed_body, random_id};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Waiting,
    Calling,
    Failed,
    Transferred,
    Unknown,
    Ended,
}

pub struct Request {
    pub id: String,
    pub url: String,
    pub body: Value,
}

#[derive(Default)]
pub struct BlindTransfer {
    phase: Phase,
    id: String,
    route: String,
    deadline_ms: Option<u64>,
}

pub fn valid_target(me: &str, peer: &str, target: &str) -> bool {
    let Some(account) = target.strip_prefix("8:orgid:") else { return false };
    account.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && account.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && !target.eq_ignore_ascii_case(me)
        && !target.eq_ignore_ascii_case(peer)
}

impl BlindTransfer {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn deadline_ms(&self) -> Option<u64> {
        self.deadline_ms
    }

    pub fn begin(
        &mut self,
        caller: &Caller<'_>,
        connected_peer: Option<&str>,
        leg: &LegLinks,
        hold: &LocalHold,
        target: &str,
        now_ms: u64,
    ) -> Option<Request> {
        let peer = connected_peer.filter(|s| !s.is_empty())?;
        if !valid_target(caller.mri, peer, target) {
            return None;
        }
        if !matches!(self.phase, Phase::Idle | Phase::Failed) || hold.phase() != HoldPhase::Held {
            return None;
        }
        let url = leg.transfer.as_ref().filter(|s| calling_url(s).is_some())?.clone();
        let id = random_id();
        let attempt = Caller { random: &id, ..caller.clone() };
        let body = json!({"callTransfer": {
            "target": {"id": target},
            "transferor": {"details": {
                "id": caller.mri, "endpointId": caller.endpoint, "participantId": caller.participant,
                "languageId": "en-US"
            }, "authorizationToken": null},
            "links": {
                "transferAcceptance": attempt.callback("call/transferAcceptance/"),
                "transferCompletion": attempt.callback("call/transferCompletion/")
            },
            "transferContext": {"customContext": {"callDetails": {}}}
        }});
        self.route = format!("callAgent/{}/{id}/call/", caller.endpoint);
        self.id.clone_from(&id);
        self.phase = Phase::Waiting;
        self.deadline_ms = Some(now_ms + 30_000);
        Some(Request { id, url, body })
    }

    pub fn refused(&mut self, id: &str) -> Option<Phase> {
        if self.phase != Phase::Waiting || self.id != id {
            return None;
        }
        self.finish(Phase::Failed)
    }

    pub fn push(&mut self, envelope: &Value, now_ms: u64) -> Option<Phase> {
        self.deadline_ms?;
        let url = envelope.get("url")?.as_str()?.split('?').next()?.trim_end_matches('/');
        let (prefix, path) = url.rsplit_once(&self.route)?;
        if !prefix.is_empty() && !prefix.ends_with('/') {
            return None;
        }
        if let Some(expired) = self.expire(now_ms) {
            return Some(expired);
        }
        let body = pushed_body(envelope);
        match path {
            "transferAcceptance" if self.phase == Phase::Waiting && body["transferAcceptance"].is_object() => {
                self.phase = Phase::Calling;
                self.deadline_ms = Some(now_ms + 60_000);
                Some(self.phase)
            }
            "transferCompletion" if body.get("transferCompletion").is_some() => {
                let success = body["transferCompletion"]["code"].as_f64() == Some(0.0);
                self.finish(if success { Phase::Transferred } else { Phase::Failed })
            }
            _ => None,
        }
    }

    pub fn expire(&mut self, now_ms: u64) -> Option<Phase> {
        if now_ms < self.deadline_ms? {
            return None;
        }
        self.finish(if self.phase == Phase::Calling { Phase::Unknown } else { Phase::Failed })
    }

    pub fn peer_ended(&mut self) -> Option<Phase> {
        self.finish(if self.phase == Phase::Calling { Phase::Transferred } else { Phase::Ended })
    }

    pub fn leave(&mut self) -> Option<Phase> {
        self.finish(Phase::Ended)
    }

    fn finish(&mut self, outcome: Phase) -> Option<Phase> {
        if matches!(self.phase, Phase::Transferred | Phase::Unknown | Phase::Ended) {
            return None;
        }
        self.phase = outcome;
        self.deadline_ms = None;
        Some(outcome)
    }
}
