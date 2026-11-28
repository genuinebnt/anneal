//! The simulation: several writers whose load and commit steps are interleaved by a seeded generator, so stale reads
//! and conflicts really happen, plus a flaky reactor and relay. `verify` then checks every invariant of the run.

use std::collections::BTreeSet;

use crate::domain::{Account, Command, Event};
use crate::ledger::{CmdError, Ledger, Outcome, is_conflict};
use crate::outbox::{Consumer, Outbox, publishable};
use crate::projections::ReadModels;
use crate::reactor::Reactor;
use crate::store::EventStore;
use crate::stored::{Stored, decode, fold};
use crate::util::{Rng, fnv};

pub(crate) fn acct(i: u64) -> String {
    format!("acct-{i}")
}

struct Job {
    stream: String,
    id: u64,
    cmd: Command,
    loaded: Option<Account>,
}

#[derive(Default, Debug)]
pub(crate) struct Stats {
    pub(crate) applied: u64,
    pub(crate) rejected: u64,
    pub(crate) conflicts: u64,
    duplicates: u64,
}

pub(crate) struct Sim<S: EventStore> {
    pub(crate) ledger: Ledger<S>,
    rng: Rng,
    accounts: u64,
    writers: Vec<(u64, Option<Job>)>, // (sequence counter, in-flight job)
    pub(crate) rm: ReadModels,
    pub(crate) reactor: Reactor,
    pub(crate) outbox: Outbox,
    pub(crate) consumer: Consumer,
    pub(crate) stats: Stats,
}

impl<S: EventStore> Sim<S> {
    pub(crate) fn new(store: S, seed: u64, writers: usize, accounts: u64) -> Self {
        let mut ledger = Ledger::new(store, 8);
        for i in 0..accounts {
            ledger
                .execute(&acct(i), (1 << 40) | i, &Command::Open)
                .unwrap();
            ledger
                .execute(&acct(i), (1 << 41) | i, &Command::Deposit { amount: 500 })
                .unwrap();
        }
        Sim {
            ledger,
            rng: Rng::new(seed),
            accounts,
            writers: (0..writers).map(|_| (0, None)).collect(),
            rm: ReadModels::default(),
            reactor: Reactor::with_crash_pct(10),
            outbox: Outbox::default(),
            consumer: Consumer::default(),
            stats: Stats::default(),
        }
    }

    fn gen_job(&mut self, w: usize) -> Job {
        self.writers[w].0 += 1;
        let id = ((w as u64 + 1) << 32) | self.writers[w].0;
        let from = self.rng.below(self.accounts);
        let stream = acct(from);
        let amount = 1 + self.rng.below(200) as i64;
        let cmd = match self.rng.below(100) {
            0..35 => Command::Deposit { amount },
            35..55 => Command::Withdraw {
                amount,
                reason: ["rent", "food", "fun"][self.rng.below(3) as usize].into(),
            },
            55..85 => {
                let to = acct((from + 1 + self.rng.below(self.accounts - 1)) % self.accounts);
                Command::TransferOut {
                    transfer: id,
                    to,
                    amount,
                }
            }
            _ => Command::Reverse {
                target: 1 + self.rng.below(self.ledger.store.version(&stream) + 1),
            },
        };
        Job {
            stream,
            id,
            cmd,
            loaded: None,
        }
    }

    /// one scheduler tick: advance ONE writer by ONE step (load, or commit), then maybe run background machinery
    fn step(&mut self, generate: bool) {
        self.ledger.now += self.rng.below(3000);
        let w = self.rng.below(self.writers.len() as u64) as usize;
        let job = match self.writers[w].1.take() {
            Some(j) => Some(j),
            None if generate => Some(self.gen_job(w)),
            None => None,
        };
        if let Some(job) = job {
            self.writers[w].1 = self.advance(job);
        }
        if self.rng.chance(30) {
            self.reactor
                .tick(&mut self.ledger, &mut self.rng)
                .expect("the store works");
        }
        if self.rng.chance(25) {
            self.rm.catch_up(&self.ledger.store);
        }
        if self.rng.chance(30) {
            self.outbox.scan(&self.ledger.store);
            self.outbox.pump(&mut self.consumer, &mut self.rng);
        }
    }

    /// returns the job if it must continue (after loading, or after a conflict), None when finished
    fn advance(&mut self, mut job: Job) -> Option<Job> {
        let Some(acc) = job.loaded.take() else {
            job.loaded = Some(self.ledger.load(&job.stream)); // may be stale by the time we commit
            return Some(job);
        };
        match self.ledger.try_commit(&job.stream, &acc, job.id, &job.cmd) {
            Ok(Outcome::Applied(_)) => self.stats.applied += 1,
            Ok(Outcome::Duplicate) => self.stats.duplicates += 1,
            Err(CmdError::Domain(_)) => self.stats.rejected += 1,
            Err(e) if is_conflict(&e) => {
                self.stats.conflicts += 1;
                return Some(job); // retry from a fresh load, SAME command id
            }
            Err(e) => panic!("{e}"),
        }
        None
    }

