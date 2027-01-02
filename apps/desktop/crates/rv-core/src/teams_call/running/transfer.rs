use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::broadcast;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::{Identity, Over, TeamsSync, VoiceController, hold::Context};
use crate::teams::calling::hold::LocalHold;
use crate::teams::calling::transfer::{BlindTransfer, Phase};
use crate::voice::{CallTransfer, ConnectionState, HoldPhase, TransferAction, TransferPhase};

pub(super) struct Session {
    model: BlindTransfer,
    status: Option<CallTransfer>,
    start: Instant,
    pushes: broadcast::Receiver<(Instant, Value)>,
    posts: JoinSet<(String, bool)>,
    endpoint: String,
    conversation: String,
    answered_at: Arc<std::sync::OnceLock<Instant>>,
}

impl Session {
    pub(super) fn new(
        pushes: broadcast::Receiver<(Instant, Value)>,
        endpoint: String,
        conversation: String,
        answered_at: Arc<std::sync::OnceLock<Instant>>,
    ) -> Self {
        Self {
            model: BlindTransfer::default(),
            status: None,
            start: Instant::now(),
            pushes,
            posts: JoinSet::new(),
            endpoint,
            conversation,
            answered_at,
        }
    }

    pub(super) fn pending(&self) -> bool {
        self.model.deadline_ms().is_some()
    }

    pub(super) fn refresh(&mut self, voice: &VoiceController, phase: HoldPhase, ctx: &Context) {
        if self.pending() {
            voice.transfer_status(self.status.clone());
            return;
        }
        let peer = ctx.peer.as_ref();
        let same = self.status.as_ref().filter(|s| Some(&s.peer) == peer);
        let before = same.map(|s| s.phase);
        let next = match phase {
            HoldPhase::Live if voice.snapshot().state == ConnectionState::Connected => TransferPhase::Available,
            HoldPhase::Holding if before == Some(TransferPhase::Preparing) => TransferPhase::Preparing,
            HoldPhase::Held => match before {
                Some(TransferPhase::Preparing | TransferPhase::Choosing) => TransferPhase::Choosing,
                Some(TransferPhase::Failed) => TransferPhase::Failed,
                _ => TransferPhase::Available,
            },
            _ => {
                self.status = None;
                voice.transfer_status(None);
                return;
            }
        };
        let target_name = same.filter(|_| next == TransferPhase::Failed).and_then(|s| s.target_name.clone());
        self.status = peer.map(|peer| CallTransfer { peer: peer.clone(), phase: next, target_name });
        voice.transfer_status(self.status.clone());
    }

    pub(super) fn act(
        &mut self,
        action: (String, TransferAction),
        ctx: &Context,
        hold: &LocalHold,
        teams: &Arc<TeamsSync>,
        identity: &mut Identity,
    ) -> bool {
        let (peer, action) = action;
        let Some(status) = self.status.as_mut().filter(|s| s.peer == peer && ctx.peer.as_ref() == Some(&peer)) else {
            return false;
        };
        match action {
            TransferAction::Choose if matches!(status.phase, TransferPhase::Available | TransferPhase::Failed) => {
                status.phase = TransferPhase::Preparing;
                return !hold.silent();
            }
            TransferAction::Cancel => self.status = None,
            TransferAction::Send { target, name }
                if matches!(status.phase, TransferPhase::Choosing | TransferPhase::Failed) =>
            {
                let caller = super::hold::caller(teams, identity);
                let Some(post) = self.model.begin(
                    &caller,
                    Some(&peer),
                    &ctx.leg(),
                    hold,
                    &target,
                    self.start.elapsed().as_millis() as u64,
                ) else {
                    return false;
                };
                self.pushes = self.pushes.resubscribe();
                status.phase = TransferPhase::Waiting;
                status.target_name = Some(name);
                let chain = identity.chain.clone();
                let teams = teams.clone();
                self.posts.spawn(async move {
                    let result = teams.service.calling_post(&post.url, &chain, &post.body).await;
                    (post.id, result.is_ok())
                });
            }
            _ => {}
        }
        false
    }

    fn apply(&mut self, voice: &VoiceController, phase: Phase) -> Option<Over> {
        let status = self.status.as_mut()?;
        status.phase = match phase {
            Phase::Calling => TransferPhase::Calling,
            Phase::Failed => TransferPhase::Failed,
            Phase::Transferred => TransferPhase::Transferred,
            Phase::Unknown => TransferPhase::Unknown,
            _ => return None,
        };
        voice.transfer_status(Some(status.clone()));
        if !self.pending() {
            self.posts.abort_all();
        }
        match phase {
            Phase::Transferred => Some(Over::by_app("transferred")),
            Phase::Unknown => Some(Over::by_app("transfer_unknown")),
            _ => None,
        }
    }

    pub(super) async fn wait(&mut self, voice: &VoiceController) -> Option<Over> {
        let deadline = self.start + Duration::from_millis(self.model.deadline_ms()?);
        let result = tokio::select! {
            push = self.pushes.recv() => {
                let Ok((at, envelope)) = push else { return None };
                return self.consume(voice, at, &envelope);
            }
            Some(result) = self.posts.join_next(), if !self.posts.is_empty() => {
                let Ok((id, ok)) = result else { return None };
                if ok { return None; }
                self.model.refused(&id)
            }
            () = tokio::time::sleep_until(deadline) => self.model.expire(self.start.elapsed().as_millis() as u64),
        };
        self.apply(voice, result?)
    }

    fn consume(&mut self, voice: &VoiceController, at: Instant, envelope: &Value) -> Option<Over> {
        let now = at.saturating_duration_since(self.start).as_millis() as u64;
        if let Some(over) = super::peer_end(at, envelope, &self.endpoint, &self.conversation, &self.answered_at) {
            return Some(self.ended(voice, over, now));
        }
        let phase = self.model.push(envelope, now)?;
        self.apply(voice, phase)
    }

    fn ended(&mut self, voice: &VoiceController, over: Over, now: u64) -> Over {
        let phase = self.model.expire(now).or_else(|| self.model.peer_ended());
        phase.and_then(|phase| self.apply(voice, phase)).unwrap_or(over)
    }

    pub(super) fn finish(&mut self, voice: &VoiceController, mut over: Over) -> Over {
        self.posts.abort_all();
        if self.pending() && (over.codes.is_some() || over.reason.as_deref() == Some("remote_ended")) {
            // The independent hang-up listener can win the select with acceptance still queued.
            while self.pending()
                && let Ok((at, envelope)) = self.pushes.try_recv()
            {
                if let Some(done) = self.consume(voice, at, &envelope) {
                    over = done;
                    break;
                }
            }
            if self.pending() {
                over = self.ended(voice, over, self.start.elapsed().as_millis() as u64);
            }
        }
        if !matches!(self.model.phase(), Phase::Transferred | Phase::Unknown) {
            voice.transfer_status(None);
        }
        over
    }
}
