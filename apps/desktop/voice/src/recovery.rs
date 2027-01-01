//! When a call whose media is cut restarts its connection, and when it is
//! given up: a restart's answer comes through the app's signalling, so none is
//! made while that is down.
use std::time::Duration;

use tokio::time::Instant;

const CUT_DIRECT: Duration = Duration::from_secs(5);
const CUT_SERVER: Duration = Duration::from_secs(10);
/// How long a restart has to bring the media back before the next one.
const RENEWING: Duration = Duration::from_secs(20);
/// How long the answer to a restart made before the signalling dropped may
/// still come once it is back.
const LATE_ANSWER: Duration = Duration::from_secs(3);
/// How soon a restart that could not be asked for goes out again.
const REFUSED: Duration = Duration::from_secs(3);
/// How long the media may stay cut, from the cut and from the signalling's return.
const GIVEN_UP: Duration = Duration::from_secs(70);
const GIVEN_UP_BACK: Duration = Duration::from_secs(30);
const GIVEN_UP_AT_LAST: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Wait,
    Restart,
    GiveUp,
}

#[derive(Debug, Default)]
pub struct Recovery {
    cut: Option<Instant>,
    /// When the next restart is due, none running.
    due: Option<Instant>,
    renewing: Option<Instant>,
    unsignalled: bool,
    signalled_again: Option<Instant>,
}

impl Recovery {
    pub fn cut(&mut self, now: Instant, through_server: bool) {
        self.cut.get_or_insert(now);
        if self.renewing.is_none() && self.due.is_none() {
            self.due = Some(now + if through_server { CUT_SERVER } else { CUT_DIRECT });
        }
    }

    pub fn failed(&mut self, now: Instant) {
        self.cut.get_or_insert(now);
        if self.renewing.is_none() {
            self.due = Some(self.due.map_or(now, |due| due.min(now)));
        }
    }

    pub fn recovered(&mut self) {
        (self.cut, self.due, self.renewing) = (None, None, None);
    }

    /// A restart went out, or the other side moved the call to a new connection.
    pub fn renewing(&mut self, now: Instant) {
        self.cut.get_or_insert(now);
        (self.due, self.renewing) = (None, Some(now));
    }

    /// The restart running was set aside for the other side's offer, or is
    /// asked for anew; false when none was.
    pub fn again(&mut self, now: Instant) -> bool {
        let renewing = self.renewing.take().is_some();
        if renewing {
            self.due = Some(now);
        }
        renewing
    }

    pub fn refused(&mut self, now: Instant) {
        if self.again(now) {
            self.due = Some(now + REFUSED);
        }
    }

    pub fn signalling(&mut self, up: bool, now: Instant) {
        if up != self.unsignalled {
            return;
        }
        self.unsignalled = !up;
        if !up {
            return;
        }
        self.signalled_again = Some(now);
        if self.again(now) {
            self.due = Some(now + LATE_ANSWER);
        }
    }

    pub fn next(&self, now: Instant) -> Next {
        if self.ends().is_some_and(|end| now >= end) {
            return Next::GiveUp;
        }
        let stuck = self.renewing.is_some_and(|at| now >= at + RENEWING);
        if !self.unsignalled && (stuck || self.due.is_some_and(|due| now >= due)) { Next::Restart } else { Next::Wait }
    }

