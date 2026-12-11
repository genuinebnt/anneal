//! The pipeline: source partitions -> channels -> keyed operator -> sink, with barrier checkpoints and crash recovery.
//!
//! Everything volatile (channel contents, operator state, read positions, the open transaction) is lost in a crash. Everything durable
//! (the input logs, completed checkpoints, the sink's storage) survives. The simulation picks one enabled action at a time at random,
//! which is the network and scheduler timing, and the protocol must be correct for every pick.
use crate::Rng;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// source offsets are committed as records are read; recovery resumes from them, so records read but not processed are lost
    AtMostOnce,
    /// checkpoints restore state and offsets; the sink appends at once, so replayed records are written again
    AtLeastOnce,
    /// like `AtLeastOnce`, but the sink upserts by record id, so a replay overwrites
    Idempotent,
    /// the sink writes into a transaction that is prepared at the checkpoint barrier and committed when the checkpoint completes
    TwoPhase,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub p: usize,
    pub off: usize,
    pub key: u32,
    pub val: i64,
}

pub type RecId = (usize, usize);

/// One output: the running sum of `key` after the record `id` was applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub id: RecId,
    pub key: u32,
    pub sum: i64,
}

#[derive(Clone, Debug)]
enum Item {
    Rec(Record),
    Barrier(u64),
}

#[derive(Clone, Debug)]
enum SinkItem {
    Out(Out),
    Barrier(u64),
}

#[derive(Clone, Debug)]
pub struct Checkpoint {
    pub id: u64,
    pub offsets: Vec<usize>,
    pub state: BTreeMap<u32, i64>,
}

struct InProgress {
    id: u64,
    offsets: Vec<usize>,
    op_state: Option<BTreeMap<u32, i64>>,
    sink_acked: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub mode: Mode,
    /// capacity of each channel between a source reader and the operator
    pub cap: usize,
    /// a checkpoint is started after this many steps since the last one
    pub checkpoint_every: u64,
    /// chance of a crash at each step, in ten-thousandths
    pub crash_per_10k: u64,
    pub max_crashes: u32,
    /// crash exactly at these step numbers (in addition to random ones)
    pub crash_at: Vec<u64>,
    /// observe the sink at random times to count retractions
    pub observe_per_100: u64,
    pub seed: u64,
    /// fault injection for the tests: do not block a channel after its barrier arrives (no alignment)
    pub skip_alignment: bool,
}

impl Config {
    pub fn new(mode: Mode, seed: u64) -> Config {
        Config { mode, cap: 4, checkpoint_every: 25, crash_per_10k: 0, max_crashes: 0, crash_at: vec![], observe_per_100: 10, seed, skip_alignment: false }
    }
}

#[derive(Default)]
struct SinkStore {
    /// what readers see in the append modes, and what has been committed in `TwoPhase`
    log: Vec<Out>,
    /// what readers see in `Idempotent`
    table: BTreeMap<RecId, Out>,
    /// prepared transactions: durable, not yet visible
    prepared: BTreeMap<u64, Vec<Out>>,
}

#[derive(Default)]
struct Volatile {
    pos: Vec<usize>,
    chans: Vec<VecDeque<Item>>,
    blocked: Vec<bool>,
    seen_barrier: Vec<bool>,
    aligning: Option<u64>,
    state: BTreeMap<u32, i64>,
    to_sink: VecDeque<SinkItem>,
    open: Vec<Out>,
    cp: Option<InProgress>,
    notify: Option<u64>,
    since_trigger: u64,
}

