use super::{Caller, LegLinks, calling_url, https_link};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Live,
    Preparing,
    Holding,
    Held,
    Resuming,
    HoldFailed,
    ResumeFailed,
    Ended,
}

pub struct Request {
    pub id: u64,
    pub url: String,
    pub body: Value,
}

#[derive(Default)]
pub struct LocalHold {
    phase: Phase,
    id: u64,
    resume: Option<String>,
    queued: bool,
}

impl LocalHold {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn silent(&self) -> bool {
        self.phase != Phase::Live
    }

    pub fn can_hold(&self, connected_pair: bool, leg: &LegLinks) -> bool {
        connected_pair && leg.hold.is_some() && matches!(self.phase, Phase::Live | Phase::HoldFailed)
    }

    pub fn begin(&mut self, connected_pair: bool, leg: &LegLinks) -> Option<u64> {
        if !self.can_hold(connected_pair, leg) {
            return None;
        }
        self.id += 1;
        self.phase = Phase::Preparing;
        Some(self.id)
    }

    /// The media gate has closed and the share has stopped. Use the leg current at that point.
    pub fn prepared(&mut self, id: u64, connected_pair: bool, caller: &Caller<'_>, leg: &LegLinks) -> Option<Request> {
        if self.phase != Phase::Preparing || self.id != id {
            return None;
        }
        let Some(url) = leg.hold.clone().filter(|_| connected_pair) else {
            self.phase = Phase::HoldFailed;
            self.queued = false;
            return None;
        };
        self.phase = Phase::Holding;
        let body = json!({"hold": {"holdType": "musicOnHold", "links": {
            "holdCompletion": caller.callback("call/holdCompletion/")
        }}});
        Some(Request { id, url, body })
    }

    pub fn resume(&mut self, caller: &Caller<'_>) -> Option<Request> {
        match self.phase {
            Phase::Preparing | Phase::Holding => {
                self.queued = true;
                None
            }
            Phase::Held | Phase::ResumeFailed => {
                let url = self.resume.clone()?;
                self.id += 1;
                self.phase = Phase::Resuming;
                let body =
                    json!({"resume": {"links": {"resumeCompletion": caller.callback("call/resumeCompletion/")}}});
                Some(Request { id: self.id, url, body })
            }
            _ => None,
        }
    }

    /// Only the POST reply advances the call. A completion push can arrive well into a later hold.
    pub fn reply(&mut self, id: u64, result: Result<&Value, u16>, caller: &Caller<'_>) -> Option<Request> {
        if id != self.id || !matches!(self.phase, Phase::Holding | Phase::Resuming) {
            return None;
        }
        if matches!(result, Err(404 | 410)) {
            self.end();
        } else if self.phase == Phase::Holding {
            let queued = std::mem::take(&mut self.queued);
            self.resume = result
                .ok()
                .and_then(|doc| https_link(doc, "/holdResponse/links/resume"))
                .filter(|url| calling_url(url).is_some());
            self.phase = if self.resume.is_some() { Phase::Held } else { Phase::HoldFailed };
            if queued && self.phase == Phase::Held {
                return self.resume(caller);
            }
        } else if result.is_ok() {
            self.phase = Phase::Live;
            self.resume = None;
        } else {
            self.phase = Phase::ResumeFailed;
        }
        None
    }

    pub fn back_to_call(&mut self) {
        if self.phase == Phase::HoldFailed {
            self.phase = Phase::Live;
        }
    }

    pub fn end(&mut self) {
        self.phase = Phase::Ended;
        self.resume = None;
        self.queued = false;
    }
}
