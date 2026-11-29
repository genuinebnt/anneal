//! The driver: pop the next event, dispatch it to the coordinator or a participant, and check atomicity after every
//! event. Then the small readers the checks use: outcome, states, in-doubt time and the forced-write totals.

use crate::log::Dec;
use crate::sim::{Ev, Msg, PState, Sim};

impl Sim {
    pub(crate) fn atomic(&self) -> bool {
        let has = |d: Dec, st: PState| {
            self.ps
                .iter()
                .any(|p| p.state == st || p.log.decision() == Some(d))
        };
        !(has(Dec::Commit, PState::Committed) && has(Dec::Abort, PState::Aborted))
    }

    fn step(&mut self, limit: u64) -> bool {
        let Some(&(t, _)) = self.q.keys().next() else {
            return false;
        };
        if t > limit {
            return false;
        }
        let (_, ev) = self.q.pop_first().unwrap();
        self.now = t;
        match ev {
            Ev::Begin => self.c_begin(),
            Ev::Restart(0) => {
                if !self.c.up {
                    self.c_recover()
                }
            }
            Ev::Restart(p) => {
                if !self.ps[p - 1].up {
                    self.p_recover(p)
                }
            }
            Ev::Timer { node: 0, epoch } => {
                if self.c.up && epoch == self.c.epoch {
                    self.c_on_timer()
                }
            }
            Ev::Timer { node, epoch } => {
                if self.ps[node - 1].up && epoch == self.ps[node - 1].epoch {
                    self.p_on_timer(node)
                }
            }
            Ev::Msg { from, to, m } if self.is_up(to) => self.deliver(from, to, m),
            Ev::Msg { .. } => {}
        }
        assert!(
            self.atomic(),
            "ATOMICITY VIOLATED at {}ms: {:?}",
            self.now,
            self.ps.iter().map(|p| p.state).collect::<Vec<_>>()
        );
        true
    }

    fn deliver(&mut self, from: usize, to: usize, m: Msg) {
        if to == 0 {
            match m {
                Msg::Vote(y) => self.c_on_vote(from, y),
                Msg::Ack => self.c_on_ack(from),
                Msg::Inquiry => self.c_on_inquiry(from),
                _ => {}
            }
            return;
        }
        match m {
            Msg::Prepare => self.p_on_prepare(to),
            Msg::Decide(d) | Msg::InquiryReply(Some(d)) | Msg::PeerReply(Some(d)) => {
                self.p_on_decision(to, d)
            }
            Msg::PeerQuery => self.p_on_peer_query(to, from),
            _ => {}
        }
    }

    pub(crate) fn run(&mut self, limit: u64) {
        while self.step(limit) {}
        self.now = self.now.max(limit);
    }

    /// Run one transaction from t=0.
    pub(crate) fn go(&mut self, limit: u64) {
        self.at(0, Ev::Begin);
        self.run(limit);
    }

    pub(crate) fn in_doubt_ms(&self, p: usize) -> u64 {
        let part = &self.ps[p - 1];
        part.in_doubt + part.doubt_since.map_or(0, |t| self.now - t)
    }

    pub(crate) fn states(&self) -> Vec<PState> {
        self.ps.iter().map(|p| p.state).collect()
    }

    pub(crate) fn outcome(&self) -> &'static str {
        let s = self.states();
        if s.contains(&PState::Prepared) {
            "IN DOUBT"
        } else if s.contains(&PState::Committed) {
            "COMMIT"
        } else {
            "ABORT"
        }
    }

    pub(crate) fn forced_total(&self) -> (u32, u32, u32) {
        let f = self.c.log.forced + self.ps.iter().map(|p| p.log.forced).sum::<u32>();
        let l = self.c.log.lazy + self.ps.iter().map(|p| p.log.lazy).sum::<u32>();
        (f, self.c.log.forced, l)
    }

    /// Nobody is in doubt (a participant that never voted YES holds no locks and needs no outcome).
    pub(crate) fn decided(&self) -> bool {
        self.ps.iter().all(|p| p.state != PState::Prepared) && self.ps.iter().all(|p| p.up)
    }
}

#[cfg(test)]
mod tests {
    use crate::log::Flavour;
    use crate::sim::{PState, Sim};

    #[test]
    fn a_no_vote_aborts_everyone() {
        let mut s = Sim::new(1, Flavour::Basic, [true, false, true]);
        s.go(2000);
        assert_eq!(s.outcome(), "ABORT");
        assert!(s.decided());
    }

    #[test]
    fn a_participant_that_crashes_after_its_yes_restarts_in_doubt_and_learns_commit() {
        let mut s = Sim::new(2, Flavour::Basic, [true; 3]);
        s.plan_named = vec![(2, "YES vote sent")];
        s.go(4000);
        assert_eq!(s.crashes, ["participant 2 @ YES vote sent"]);
        assert_eq!(s.states(), [PState::Committed; 3]);
        assert!(s.in_doubt_ms(2) > 0, "it held its locks while it was down");
    }
}
