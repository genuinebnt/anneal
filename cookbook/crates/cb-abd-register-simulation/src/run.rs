//! One run: draw the world and each client's number of operations from the tape, schedule the faults, run the queue for
//! one virtual minute, and record the history. The verdict asks the checker about that history.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::config::{Config, World};
use crate::lin::{self, RegIn, Verdict};
use crate::sim::{Client, Event, Phase, Replica, Run, Sim};
use crate::tape::Tape;

/// Run one simulation from a tape. The result is a pure function of the tape's content and the configuration.
pub fn run(cfg: &Config, mut tape: Tape) -> Run {
    let world = World {
        drop_permille: [0, 0, 20, 100, 300][tape.next(5) as usize],
        dup_permille: [0, 0, 50, 200][tape.next(4) as usize],
        min_delay: 100,
        max_delay: 100 + [0, 500, 5_000, 20_000][tape.next(4) as usize],
        disk_delay: [1, 500, 5_000][tape.next(3) as usize],
        crashes: [0, 0, 2, 6][tape.next(4) as usize],
        partitions: [0, 0, 1, 3][tape.next(4) as usize],
        long_partitions: tape.next(4) == 3,
    };
    let ops_for_client: Vec<usize> = (0..cfg.clients)
        .map(|_| 1 + tape.next(cfg.ops_per_client as u64) as usize)
        .collect();
    let mut sim = Sim {
        cfg,
        ops_for_client,
        tape,
        world: world.clone(),
        now: 0,
        seq: 0,
        queue: BinaryHeap::new(),
        events: vec![],
        replicas: (0..cfg.replicas)
            .map(|_| Replica {
                up: true,
                epoch: 0,
                ts: (0, 0),
                val: 0,
            })
            .collect(),
        clients: (0..cfg.clients)
            .map(|_| Client {
                next_op: 0,
                op_id: 0,
                phase_no: 0,
                phase: Phase::Idle,
                kind: RegIn::Read,
                history_index: 0,
                last_counter: 0,
            })
            .collect(),
        history: vec![],
        blocked: 0,
        hash: 0xcbf29ce484222325,
        count: 0,
        drops: 0,
        dups: 0,
        lost_writes: 0,
        lost_after_restart: 0,
        crashes: 0,
        partitions: 0,
        replica_set: (0..cfg.replicas).map(|r| (r, ())).collect(),
    };
    for c in 0..cfg.clients {
        let start = sim.tape.next(2000);
        sim.schedule(start, Event::ClientStep { client: c });
    }
    for _ in 0..world.crashes {
        let (at, r) = (
            sim.tape.next(300_000),
            sim.tape.next(cfg.replicas as u64) as usize,
        );
        sim.schedule(at, Event::Crash { replica: r });
    }
    for _ in 0..world.partitions {
        let at = sim.tape.next(300_000);
        // a partition cuts a random non-empty proper subset of all nodes off from the rest
        let total = cfg.replicas + cfg.clients;
        let side = 1 + sim.tape.next((1u64 << total) - 2);
        let heal = 5_000
            + sim.tape.next(if world.long_partitions {
                900_000
            } else {
                60_000
            });
        sim.schedule(
            at,
            Event::Partition {
                side,
                heal_after: heal,
            },
        );
    }
    let limit = 60_000_000u64; // one virtual minute
    while let Some(Reverse((t, _, idx))) = sim.queue.pop() {
        if t > limit {
            break;
        }
        sim.now = t;
        sim.count += 1;
        sim.mix(t);
        let ev = sim.events[idx].clone();
        sim.handle(ev);
    }
    let tape_len = sim.tape.pos;
    let mut history = sim.history;
    // an operation that never returned is pending: its return time is "never"
    for op in history.iter_mut() {
        if op.output.is_none() {
            op.ret = u64::MAX;
        }
    }
    Run {
        history,
        trace_hash: sim.hash,
        events: sim.count,
        virtual_time: sim.now,
        drops: sim.drops,
        dups: sim.dups,
        lost_writes: sim.lost_writes,
        lost_after_restart: sim.lost_after_restart,
        crashes: sim.crashes,
        partitions: sim.partitions,
        tape_len,
        tape: sim.tape.choices,
    }
}

pub fn run_seed(cfg: &Config, seed: u64) -> Run {
    run(cfg, Tape::from_seed(seed))
}

/// What the checker says about the history of a run. `Unknown` means the search hit its step limit.
pub fn verdict(run: &Run) -> Verdict {
    lin::check(&lin::Register, &run.history, 20_000_000)
}

/// Did the checker prove that no order explains this run? `Unknown` is not a proof.
pub fn fails(run: &Run) -> bool {
    verdict(run) == Verdict::NotLinearizable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_a_function_of_its_tape() {
        let cfg = Config::default();
        let a = run_seed(&cfg, 11);
        let b = run(&cfg, Tape::replay(a.tape.clone(), 11));
        assert_eq!(
            (a.trace_hash, a.events, a.history.len()),
            (b.trace_hash, b.events, b.history.len())
        );
        assert_eq!(verdict(&a), Verdict::Linearizable);
    }

    #[test]
    fn every_operation_that_never_returned_ends_with_ret_never() {
        let cfg = Config::default();
        let r = (0..200)
            .map(|s| run_seed(&cfg, s))
            .find(|r| r.history.iter().any(|o| o.output.is_none()))
            .unwrap();
        assert!(
            r.history
                .iter()
                .filter(|o| o.output.is_none())
                .all(|o| o.ret == u64::MAX)
        );
    }
}
