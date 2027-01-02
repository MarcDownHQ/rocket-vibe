use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{Identity, LegLinks, Over, ShareEnd, TeamsSync, VoiceController};
use crate::teams::calling::hold::{LocalHold, Phase, Request};
use crate::voice::{CallHold, HoldAction, HoldPhase};

const STOP_LIMIT: Duration = Duration::from_secs(2);
const PEER_GRACE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Context {
    pub(super) link: Option<String>,
    pub(super) stops: u64,
    pub(super) transfer: Option<String>,
    pub(super) peer: Option<String>,
}

impl Context {
    pub(super) fn leg(&self) -> LegLinks {
        LegLinks { hold: self.link.clone(), transfer: self.transfer.clone(), ..LegLinks::default() }
    }
}

struct Session {
    model: LocalHold,
    replaced: bool,
    since: Option<std::time::Instant>,
    share_ended: bool,
    grace: Option<Instant>,
}

impl Session {
    fn show(&self, voice: &VoiceController, phase: HoldPhase, can_hold: bool) -> bool {
        let silent = phase != HoldPhase::Live;
        let status = (silent || can_hold).then_some(CallHold {
            phase,
            since: self.since,
            share_ended: self.share_ended,
            can_hold,
        });
        voice.hold_status(status, silent || self.grace.is_some())
    }

    async fn restore(&mut self, voice: &VoiceController) -> Result<(), Over> {
        self.show(voice, HoldPhase::Resuming, false);
        voice.set_call_held(false).await.map_err(|_| Over::FAILED)?;
        self.replaced = false;
        self.since = None;
        self.share_ended = false;
        self.grace = Some(Instant::now() + PEER_GRACE);
        Ok(())
    }

    async fn begin(
        &mut self,
        voice: &VoiceController,
        teams: &TeamsSync,
        identity: &mut Identity,
        context: &mut watch::Receiver<Context>,
        transfer: &mut super::transfer::Session,
    ) -> Result<Option<Request>, Over> {
        let Some(id) = self.model.begin(true, &context.borrow().leg()) else { return Ok(None) };
        transfer.refresh(voice, HoldPhase::Holding, &context.borrow());
        self.prepare(voice, context).await?;
        Ok(self.model.prepared(id, true, &caller(teams, identity), &context.borrow().leg()))
    }

    async fn prepare(&mut self, voice: &VoiceController, context: &mut watch::Receiver<Context>) -> Result<(), Over> {
        let deadline = Instant::now() + STOP_LIMIT;
        let stops = context.borrow().stops;
        let sharing = voice.snapshot().sharing;
        self.share_ended |= sharing;
        self.grace = None;
        self.show(voice, HoldPhase::Holding, false);
        voice.set_call_held(true).await.map_err(|_| Over::FAILED)?;
        if sharing {
            let _ = tokio::time::timeout_at(deadline, context.wait_for(|now| now.stops != stops)).await;
        }
        Ok(())
    }
}

type Posts = tokio::task::JoinSet<(u64, Result<Value, u16>)>;

pub(super) fn caller<'a>(teams: &TeamsSync, identity: &'a mut Identity) -> super::calling::Caller<'a> {
    if let Some(route) = teams.call_route() {
        identity.route = route;
    }
    identity.caller()
}

fn post(teams: &Arc<TeamsSync>, identity: &Identity, request: Request, posts: &mut Posts) {
    let teams = teams.clone();
    let chain = identity.chain.clone();
    posts.spawn(async move {
        let result = teams.service.calling_post(&request.url, &chain, &request.body).await;
        (request.id, result.map_err(|error| error.status))
    });
}

// A share stop can need an answer from the offer loop. Neither loop may wait on the other for media silence.
pub(super) async fn drive(
    voice: &VoiceController,
    teams: &Arc<TeamsSync>,
    mut identity: Identity,
    mut context: watch::Receiver<Context>,
    transfer: &mut super::transfer::Session,
) -> Over {
    let mut presses = voice.hold_actions();
    let mut transfers = voice.transfer_actions();
    let mut posts = Posts::new();
    let mut session = Session {
        model: LocalHold::default(),
        replaced: voice.snapshot().local_hold,
        since: None,
        share_ended: false,
        grace: None,
    };
    if session.replaced && voice.set_call_held(true).await.is_err() {
        return Over::FAILED;
    }
    loop {
        let leg = context.borrow_and_update().leg();
        let phase = match session.model.phase() {
            Phase::Live if session.replaced => HoldPhase::Replaced,
            Phase::Live => HoldPhase::Live,
            Phase::Preparing | Phase::Holding => HoldPhase::Holding,
            Phase::Held => HoldPhase::Held,
            Phase::Resuming => HoldPhase::Resuming,
            Phase::HoldFailed => HoldPhase::HoldFailed,
            Phase::ResumeFailed => HoldPhase::ResumeFailed,
            Phase::Ended => return Over::REMOTE,
        };
        let can_hold = session.model.can_hold(!session.replaced, &leg);
        transfer.refresh(voice, phase, &context.borrow());
        if session.show(voice, phase, can_hold) {
            voice.end_share(ShareEnd::Held).await;
        }
        let request = tokio::select! {
            _ = context.changed() => continue,
            () = tokio::time::sleep_until(session.grace.unwrap_or_else(Instant::now)), if session.grace.is_some() => {
                session.grace = None;
                continue;
            }
            result = transfer.wait(voice), if transfer.pending() => {
                if let Some(over) = result { return over; }
                continue;
            }
            Ok(action) = transfers.recv() => {
                if transfer.pending() || session.replaced || voice.snapshot().ended.is_some() {
                    continue;
                }
                if !transfer.act(action, &context.borrow(), &session.model, teams, &mut identity) {
                    continue;
                }
                match session.begin(voice, teams, &mut identity, &mut context, transfer).await {
                    Ok(request) => request,
                    Err(over) => return over,
                }
            }
            action = presses.recv() => {
                if transfer.pending() { continue; }
                match action {
                    Ok(HoldAction::Hold) if !session.replaced => {
                        match session.begin(voice, teams, &mut identity, &mut context, transfer).await {
                            Ok(request) => request,
                            Err(over) => return over,
                        }
                    }
                    Ok(HoldAction::Resume) => {
                        session.model.resume(&caller(teams, &mut identity))
                    }
                    Ok(HoldAction::Back) if session.replaced || phase == HoldPhase::HoldFailed => {
                        session.model.back_to_call();
                        if let Err(over) = session.restore(voice).await {
                            return over;
                        }
                        continue;
                    }
                    _ => continue,
                }
            }
            Some(answer) = posts.join_next(), if !posts.is_empty() => {
                let Ok((id, result)) = answer else { return Over::FAILED };
                let next = session.model.reply(id, result.as_ref().map_err(|status| *status), &caller(teams, &mut identity));
                match session.model.phase() {
                    Phase::Live => {
                        if let Err(over) = session.restore(voice).await {
                            return over;
                        }
                    }
                    Phase::Held | Phase::Resuming => session.since = Some(std::time::Instant::now()),
                    _ => {}
                }
                next
            }
        };
        if let Some(request) = request {
            post(teams, &identity, request, &mut posts);
        }
    }
}
