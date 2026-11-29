//! A participant: force PREPARED before voting YES (a promise it cannot take back), apply the decision, ask the
//! coordinator and its peers while in doubt, and rebuild its state from its log after a crash.

use crate::log::{Dec, Rec};
use crate::sim::{Msg, PState, Sim};
use crate::{NP, RETRY};

impl Sim {
    fn p_set(&mut self, p: usize, st: PState) {
        let now = self.now;
        let part = &mut self.ps[p - 1];
        match (st, part.doubt_since) {
            (PState::Prepared, None) => part.doubt_since = Some(now),
            (PState::Prepared, Some(_)) => {}
            (_, Some(t)) => {
                part.in_doubt += now - t;
                part.doubt_since = None;
            }
            (_, None) => {}
        }
        part.state = st;
    }

    pub(crate) fn p_on_prepare(&mut self, p: usize) {
        match self.ps[p - 1].state {
            PState::Prepared => return self.send(p, 0, Msg::Vote(true)),
            PState::Aborted | PState::Committed => return self.send(p, 0, Msg::Vote(false)),
            PState::Idle => {}
        }
        if self.fp(p, "PREPARE received, before logging".into()) {
            return;
        }
        if self.ps[p - 1].can_commit {
            self.ps[p - 1].log.force(Rec::Prepared); // the promise is durable BEFORE the YES leaves
            if self.fp(p, "PREPARED forced, vote not sent".into()) {
                return;
            }
            self.p_set(p, PState::Prepared);
            say!(
                self,
                "participant {p} votes YES and is now IN DOUBT (holds locks)"
            );
            self.send(p, 0, Msg::Vote(true));
            self.ps[p - 1].epoch += 1;
            self.timer(p, RETRY * 2);
            self.fp(p, "YES vote sent".into());
        } else {
            self.ps[p - 1].log.lazy(Rec::Decision(Dec::Abort)); // a NO needs no force: unilateral abort is always safe
            self.p_set(p, PState::Aborted);
            say!(self, "participant {p} votes NO and aborts unilaterally");
            self.send(p, 0, Msg::Vote(false));
        }
    }

    pub(crate) fn p_on_decision(&mut self, p: usize, d: Dec) {
        let st = self.ps[p - 1].state;
        let target = if d == Dec::Commit {
            PState::Committed
        } else {
            PState::Aborted
        };
        if st == PState::Prepared || (st == PState::Idle && d == Dec::Abort) {
            if self.fp(p, format!("{d:?} received, before logging")) {
                return;
            }
            if self.flavour.part_forces(d) {
                self.ps[p - 1].log.force(Rec::Decision(d));
            } else {
                self.ps[p - 1].log.lazy(Rec::Decision(d));
            }
            if self.fp(p, format!("{d:?} logged, ack not sent")) {
                return;
            }
            self.p_set(p, target);
            say!(self, "participant {p} applies {d:?} and releases its locks");
        } else if st != target {
            panic!("ATOMICITY: participant {p} in {st:?} told {d:?}");
        }
        if self.flavour.needs_ack(d) {
            self.send(p, 0, Msg::Ack);
        }
    }

    pub(crate) fn p_on_timer(&mut self, p: usize) {
        if self.ps[p - 1].state != PState::Prepared {
            return;
        }
        self.send(p, 0, Msg::Inquiry);
        if self.coop {
            for q in (1..=NP).filter(|&q| q != p) {
                self.send(p, q, Msg::PeerQuery);
            }
        }
        self.timer(p, RETRY);
    }

    /// Cooperative termination, answering side. A peer that never voted YES may safely abort and say so.
    pub(crate) fn p_on_peer_query(&mut self, p: usize, from: usize) {
        let ans = match self.ps[p - 1].state {
            PState::Committed => Some(Dec::Commit),
            PState::Aborted => Some(Dec::Abort),
            PState::Prepared => None,
            PState::Idle => {
                self.ps[p - 1].log.lazy(Rec::Decision(Dec::Abort));
                self.p_set(p, PState::Aborted);
                Some(Dec::Abort)
            }
        };
        self.send(p, from, Msg::PeerReply(ans));
    }

    pub(crate) fn p_recover(&mut self, p: usize) {
        let part = &mut self.ps[p - 1];
        part.up = true;
        let st = match (part.log.decision(), part.log.recs.contains(&Rec::Prepared)) {
            (Some(Dec::Commit), _) => PState::Committed,
            (Some(Dec::Abort), _) => PState::Aborted,
            (None, true) => PState::Prepared, // voted YES, outcome unknown: IN DOUBT, must ask
            (None, false) => PState::Idle,
        };
        say!(self, "participant {p} restarts from its log: {st:?}");
        self.p_set(p, st);
        if st == PState::Prepared {
            self.ps[p - 1].epoch += 1;
            self.timer(p, RETRY);
        }
    }
}