pub struct Engine {
    pub cfg: Config,
    input: Vec<Vec<Record>>,
    // durable
    checkpoints: Vec<Checkpoint>,
    committed_offsets: Vec<usize>,
    sink: SinkStore,
    // volatile
    v: Volatile,
    rng: Rng,
    pub steps: u64,
    pub crashes: u32,
    pub replayed_records: u64,
    /// the offsets covered by each completed checkpoint together with a recomputed total, for the consistency test
    pub snapshot_violations: u32,
    /// prepared transactions recovery committed (their checkpoint had completed) and aborted (it had not)
    pub recovery_commits: u32,
    pub recovery_aborts: u32,
    produced_at: BTreeMap<RecId, u64>,
    visible_at: BTreeMap<RecId, u64>,
    /// every value a reader has ever seen for each id
    observed: BTreeMap<RecId, std::collections::BTreeSet<i64>>,
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub visible: Vec<Out>,
    pub crashes: u32,
    pub steps: u64,
    pub replayed_records: u64,
    /// ids whose value a reader saw and that later changed or vanished
    pub retractions: usize,
    /// mean number of steps between an output being produced and a reader being able to see it
    pub mean_visibility_delay: f64,
    pub checkpoints: usize,
    pub snapshot_violations: u32,
    pub recovery_commits: u32,
    pub recovery_aborts: u32,
}

impl Engine {
    pub fn new(cfg: Config, input: Vec<Vec<Record>>) -> Engine {
        let n = input.len();
        let mut e = Engine {
            rng: Rng(cfg.seed ^ 0xDEAD_BEEF),
            cfg,
            input,
            checkpoints: Vec::new(),
            committed_offsets: vec![0; n],
            sink: SinkStore::default(),
            v: Volatile::default(),
            steps: 0,
            crashes: 0,
            replayed_records: 0,
            snapshot_violations: 0,
            recovery_commits: 0,
            recovery_aborts: 0,
            produced_at: BTreeMap::new(),
            visible_at: BTreeMap::new(),
            observed: BTreeMap::new(),
        };
        e.restart();
        e
    }

    /// Build a fresh volatile state from what is durable.
    fn restart(&mut self) {
        let n = self.input.len();
        let last = self.checkpoints.last().cloned();
        self.v = Volatile {
            pos: match (self.cfg.mode, &last) {
                (Mode::AtMostOnce, _) => self.committed_offsets.clone(),
                (_, Some(c)) => c.offsets.clone(),
                (_, None) => vec![0; n],
            },
            chans: vec![VecDeque::new(); n],
            blocked: vec![false; n],
            seen_barrier: vec![false; n],
            state: last.as_ref().map(|c| c.state.clone()).unwrap_or_default(),
            ..Volatile::default()
        };
        if self.cfg.mode == Mode::TwoPhase {
            // transactions prepared by a checkpoint that completed are committed; any other prepared transaction belongs to a checkpoint
            // that never completed, and is aborted
            let done = last.as_ref().map_or(0, |c| c.id);
            let prepared = std::mem::take(&mut self.sink.prepared);
            for (id, outs) in prepared {
                if id <= done {
                    self.recovery_commits += 1;
                    self.make_visible(outs, true);
                } else {
                    self.recovery_aborts += 1;
                }
            }
        }
    }

    fn make_visible(&mut self, outs: Vec<Out>, to_log: bool) {
        for o in outs {
            self.visible_at.entry(o.id).or_insert(self.steps);
            if to_log {
                self.sink.log.push(o);
            }
        }
    }

    fn crash(&mut self) {
        self.crashes += 1;
        let before: usize = self.v.pos.iter().sum();
        self.restart();
        let after: usize = self.v.pos.iter().sum();
        // records that will be read again: those read before the crash and now behind the restored position
        self.replayed_records += before.saturating_sub(after) as u64;
    }

    fn total_input(&self) -> usize {
        self.input.iter().map(|p| p.len()).sum()
    }

    fn drained(&self) -> bool {
        self.v.pos.iter().zip(&self.input).all(|(p, i)| *p == i.len()) && self.v.chans.iter().all(|c| c.is_empty()) && self.v.to_sink.is_empty()
    }

    fn finished(&self) -> bool {
        self.drained()
            && self.v.cp.is_none()
            && self.v.notify.is_none()
            && self.checkpoints.last().is_some_and(|c| c.offsets.iter().zip(&self.input).all(|(o, i)| *o == i.len()))
            && self.sink.prepared.is_empty()
    }

    pub fn visible(&self) -> Vec<Out> {
        match self.cfg.mode {
            Mode::Idempotent => self.sink.table.values().cloned().collect(),
            _ => self.sink.log.clone(),
        }
    }

