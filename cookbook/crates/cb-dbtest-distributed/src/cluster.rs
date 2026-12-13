//! The system under test: three replicas of one register, quorum reads and writes, a nemesis that isolates one replica.
//! The whole run is a pure function of a PLAN (a list of items sorted by time); every random choice is stored in the item,
//! so deleting items does not change the others. That is what lets `ddmin` shrink a plan.
use crate::history::{Kind, Rec};
use dbtest_kit::rng::Rng;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Variant {
    Correct,
    /// A read answers from the coordinator's own replica without asking a quorum.
    StaleLocalRead,
    /// A write is acknowledged after the coordinator alone stored it; the others learn 3 ticks later if reachable.
    WriteAckedByOne,
}

#[derive(Clone, Copy, Debug)]
pub enum Item {
    /// Replica `r` is cut off from the other two from `at` until `heal`.
    Isolate { at: u64, heal: u64, r: usize },
    /// A client operation that starts at `at`, returns `dur` ticks later, applied `off` ticks into the interval.
    /// `write` is Some(value) for a write. `coord` is the replica the client talks to. `pick` chooses the quorum.
    Op { at: u64, dur: u64, off: u64, write: Option<u64>, coord: usize, pick: usize },
}

impl Item {
    pub fn at(&self) -> u64 {
        match *self {
            Item::Isolate { at, .. } | Item::Op { at, .. } => at,
        }
    }
}

pub fn gen_plan(seed: u64, ops: usize) -> Vec<Item> {
    let mut rng = Rng::new(seed);
    let mut plan = vec![];
    let mut t = 0;
    for _ in 0..rng.range(0, 3) {
        let at = rng.range(1, 60);
        plan.push(Item::Isolate { at, heal: at + rng.range(5, 30), r: rng.below(3) as usize });
    }
    let mut next_value = 1;
    for _ in 0..ops {
        t += rng.range(0, 6);
        let dur = rng.range(1, 5);
        let write = if rng.chance(45) {
            next_value += 1;
            Some(next_value)
        } else {
            None
        };
        plan.push(Item::Op { at: t, dur, off: rng.below(dur + 1), write, coord: rng.below(3) as usize, pick: rng.below(3) as usize });
    }
    plan.sort_by_key(|i| i.at());
    plan
}

struct Replica {
    ver: u64,
    val: u64,
}

fn isolated(plan: &[Item], t: u64) -> Option<usize> {
    plan.iter().find_map(|i| match *i {
        Item::Isolate { at, heal, r } if at <= t && t < heal => Some(r),
        _ => None,
    })
}

/// Run the plan, return the history of operations that completed.
pub fn run(plan: &[Item], variant: Variant) -> Vec<Rec> {
    let mut reps = [Replica { ver: 0, val: 0 }, Replica { ver: 0, val: 0 }, Replica { ver: 0, val: 0 }];
    let mut ops: Vec<(u64, usize)> = plan
        .iter()
        .enumerate()
        .filter_map(|(i, it)| match *it {
            Item::Op { at, off, .. } => Some((at + off, i)),
            _ => None,
        })
        .collect();
    ops.sort();
    let mut lazy: Vec<(u64, usize, u64, u64)> = vec![]; // (due, replica, version, value)
    let mut hist = vec![];
    for (t, i) in ops {
        // deliver lazy replication that is due and reachable
        lazy.retain(|&(due, r, ver, val)| {
            if due <= t && isolated(plan, due) != Some(r) {
                if ver > reps[r].ver {
                    reps[r] = Replica { ver, val };
                }
                false
            } else {
                due > t
            }
        });
        let Item::Op { at, dur, write, coord, pick, .. } = plan[i] else { unreachable!() };
        let iso = isolated(plan, t);
        // replicas the coordinator can reach (itself included)
        let reach: Vec<usize> = match iso {
            Some(r) if r == coord => vec![coord],
            Some(r) => (0..3).filter(|&x| x != r).collect(),
            None => vec![0, 1, 2],
        };
        let rec = |kind| Rec { start: at, end: at + dur, kind };
        match write {
            Some(v) => {
                if variant == Variant::WriteAckedByOne {
                    let ver = reps[coord].ver + 1;
                    reps[coord] = Replica { ver, val: v };
                    for &r in reach.iter().filter(|&&r| r != coord) {
                        lazy.push((t + 3, r, ver, v));
                    }
                    hist.push(rec(Kind::Write(v)));
                } else if reach.len() >= 2 {
                    let ver = reach.iter().map(|&r| reps[r].ver).max().unwrap() + 1;
                    for &r in &reach {
                        reps[r] = Replica { ver, val: v };
                    }
                    hist.push(rec(Kind::Write(v)));
                } // else: no quorum, a definite failure, not recorded
            }
            None => {
                if variant == Variant::StaleLocalRead {
                    hist.push(rec(Kind::Read(reps[coord].val)));
                } else if reach.len() >= 2 {
                    // a quorum of two replicas out of those reachable, chosen by `pick`
                    let a = reach[pick % reach.len()];
                    let b = reach[(pick + 1) % reach.len()];
                    let best = if reps[a].ver >= reps[b].ver { &reps[a] } else { &reps[b] };
                    hist.push(rec(Kind::Read(best.val)));
                    // a correct read must also write back what it saw (otherwise a later read can go backwards)
                    let (ver, val) = (best.ver, best.val);
                    for &r in &[a, b] {
                        if reps[r].ver < ver {
                            reps[r] = Replica { ver, val };
                        }
                    }
                }
            }
        }
    }
    hist
}