    fn ends(&self) -> Option<Instant> {
        let cut = self.cut?;
        let at_last = cut + GIVEN_UP_AT_LAST;
        if self.unsignalled {
            return Some(at_last);
        }
        let back = self.signalled_again.map_or(cut, |back| back + GIVEN_UP_BACK);
        Some(back.max(cut + GIVEN_UP).min(at_last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a call does over two minutes, the media and the signalling doing
    /// as `events` say at each second: when it restarts, and when it gives up.
    fn replay(mut recovery: Recovery, events: &[(u64, fn(&mut Recovery, Instant))]) -> (Vec<u64>, Option<u64>) {
        let start = Instant::now();
        let mut restarts = Vec::new();
        for second in 0..200 {
            let now = start + Duration::from_secs(second);
            for (_, event) in events.iter().filter(|(at, _)| *at == second) {
                event(&mut recovery, now);
            }
            match recovery.next(now) {
                Next::Wait => {}
                Next::Restart => {
                    restarts.push(second);
                    recovery.renewing(now);
                }
                Next::GiveUp => return (restarts, Some(second)),
            }
        }
        (restarts, None)
    }

    fn cut(recovery: &mut Recovery, now: Instant) {
        recovery.cut(now, false);
    }

    fn down(recovery: &mut Recovery, now: Instant) {
        recovery.signalling(false, now);
    }

    fn up(recovery: &mut Recovery, now: Instant) {
        recovery.signalling(true, now);
    }

    fn back(recovery: &mut Recovery, _: Instant) {
        recovery.recovered();
    }

    #[test]
    fn no_restart_is_spent_while_nobody_can_answer_it() {
        let (restarts, over) = replay(Recovery::default(), &[(0, cut), (1, down), (70, up), (78, back)]);
        assert_eq!((restarts, over), (vec![70], None));
    }

    #[test]
    fn a_call_nobody_can_signal_anymore_ends_after_two_minutes() {
        let (restarts, over) = replay(Recovery::default(), &[(0, cut), (1, down)]);
        assert_eq!((restarts, over), (vec![], Some(120)));
    }

    #[test]
    fn a_call_gets_half_a_minute_once_it_can_be_signalled_again() {
        assert_eq!(replay(Recovery::default(), &[(0, cut), (1, down), (60, up)]), (vec![60, 80], Some(90)));
        assert_eq!(replay(Recovery::default(), &[(0, cut), (1, down), (110, up)]), (vec![110], Some(120)));
    }

    #[test]
    fn a_cut_restarts_every_twenty_seconds_then_ends_the_call() {
        assert_eq!(replay(Recovery::default(), &[(0, cut)]), (vec![5, 25, 45, 65], Some(70)));
        let hosted = |recovery: &mut Recovery, now: Instant| recovery.cut(now, true);
        assert_eq!(replay(Recovery::default(), &[(0, hosted)]), (vec![10, 30, 50], Some(70)));
    }

    #[test]
    fn a_failed_connection_restarts_at_once() {
        let failed = |recovery: &mut Recovery, now: Instant| recovery.failed(now);
        assert_eq!(replay(Recovery::default(), &[(0, cut), (2, failed), (3, failed), (4, back)]), (vec![2], None));
    }

    #[test]
    fn a_restart_teams_did_not_take_goes_out_again_in_seconds() {
        let refused = |recovery: &mut Recovery, now: Instant| recovery.refused(now);
        assert_eq!(replay(Recovery::default(), &[(0, cut), (6, refused), (12, back)]), (vec![5, 9], None));
    }

    #[test]
    fn a_restart_crossing_the_other_sides_offer_goes_out_again() {
        let crossed = |recovery: &mut Recovery, now: Instant| assert!(recovery.again(now));
        assert_eq!(replay(Recovery::default(), &[(0, cut), (6, crossed), (8, back)]), (vec![5, 6], None));
    }

    #[test]
    fn a_new_connection_that_never_comes_up_ends_the_call() {
        let moved = |recovery: &mut Recovery, now: Instant| recovery.renewing(now);
        assert_eq!(replay(Recovery::default(), &[(0, moved)]), (vec![20, 40, 60], Some(70)));
    }

    #[test]
    fn a_refused_change_of_a_running_call_restarts_nothing() {
        let refused = |recovery: &mut Recovery, now: Instant| recovery.refused(now);
        assert_eq!(replay(Recovery::default(), &[(0, refused), (1, down), (2, up)]), (vec![], None));
    }

    #[test]
    fn a_restarts_late_answer_is_waited_for_once_signalling_is_back() {
        assert_eq!(replay(Recovery::default(), &[(0, cut), (6, down), (8, up), (10, back)]), (vec![5], None));
        assert_eq!(replay(Recovery::default(), &[(0, cut), (6, down), (8, up), (12, back)]), (vec![5, 11], None));
    }
}