    pub fn run(mut self) -> Outcome {
        let guard = 200 * self.total_input() as u64 + 100_000;
        while !self.finished() {
            self.steps += 1;
            assert!(self.steps < guard, "the run did not finish: a livelock, or crashes outpace checkpoints");
            if self.cfg.crash_at.contains(&self.steps) || (self.crashes < self.cfg.max_crashes && self.rng.next_u64() % 10_000 < self.cfg.crash_per_10k) {
                self.crash();
                continue;
            }
            if self.rng.next_u64() % 100 < self.cfg.observe_per_100 {
                self.observe();
            }
            self.step();
        }
        let visible = self.visible();
        let final_vals: BTreeMap<RecId, i64> = visible.iter().map(|o| (o.id, o.sum)).collect();
        let retractions = self.observed.iter().filter(|(id, seen)| seen.iter().any(|v| final_vals.get(id) != Some(v))).count();
        let delays: Vec<u64> = self.visible_at.iter().filter_map(|(id, v)| self.produced_at.get(id).map(|p| v.saturating_sub(*p))).collect();
        let mean = if delays.is_empty() { 0.0 } else { delays.iter().sum::<u64>() as f64 / delays.len() as f64 };
        Outcome {
            visible,
            crashes: self.crashes,
            steps: self.steps,
            replayed_records: self.replayed_records,
            retractions,
            mean_visibility_delay: mean,
            checkpoints: self.checkpoints.len(),
            snapshot_violations: self.snapshot_violations,
            recovery_commits: self.recovery_commits,
            recovery_aborts: self.recovery_aborts,
        }
    }

    /// A reader looks at the sink and remembers what it saw.
    fn observe(&mut self) {
        for o in self.visible() {
            self.observed.entry(o.id).or_default().insert(o.sum);
        }
    }

    fn step(&mut self) {
        #[derive(Clone, Copy)]
        enum Act {
            Read(usize),
            Op(usize),
            Sink,
            Trigger,
            Complete,
            Notify,
        }
        let mut acts = Vec::new();
        for p in 0..self.input.len() {
            if self.v.pos[p] < self.input[p].len() && self.v.chans[p].len() < self.cfg.cap {
                acts.push(Act::Read(p));
            }
            if !self.v.blocked[p] && !self.v.chans[p].is_empty() {
                acts.push(Act::Op(p));
            }
        }
        if !self.v.to_sink.is_empty() {
            acts.push(Act::Sink);
        }
        let due = self.v.since_trigger >= self.cfg.checkpoint_every || self.drained();
        if self.v.cp.is_none() && self.v.notify.is_none() && due && !self.finished_covering() {
            acts.push(Act::Trigger);
        }
        if self.v.cp.as_ref().is_some_and(|c| c.op_state.is_some() && c.sink_acked) {
            acts.push(Act::Complete);
        }
        if self.v.notify.is_some() {
            acts.push(Act::Notify);
        }
        self.v.since_trigger += 1;
        if acts.is_empty() {
            return;
        }
        // pick a component first (reader, operator, sink, coordinator), then one of its actions, so that a long queue of reads does not
        // starve the sink: each component gets the same share of steps whatever it has to do
        let kind = |a: &Act| match a {
            Act::Read(_) => 0,
            Act::Op(_) => 1,
            Act::Sink => 2,
            _ => 3,
        };
        let mut kinds: Vec<u8> = acts.iter().map(kind).collect();
        kinds.sort();
        kinds.dedup();
        let k = kinds[self.rng.below(kinds.len())];
        let of_kind: Vec<Act> = acts.into_iter().filter(|a| kind(a) == k).collect();
        match of_kind[self.rng.below(of_kind.len())] {
            Act::Read(p) => self.read(p),
            Act::Op(c) => self.operate(c),
            Act::Sink => self.sink_step(),
            Act::Trigger => self.trigger(),
            Act::Complete => self.complete(),
            Act::Notify => self.notify(),
        }
    }