    pub(crate) fn run(&mut self, steps: usize) {
        for i in 0..steps {
            self.step(true);
            if i % 700 == 699 {
                check_money(&self.ledger.store, false);
                // a lagging read model is still exactly the log up to its checkpoint
                let then = ReadModels::as_of(&self.ledger.store, self.rm.next_pos);
                assert_eq!(self.rm, then);
            }
        }
    }

    /// finish in-flight commands, drain the reactor and outbox, catch the projections up
    pub(crate) fn quiesce(&mut self) {
        while self.writers.iter().any(|w| w.1.is_some()) {
            self.step(false);
        }
        self.reactor.crash_pct = 0;
        self.reactor
            .tick(&mut self.ledger, &mut self.rng)
            .expect("the store works");
        self.rm.catch_up(&self.ledger.store);
        while {
            self.outbox.scan(&self.ledger.store);
            !self.outbox.pending.is_empty()
        } {
            self.outbox.pump(&mut self.consumer, &mut self.rng);
        }
    }
}

/// external net = money that entered/left the bank; in flight = out - in. Conservation: sum(balances) + in_flight == net
pub(crate) fn totals<S: EventStore>(store: &S) -> (i128, i128, i128) {
    let (mut net, mut outs, mut ins) = (0i128, 0i128, 0i128);
    let wide = i128::from;
    for s in store.read_all(0) {
        match decode(s) {
            Event::Deposited { amount } => net += wide(amount),
            Event::Withdrawn { amount, .. } => net -= wide(amount),
            Event::Reversed { delta, .. } => net += wide(delta),
            Event::TransferredOut { amount, .. } => outs += wide(amount),
            Event::TransferredIn { amount, .. } => ins += wide(amount),
            Event::Opened => {}
        }
    }
    (net, outs, ins)
}

pub(crate) fn check_money<S: EventStore>(store: &S, drained: bool) {
    let (net, outs, ins) = totals(store);
    let sum: i128 = store
        .streams()
        .iter()
        .map(|s| {
            store
                .read_stream(s, 0)
                .iter()
                .fold(Account::default(), fold)
                .balance as i128
        })
        .sum();
    assert_eq!(
        sum + outs - ins,
        net,
        "money conservation (balances + in flight == external net)"
    );
    assert!(outs >= ins, "cannot receive more than was sent");
    if drained {
        assert_eq!(outs, ins, "after draining the reactor nothing is in flight");
    }
}

/// every structural invariant of the finished run
pub(crate) fn verify<S: EventStore>(sim: &mut Sim<S>) {
    let all = sim.ledger.store.read_all(0).to_vec();
    for (i, s) in all.iter().enumerate() {
        assert_eq!(s.pos, i as u64, "global positions are gapless");
    }
    for stream in sim.ledger.store.streams() {
        let evs = sim.ledger.store.read_stream(&stream, 0);
        let mut acc = Account::default();
        for (i, s) in evs.iter().enumerate() {
            assert_eq!(s.version, i as u64 + 1, "stream versions are gapless");
            acc = fold(acc, s);
            assert!(
                acc.balance >= 0,
                "{stream}: negative balance at version {}",
                s.version
            );
        }
        assert_eq!(
            sim.ledger.load(&stream),
            sim.ledger.load_full(&stream),
            "snapshot + tail == full replay"
        );
        assert_eq!(
            sim.ledger.load_full(&stream),
            acc,
            "replay is deterministic"
        );
    }
    // incremental projections == rebuilt from scratch == the aggregates
    let rebuilt = ReadModels::rebuild(&sim.ledger.store);
    assert_eq!(
        sim.rm, rebuilt,
        "incrementally maintained read models == rebuilt"
    );
    for (stream, bal) in &rebuilt.balances {
        assert_eq!(
            *bal,
            sim.ledger.load_full(stream).balance,
            "balances projection == aggregate"
        );
    }
    check_money(&sim.ledger.store, true);
    // outbox: every publishable event was applied by the consumer exactly once, despite duplicate deliveries
    let want: BTreeSet<u64> = all
        .iter()
        .filter(|s| publishable(s))
        .map(|s| s.pos)
        .collect();
    let got: BTreeSet<u64> = sim.consumer.seen.iter().copied().collect();
    assert_eq!(want, got, "every outbox event delivered");
    assert_eq!(
        sim.consumer.applied.len(),
        want.len(),
        "consumer applied each event exactly once"
    );
    assert!(sim.consumer.received >= sim.consumer.applied.len() as u64);
}

pub(crate) fn fingerprint(log: &[Stored]) -> u64 {
    log.iter().fold(0xcbf2_9ce4_8422_2325, |h, s| {
        fnv(&serde_json::to_vec(s).unwrap(), h)
    })
}
