//! The coordinator: send PREPARE, collect votes, force the decision (the commit point) before anyone is told, re-send
//! it until acknowledged, answer inquiries, and recover from its log after a crash.

use crate::log::{Dec, Flavour, Rec};
use crate::sim::{CPhase, Msg, Sim};
use crate::{NP, RETRY, VOTE_TIMEOUT};

impl Sim {
    pub(crate) fn c_begin(&mut self) {
        if self.fp(0, "begin transaction".into()) {
            return;
        }
        if self.flavour == Flavour::PresumedCommit {
            self.c.log.force(Rec::Collecting); // so that a crash is distinguishable from "committed and forgotten"
            if self.fp(0, "COLLECTING record forced".into()) {
                return;
            }
        }
        self.c.phase = CPhase::Collecting;
        self.c.epoch += 1;
        for p in 1..=NP {
            self.send(0, p, Msg::Prepare);
            if self.fp(0, format!("PREPARE sent to {p} of {NP}")) {
                return;
            }
        }
        self.timer(0, VOTE_TIMEOUT);
    }

    pub(crate) fn c_on_vote(&mut self, from: usize, yes: bool) {
        if self.c.phase != CPhase::Collecting {
            return;
        }
        self.c.votes.insert(from, yes);
        if !yes {
            self.c_decide(Dec::Abort);
        } else if self.c.votes.len() == NP && self.c.votes.values().all(|&v| v) {
            self.c_decide(Dec::Commit);
        }
    }

    /// The decision becomes durable (the commit point) BEFORE anyone is told.
    fn c_decide(&mut self, d: Dec) {
        if self.fp(0, format!("all votes in, before logging {d:?}")) {
            return;
        }
        // Presumed abort: an abort is not logged at all; a crash simply forgets it and the presumption answers for it.
        if self.flavour.coord_forces(d) {
            self.c.log.force(Rec::Decision(d));
        }
        say!(self, "coordinator decides {d:?}");
        self.c.phase = CPhase::Deciding(d);
        self.c.acked.clear();
        if self.fp(0, format!("{d:?} logged, nothing sent")) {
            return;
        }
        self.c_send_decision(d);
    }

    fn c_targets(&self) -> Vec<usize> {
        (1..=NP)
            .filter(|p| self.c.votes.get(p) != Some(&false))
            .collect()
    }

    fn c_send_decision(&mut self, d: Dec) {
        let targets: Vec<usize> = self
            .c_targets()
            .into_iter()
            .filter(|p| !self.c.acked.contains(p))
            .collect();
        for (k, p) in targets.iter().enumerate() {
            self.send(0, *p, Msg::Decide(d));
            if self.fp(0, format!("{d:?} sent to {} of {}", k + 1, targets.len())) {
                return;
            }
        }
        if self.flavour.needs_ack(d) {
            self.c.epoch += 1;
            self.timer(0, RETRY);
        } else {
            self.c.log.lazy(Rec::End);
            self.c.phase = CPhase::Done; // presumption covers every future inquiry: forget immediately
        }
    }

    pub(crate) fn c_on_ack(&mut self, from: usize) {
        let CPhase::Deciding(_) = self.c.phase else {
            return;
        };
        self.c.acked.insert(from);
        if self.c_targets().iter().all(|p| self.c.acked.contains(p)) {
            if self.fp(0, "all acks in, before END record".into()) {
                return;
            }
            self.c.log.lazy(Rec::End);
            self.c.phase = CPhase::Done;
            say!(
                self,
                "coordinator: all acknowledged, END written, transaction forgotten"
            );
        }
    }

    pub(crate) fn c_on_inquiry(&mut self, from: usize) {
        let answer = match self.c.phase {
            CPhase::Collecting => None, // still undecided: "wait"
            CPhase::Deciding(d) => Some(d),
            CPhase::Done | CPhase::Idle => {
                Some(self.c.log.decision().unwrap_or(self.flavour.presumption()))
            }
        };
        self.send(0, from, Msg::InquiryReply(answer));
    }

    pub(crate) fn c_on_timer(&mut self) {
        match self.c.phase {
            CPhase::Collecting => self.c_decide(Dec::Abort), // a silent participant counts as NO
            CPhase::Deciding(d) => self.c_send_decision(d),
            _ => {}
        }
    }

    /// Recovery rules: logged decision => re-send it; PC collecting record without decision => abort; otherwise nothing.
    pub(crate) fn c_recover(&mut self) {
        self.c.up = true;
        self.c.phase = CPhase::Idle;
        let recs = self.c.log.recs.clone();
        let ended = recs.contains(&Rec::End);
        match (self.c.log.decision(), recs.contains(&Rec::Collecting)) {
            (Some(d), _) if !ended => {
                say!(
                    self,
                    "coordinator restarts: log holds {d:?} without END, re-sends it"
                );
                self.c.phase = CPhase::Deciding(d);
                self.c_send_decision(d);
            }
            (None, true) => {
                say!(
                    self,
                    "coordinator restarts: COLLECTING without decision, aborts"
                );
                self.c_decide(Dec::Abort);
            }
            _ => say!(
                self,
                "coordinator restarts: no undecided transaction in the log (presumption: {:?})",
                self.flavour.presumption()
            ),
        }
    }
}
