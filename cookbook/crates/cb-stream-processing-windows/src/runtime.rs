//! The runtime: a deterministic simulator of sources, bounded channels and parallel operators. A seeded scheduler
//! picks one small step at a time. It runs aligned checkpoint barriers, two-phase commit to the sink, crashes and
//! recovery, and the two broken protocols (`Mode`) the mutation check must catch.

use std::collections::VecDeque;

use crate::model::{Msg, Operator, Out, Rec};
use crate::sink::Sink;

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 8) % n
    }
    pub(crate) fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    ExactlyOnce,
    NoAlignment,   // mutation: barriers do not block their channel
    ImmediateSink, // mutation: output is applied as soon as it is produced
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub(crate) ops: usize,
    pub(crate) bound: i64, // watermark out-of-orderness bound B
    pub(crate) capacity: usize,
    pub(crate) mode: Mode,
    pub(crate) checkpoint_every: u64, // 1 in n scheduler steps starts a checkpoint (if none is in flight)
    pub(crate) crash_every: u64,      // 1 in n scheduler steps crashes (0 = never)
    pub(crate) max_crashes: u32,
    pub(crate) op_speed: u64, // operator scheduling weight (sources have weight 4): small = slow consumers
}
#[derive(Clone)]
struct SourceState {
    offset: usize,
    max_ts: i64,
    end_sent: bool,
}
#[derive(Clone)]
pub(crate) struct OpSlot<O> {
    pub(crate) op: O,
    input_wm: Vec<i64>,
    pending: Vec<Out>,     // the open transaction
    barrier_in: Vec<bool>, // which inputs delivered the current barrier
    trace: usize,          // length of the consumption trace (so a restore can cut it back)
}
/// What survives a crash: the last COMPLETE checkpoint and its pre-committed output.
#[derive(Clone)]
struct Checkpoint<O> {
    id: u64,
    sources: Vec<SourceState>,
    ops: Vec<OpSlot<O>>,
    precommitted: Vec<Out>,
    final_one: bool, // taken after all input had been consumed
}
struct InFlight<O> {
    id: u64,
    barrier_owed: Vec<bool>, // per source
    sources: Vec<Option<SourceState>>,
    ops: Vec<Option<(OpSlot<O>, Vec<Out>)>>,
    drained_at_start: bool,
}
#[derive(Default, Debug, Clone)]
pub(crate) struct Stats {
    steps: u64,
    pub(crate) delivered: u64, // records consumed by operators, replays included
    pub(crate) checkpoints: u64,
    pub(crate) crashes: u32,
    pub(crate) crashes_mid_checkpoint: u64,
    pub(crate) crashes_before_commit: u64,
    pub(crate) duplicate_commits_ignored: u64,
    pub(crate) source_stalls: u64, // (scheduler step, source) pairs in which a source had something to send but no room
    pub(crate) max_depth: usize,
    pub(crate) max_state: usize,
}
pub(crate) struct Runtime<'a, O: Operator> {
    pub(crate) cfg: Config,
    pub(crate) log: &'a [Vec<Rec>], // the replayable, durable input
    sources: Vec<SourceState>,
    chans: Vec<Vec<VecDeque<Msg>>>, // chans[source][op]
    pub(crate) ops: Vec<OpSlot<O>>,
    /// Per operator: (input channel, message) in consumption order. Test instrumentation for the oracle, not engine state.
    pub(crate) traces: Vec<Vec<(usize, Msg)>>,
    inflight: Option<InFlight<O>>,
    durable: Checkpoint<O>,
    committed: bool, // has the sink applied `durable`?
    next_id: u64,
    pub(crate) sink: Sink,
    pub(crate) stats: Stats,
}
#[derive(Clone, Copy)]
enum Action {
    Source(usize),
    Consume(usize, usize), // (source channel, operator)
    Commit,
}
impl<'a, O: Operator> Runtime<'a, O> {
    pub(crate) fn new(cfg: Config, log: &'a [Vec<Rec>], op: O) -> Self {
        assert!(cfg.capacity >= 2, "a record and its watermark must fit");
        let p = log.len();
        let sources = vec![
            SourceState {
                offset: 0,
                max_ts: i64::MIN,
                end_sent: false
            };
            p
        ];
        let slot = OpSlot {
            op,
            input_wm: vec![i64::MIN; p],
            pending: vec![],
            barrier_in: vec![false; p],
            trace: 0,
        };
        let ops = vec![slot; cfg.ops];
        let durable = Checkpoint {
            id: 0,
            sources: sources.clone(),
            ops: ops.clone(),
            precommitted: vec![],
            final_one: false,
        };
        Runtime {
            cfg,
            log,
            sources,
            chans: vec![vec![VecDeque::new(); cfg.ops]; p],
            ops,
            traces: vec![vec![]; cfg.ops],
            inflight: None,
            durable,
            committed: true,
            next_id: 1,
            sink: Sink::default(),
            stats: Stats::default(),
        }
    }
    pub(crate) fn route(&self, r: &Rec) -> usize {
        r.key as usize % self.cfg.ops
    }
    fn room(&self, s: usize, need: usize) -> bool {
        self.chans[s]
            .iter()
            .all(|c| c.len() + need <= self.cfg.capacity)
    }
    fn owes_barrier(&self, s: usize) -> bool {
        self.inflight.as_ref().is_some_and(|f| f.barrier_owed[s])
    }
    /// Free slots source `s` needs in each of its channels for its next step; None = it has nothing left to send.
    fn source_need(&self, s: usize) -> Option<usize> {
        let st = &self.sources[s];
        if self.owes_barrier(s) {
            Some(1)
        } else if st.offset < self.log[s].len() {
            Some(2) // the record and possibly a watermark
        } else {
            (!st.end_sent).then_some(1)
        }
    }
    fn push_all(&mut self, s: usize, m: Msg) {
        for c in &mut self.chans[s] {
            c.push_back(m);
        }
    }
    /// One source step: an owed barrier first, else the next record (plus watermark), else the end-of-partition watermark.
    fn source_step(&mut self, s: usize) {
        let barrier = self.owes_barrier(s);
        let has_record = self.sources[s].offset < self.log[s].len();
        debug_assert!(
            self.source_need(s).is_some_and(|n| self.room(s, n)),
            "the scheduler only runs enabled steps"
        );
        if barrier {
            let state = self.sources[s].clone();
            let f = self.inflight.as_mut().unwrap();
            f.barrier_owed[s] = false;
            f.sources[s] = Some(state);
            let id = f.id;
            self.push_all(s, Msg::Barrier(id));
        } else if has_record {
            let r = self.log[s][self.sources[s].offset];
            self.sources[s].offset += 1;
            let o = self.route(&r);
            self.chans[s][o].push_back(Msg::Record(r));
            if r.ts > self.sources[s].max_ts {
                self.sources[s].max_ts = r.ts;
                self.push_all(s, Msg::Watermark(r.ts - self.cfg.bound - 1));
            }
        } else {
            self.sources[s].end_sent = true;
            self.push_all(s, Msg::Watermark(i64::MAX));
        }
        self.stats.max_depth = self
            .stats
            .max_depth
            .max(self.chans[s].iter().map(|c| c.len()).max().unwrap());
    }
    fn op_watermark(slot: &OpSlot<O>) -> i64 {
        *slot.input_wm.iter().min().unwrap()
    }
    fn consume(&mut self, s: usize, o: usize) {
        let msg = self.chans[s][o].pop_front().unwrap();
        let slot = &mut self.ops[o];
        let before = Self::op_watermark(slot);
        let mut out = vec![];
        match msg {
            Msg::Record(r) => {
                self.traces[o].push((s, msg));
                slot.trace = self.traces[o].len();
                self.stats.delivered += 1;
                slot.op.on_record(r, before, &mut out);
            }
            Msg::Watermark(w) => {
                self.traces[o].push((s, msg));
                slot.trace = self.traces[o].len();
                // Only alignment guarantees this: the NoAlignment mutant can restore a channel watermark that is ahead of its rewound source.
                assert!(
                    self.cfg.mode == Mode::NoAlignment || w >= slot.input_wm[s],
                    "watermarks are monotone per channel"
                );
                slot.input_wm[s] = w.max(slot.input_wm[s]);
                let after = Self::op_watermark(slot);
                if after > before {
                    slot.op.on_watermark(after, &mut out);
                }
            }
            Msg::Barrier(id) => {
                assert_eq!(
                    self.inflight.as_ref().map(|f| f.id),
                    Some(id),
                    "only one checkpoint is ever in flight"
                );
                assert!(!slot.barrier_in[s]);
                slot.barrier_in[s] = true;
                if slot.barrier_in.iter().all(|&b| b) {
                    // aligned: snapshot, pre-commit the open transaction, unblock
                    slot.barrier_in.iter_mut().for_each(|b| *b = false);
                    let txn = std::mem::take(&mut slot.pending);
                    let snapshot = slot.clone();
                    self.inflight.as_mut().unwrap().ops[o] = Some((snapshot, txn));
                    self.try_complete();
                }
            }
        }
        self.stats.max_state = self.stats.max_state.max(self.ops[o].op.state_size());
        if self.cfg.mode == Mode::ImmediateSink {
            out.iter().for_each(|x| self.sink.apply(x));
        } else {
            self.ops[o].pending.extend(out);
        }
    }
    /// All operators acked (so every source has sent the barrier): the checkpoint becomes durable atomically.
    fn try_complete(&mut self) {
        if self
            .inflight
            .as_ref()
            .is_some_and(|f| f.ops.iter().all(|a| a.is_some()))
        {
            let f = self.inflight.take().unwrap();
            let (ops, txns): (Vec<_>, Vec<_>) = f.ops.into_iter().map(|a| a.unwrap()).unzip();
            self.durable = Checkpoint {
                id: f.id,
                sources: f.sources.into_iter().map(|s| s.unwrap()).collect(),
                ops,
                precommitted: txns.concat(),
                final_one: f.drained_at_start,
            };
            self.committed = false;
            self.stats.checkpoints += 1;
        }
    }
    fn drained(&self) -> bool {
        self.sources
            .iter()
            .zip(self.log)
            .all(|(s, l)| s.end_sent && s.offset == l.len())
            && self.chans.iter().flatten().all(|c| c.is_empty())
    }
    fn start_checkpoint(&mut self) {
        let drained_at_start = self.drained();
        let (p, n) = (self.log.len(), self.cfg.ops);
        self.inflight = Some(InFlight {
            id: self.next_id,
            barrier_owed: vec![true; p],
            sources: vec![None; p],
            ops: (0..n).map(|_| None).collect(),
            drained_at_start,
        });
        self.next_id += 1; // ids are never reused, even after a crash aborted one
    }
    fn commit(&mut self) {
        if !self
            .sink
            .commit(self.durable.id, &self.durable.precommitted)
        {
            self.stats.duplicate_commits_ignored += 1;
        }
        self.committed = true;
    }
    fn crash_and_recover(&mut self) {
        self.stats.crashes += 1;
        self.stats.crashes_mid_checkpoint += self.inflight.is_some() as u64;
        self.stats.crashes_before_commit += (!self.committed) as u64;
        // everything volatile is gone: channels, operator state, open transactions, the half-done checkpoint
        self.chans.iter_mut().flatten().for_each(|c| c.clear());
        self.inflight = None;
        self.sources = self.durable.sources.clone();
        self.ops = self.durable.ops.clone();
        for (t, slot) in self.traces.iter_mut().zip(&self.ops) {
            t.truncate(slot.trace);
        }
        // the recovering coordinator cannot know whether the commit reached the sink, so it always sends it again
        if self.durable.id > 0 {
            self.commit();
        }
    }
    /// Run to completion under a random schedule. Done = a checkpoint that started with all input consumed has been committed.
    pub(crate) fn run(&mut self, rng: &mut Rng) {
        loop {
            if self.committed && self.durable.final_one {
                break;
            }
            self.stats.steps += 1;
            assert!(
                self.stats.steps < 2_000_000,
                "no progress (deadlock or livelock)"
            );
            if self.cfg.crash_every > 0
                && self.stats.crashes < self.cfg.max_crashes
                && rng.below(self.cfg.crash_every) == 0
            {
                self.crash_and_recover();
                continue;
            }
            if self.inflight.is_none()
                && self.committed
                && (self.drained() || rng.below(self.cfg.checkpoint_every) == 0)
            {
                self.start_checkpoint();
            }
            let mut acts: Vec<(Action, u64)> = vec![];
            for s in 0..self.log.len() {
                match self.source_need(s) {
                    Some(n) if self.room(s, n) => acts.push((Action::Source(s), 4)),
                    Some(_) => self.stats.source_stalls += 1, // backpressure
                    None => {}
                }
                for o in 0..self.cfg.ops {
                    // alignment: a channel that already delivered the barrier is not read
                    let blocked = self.cfg.mode != Mode::NoAlignment && self.ops[o].barrier_in[s];
                    // without alignment, a SECOND barrier cannot arrive early: only one checkpoint is in flight
                    if !blocked && !self.chans[s][o].is_empty() {
                        acts.push((Action::Consume(s, o), self.cfg.op_speed));
                    }
                }
            }
            if !self.committed {
                acts.push((Action::Commit, 2));
            }
            assert!(!acts.is_empty(), "deadlock: nothing can move");
            let mut pick = rng.below(acts.iter().map(|a| a.1).sum());
            for (a, weight) in acts {
                if pick < weight {
                    match a {
                        Action::Source(s) => self.source_step(s),
                        Action::Consume(s, o) => self.consume(s, o),
                        Action::Commit => self.commit(),
                    }
                    break;
                }
                pick -= weight;
            }
        }
        assert!(
            self.ops.iter().all(|o| o.op.state_size() == 0),
            "the final watermark must clean up all state"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Accumulation, Kind, Trigger};
    use crate::window::WindowOp;

    fn cfg(crash_every: u64) -> Config {
        Config {
            ops: 2,
            bound: 3,
            capacity: 2,
            mode: Mode::ExactlyOnce,
            checkpoint_every: 5,
            crash_every,
            max_crashes: 5,
            op_speed: 1,
        }
    }

    /// Two partitions, keys 0 and 1, event times 0..20 in order: every tumbling window of 10 holds 10 records per key.
    fn log() -> Vec<Vec<Rec>> {
        (0..2u32)
            .map(|p| {
                (0..20)
                    .map(|ts| Rec {
                        id: p * 100 + ts as u32,
                        stream: 0,
                        key: p,
                        ts,
                        val: 1,
                    })
                    .collect()
            })
            .collect()
    }

    fn windows(crash_every: u64, seed: u64) -> (Vec<(u32, i64, i64, u64)>, Stats) {
        let log = log();
        let op = WindowOp::new(
            Kind::Tumbling { size: 10 },
            0,
            Trigger::EarlyEvery(3),
            Accumulation::Discarding,
        );
        let mut rt = Runtime::new(cfg(crash_every), &log, op);
        rt.run(&mut Rng::new(seed));
        let table = rt
            .sink
            .table
            .iter()
            .map(|(k, a)| (k.0, k.1, k.2, a.count))
            .collect();
        (table, rt.stats)
    }

    #[test]
    fn the_seeded_generator_repeats_itself() {
        let (mut a, mut b) = (Rng::new(42), Rng::new(42));
        for _ in 0..100 {
            assert_eq!(a.next(), b.next());
        }
        assert!((0..1000).all(|_| a.below(7) < 7));
        assert!((0..1000).all(|_| (-3..=3).contains(&a.range(-3, 3))));
    }

    #[test]
    fn a_run_commits_exactly_the_windows_of_the_input() {
        let want = vec![
            (0, 0, 10, 10),
            (0, 10, 20, 10),
            (1, 0, 10, 10),
            (1, 10, 20, 10),
        ];
        let (table, stats) = windows(0, 1);
        assert_eq!(table, want);
        assert!(
            stats.max_depth <= 2,
            "a channel never holds more than its capacity"
        );
        assert_eq!(stats.crashes, 0);
    }

    #[test]
    fn crashes_replay_records_but_their_effect_appears_once() {
        let want = windows(0, 1).0;
        let mut replayed = 0;
        for seed in 0..20 {
            let (table, stats) = windows(15, seed);
            assert_eq!(table, want, "seed {seed}");
            replayed += stats.delivered.saturating_sub(40);
        }
        assert!(replayed > 0, "some crash must force a replay");
    }
}
