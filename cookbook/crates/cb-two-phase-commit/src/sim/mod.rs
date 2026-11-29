//! The simulation: a coordinator and three participants on a deterministic event queue, a lossy and duplicating
//! network, and crash points between every protocol step. This file holds the messages, the nodes' state, the event
//! queue, the network and the crash points. The protocol itself is in `coordinator` and `participant`, and `driver`
//! runs the queue.

use std::collections::{BTreeMap, BTreeSet};

use crate::log::{Dec, Flavour, Log};
use crate::{NP, Rng};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Msg {
    Prepare,
    Vote(bool),
    Decide(Dec),
    Ack,
    Inquiry,
    InquiryReply(Option<Dec>),
    PeerQuery,
    PeerReply(Option<Dec>),
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum CPhase {
    Idle,
    Collecting,
    Deciding(Dec),
    Done,
}
struct Coord {
    up: bool,
    log: Log,
    phase: CPhase,
    votes: BTreeMap<usize, bool>,
    acked: BTreeSet<usize>,
    epoch: u64,
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) enum PState {
    Idle,
    Prepared,
    Committed,
    Aborted,
}
struct Part {
    up: bool,
    log: Log,
    can_commit: bool,
    state: PState,
    epoch: u64,
    doubt_since: Option<u64>,
    in_doubt: u64,
}

pub(crate) enum Ev {
    Msg { from: usize, to: usize, m: Msg },
    Timer { node: usize, epoch: u64 },
    Restart(usize),
    Begin,
}

pub(crate) struct Net {
    pub(crate) drop: u64,
    pub(crate) dup: u64,
}

pub(crate) struct Sim {
    pub(crate) now: u64,
    seq: u64,
    q: BTreeMap<(u64, u64), Ev>,
    rng: Rng,
    pub(crate) net: Net,
    flavour: Flavour,
    pub(crate) coop: bool,
    c: Coord,
    ps: Vec<Part>,
    pass: [usize; NP + 1],
    pub(crate) plan_nth: Vec<(usize, usize)>,
    pub(crate) plan_named: Vec<(usize, &'static str)>,
    pub(crate) restart_after: Option<u64>,
    pub(crate) crashes: Vec<String>,
    pub(crate) sent: u64,
    pub(crate) trace: bool,
}

/// Print a line of the protocol's story when the simulation traces (the blocking demo does).
macro_rules! say {
    ($s:expr, $($a:tt)*) => { if $s.trace { println!("  [{:>5}ms] {}", $s.now, format!($($a)*)); } };
}

// Reading order: the coordinator's side, then the participants', then the driver that dispatches events to both.
// The macro above must come first: the three modules use it.
mod coordinator; // PREPARE, the votes, the commit point, acks, inquiries and recovery
mod driver; // the event loop, the atomicity check after every event, and what the checks read
mod participant; // the vote, the decision, in-doubt timers, cooperative termination and recovery

impl Sim {
    pub(crate) fn new(seed: u64, flavour: Flavour, votes: [bool; NP]) -> Sim {
        let c = Coord {
            up: true,
            log: Log::default(),
            phase: CPhase::Idle,
            votes: BTreeMap::new(),
            acked: BTreeSet::new(),
            epoch: 0,
        };
        let ps = votes
            .iter()
            .map(|&v| Part {
                up: true,
                log: Log::default(),
                can_commit: v,
                state: PState::Idle,
                epoch: 0,
                doubt_since: None,
                in_doubt: 0,
            })
            .collect();
        Sim {
            now: 0,
            seq: 0,
            q: BTreeMap::new(),
            rng: Rng::new(seed),
            net: Net { drop: 0, dup: 0 },
            flavour,
            coop: true,
            c,
            ps,
            pass: [0; NP + 1],
            plan_nth: vec![],
            plan_named: vec![],
            restart_after: Some(300),
            crashes: vec![],
            sent: 0,
            trace: false,
        }
    }

    pub(crate) fn at(&mut self, t: u64, e: Ev) {
        self.seq += 1;
        self.q.insert((t, self.seq), e);
    }

    fn send(&mut self, from: usize, to: usize, m: Msg) {
        self.sent += 1;
        if self.rng.chance(self.net.drop) {
            return;
        }
        for _ in 0..1 + self.rng.chance(self.net.dup) as usize {
            let d = 5 + self.rng.below(15);
            self.at(self.now + d, Ev::Msg { from, to, m });
        }
    }

    fn timer(&mut self, node: usize, after: u64) {
        let epoch = if node == 0 {
            self.c.epoch
        } else {
            self.ps[node - 1].epoch
        };
        self.at(self.now + after, Ev::Timer { node, epoch });
    }

    // ---- crash points: every protocol step passes through `fp`; a crash plan can kill the node exactly there

    fn fp(&mut self, node: usize, name: String) -> bool {
        let nth = self.pass[node];
        self.pass[node] += 1;
        let named = self
            .plan_named
            .iter()
            .position(|&(n, p)| n == node && name.starts_with(p));
        let hit = named.is_some() || self.plan_nth.contains(&(node, nth));
        if let Some(i) = named {
            self.plan_named.remove(i);
        }
        if hit {
            self.crash(node, name);
        }
        hit
    }

    fn crash(&mut self, node: usize, why: String) {
        say!(self, "*** node {node} CRASHES at: {why}");
        self.crashes.push(format!(
            "{} @ {why}",
            if node == 0 {
                "coordinator".to_string()
            } else {
                format!("participant {node}")
            }
        ));
        if node == 0 {
            self.c.up = false;
            self.c.epoch += 1;
            self.c.votes.clear();
            self.c.acked.clear();
        } else {
            let p = &mut self.ps[node - 1];
            p.up = false;
            p.epoch += 1;
            p.state = PState::Idle; // volatile state is lost; recovery rebuilds it from the log (doubt_since survives: locks are logged)
        }
        if let Some(d) = self.restart_after {
            self.at(self.now + d, Ev::Restart(node));
        }
    }

    fn is_up(&self, node: usize) -> bool {
        if node == 0 {
            self.c.up
        } else {
            self.ps[node - 1].up
        }
    }
}