    /// True when the latest completed checkpoint already covers all input (nothing left worth checkpointing).
    fn finished_covering(&self) -> bool {
        self.checkpoints.last().is_some_and(|c| c.offsets.iter().zip(&self.input).all(|(o, i)| *o == i.len()))
    }

    fn read(&mut self, p: usize) {
        let r = self.input[p][self.v.pos[p]].clone();
        self.v.pos[p] += 1;
        self.v.chans[p].push_back(Item::Rec(r));
        if self.cfg.mode == Mode::AtMostOnce {
            self.committed_offsets[p] = self.v.pos[p];
        }
    }

    fn trigger(&mut self) {
        let id = self.checkpoints.last().map_or(0, |c| c.id) + 1;
        self.v.since_trigger = 0;
        self.v.cp = Some(InProgress { id, offsets: self.v.pos.clone(), op_state: None, sink_acked: false });
        for c in self.v.chans.iter_mut() {
            c.push_back(Item::Barrier(id));
        }
    }

    fn operate(&mut self, c: usize) {
        match self.v.chans[c].pop_front().unwrap() {
            Item::Rec(r) => {
                let s = self.v.state.entry(r.key).or_insert(0);
                *s += r.val;
                let out = Out { id: (r.p, r.off), key: r.key, sum: *s };
                self.produced_at.entry(out.id).or_insert(self.steps);
                self.v.to_sink.push_back(SinkItem::Out(out));
            }
            Item::Barrier(id) => {
                self.v.aligning = Some(id);
                self.v.seen_barrier[c] = true;
                if !self.cfg.skip_alignment {
                    self.v.blocked[c] = true;
                }
                if self.v.seen_barrier.iter().all(|&b| b) {
                    // aligned: every channel has delivered its barrier and nothing after it has been applied
                    let snap = self.v.state.clone();
                    if let Some(cp) = self.v.cp.as_mut() {
                        cp.op_state = Some(snap);
                    }
                    self.v.to_sink.push_back(SinkItem::Barrier(id));
                    self.v.blocked.iter_mut().for_each(|b| *b = false);
                    self.v.seen_barrier.iter_mut().for_each(|b| *b = false);
                    self.v.aligning = None;
                }
            }
        }
    }

    fn sink_step(&mut self) {
        match self.v.to_sink.pop_front().unwrap() {
            SinkItem::Out(o) => match self.cfg.mode {
                Mode::AtMostOnce | Mode::AtLeastOnce => {
                    self.visible_at.entry(o.id).or_insert(self.steps);
                    self.sink.log.push(o);
                }
                Mode::Idempotent => {
                    self.visible_at.entry(o.id).or_insert(self.steps);
                    self.sink.table.insert(o.id, o);
                }
                Mode::TwoPhase => self.v.open.push(o),
            },
            SinkItem::Barrier(id) => {
                if self.cfg.mode == Mode::TwoPhase {
                    // pre-commit: the open transaction becomes durable and prepared, not yet visible
                    let txn = std::mem::take(&mut self.v.open);
                    self.sink.prepared.insert(id, txn);
                }
                if let Some(cp) = self.v.cp.as_mut() {
                    cp.sink_acked = true;
                }
            }
        }
    }

    fn complete(&mut self) {
        let cp = self.v.cp.take().unwrap();
        let state = cp.op_state.unwrap();
        // the snapshot must be exactly the sum of the input before each recorded offset
        let mut want: BTreeMap<u32, i64> = BTreeMap::new();
        for (p, off) in cp.offsets.iter().enumerate() {
            for r in &self.input[p][..*off] {
                *want.entry(r.key).or_insert(0) += r.val;
            }
        }
        if want != state {
            self.snapshot_violations += 1;
        }
        self.checkpoints.push(Checkpoint { id: cp.id, offsets: cp.offsets, state });
        self.v.notify = Some(cp.id);
    }

    fn notify(&mut self) {
        let id = self.v.notify.take().unwrap();
        if self.cfg.mode == Mode::TwoPhase
            && let Some(outs) = self.sink.prepared.remove(&id)
        {
            self.make_visible(outs, true);
        }
    }
}
