//! The simulation harness: a seeded random number generator, four traffic patterns, and the replay that turns a
//! limiter's decisions into the numbers the tables print.

use std::collections::HashMap;

use crate::{LIMIT, Limiter, WINDOW_MS, lineup};

// ---- seeded traffic + simulation harness ----
pub(super) struct XorShift(pub(super) u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[derive(Clone, Copy)]
pub(super) struct Req {
    pub(super) t: u64,
    pub(super) key: u32,
}

fn sorted(mut v: Vec<Req>) -> Vec<Req> {
    v.sort_by_key(|r| r.t); // arrival order must be time order or limiters would see time go backwards
    v
}
/// 20 req/s with jitter: twice the limit, forever.
fn steady(rng: &mut XorShift) -> Vec<Req> {
    sorted(
        (0..200)
            .map(|k| Req {
                t: k * 50 + rng.below(40),
                key: 0,
            })
            .collect(),
    )
}
/// Every 2 s a 30-request spike inside 100 ms, silence in between.
fn bursty(rng: &mut XorShift) -> Vec<Req> {
    sorted(
        (0..10)
            .flat_map(|b| (0..30).map(move |_| b * 2000))
            .map(|base| Req {
                t: base + rng.below(100),
                key: 0,
            })
            .collect(),
    )
}
/// LIMIT requests just before a window edge and LIMIT just after it: the fixed window's worst case.
fn boundary() -> Vec<Req> {
    let edges = [1000u64, 3000, 5000];
    sorted(
        edges
            .iter()
            .flat_map(|&e| (0..LIMIT as u64).flat_map(move |i| [e - 10 + i, e + i]))
            .map(|t| Req { t, key: 0 })
            .collect(),
    )
}
/// Tenant 0 is a noisy neighbour (200 req/s); tenants 1..=10 are polite (about 4 req/s each) for 10 s.
fn tenants(rng: &mut XorShift) -> Vec<Req> {
    let mut v: Vec<Req> = (0..2000).map(|k| Req { t: k * 5, key: 0 }).collect();
    for key in 1..=10 {
        v.extend((0..40).map(|k| Req {
            t: k * 250 + rng.below(250),
            key,
        }));
    }
    sorted(v)
}

/// The seed of the lab's traffic.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// The four patterns the lab replays.
pub(super) struct Traffic {
    pub(super) steady: Vec<Req>,
    pub(super) bursty: Vec<Req>,
    pub(super) boundary: Vec<Req>,
    pub(super) tenants: Vec<Req>,
}

/// Draws the four patterns from one generator, always in the same order (steady, bursty, then tenants; boundary
/// uses no randomness), so every check that calls this sees exactly the same requests.
pub(super) fn traffic() -> Traffic {
    let mut rng = XorShift(SEED);
    let steady = steady(&mut rng);
    let bursty = bursty(&mut rng);
    let boundary = boundary();
    let tenants = tenants(&mut rng);
    Traffic {
        steady,
        bursty,
        boundary,
        tenants,
    }
}

pub(super) struct Stats {
    pub(super) allowed: usize,
    pub(super) denied: usize,
    pub(super) max_window: usize,
    pub(super) decisions: Vec<bool>,
}
/// Largest number of timestamps that fit in any half-open window [t, t + span): classic two-pointer sweep.
fn max_in_window(times: &[u64], span: u64) -> usize {
    let (mut lo, mut best) = (0, 0);
    for hi in 0..times.len() {
        while times[hi] - times[lo] >= span {
            lo += 1;
        }
        best = best.max(hi - lo + 1);
    }
    best
}
pub(super) fn replay(traffic: &[Req], mut decide: impl FnMut(&Req) -> bool) -> Stats {
    let decisions: Vec<bool> = traffic.iter().map(&mut decide).collect();
    let admitted: Vec<u64> = traffic
        .iter()
        .zip(&decisions)
        .filter(|(_, ok)| **ok)
        .map(|(r, _)| r.t)
        .collect();
    Stats {
        allowed: admitted.len(),
        denied: decisions.len() - admitted.len(),
        max_window: max_in_window(&admitted, WINDOW_MS),
        decisions,
    }
}
pub(super) fn run_global(l: &mut dyn Limiter, traffic: &[Req]) -> Stats {
    replay(traffic, |r| l.check(r.t))
}

/// Runs every limiter of the lineup on `traffic`. Returns the table's lines (a blank line, a title, a header and one
/// row per limiter) and each limiter's stats by name.
pub(super) fn pattern_table(
    title: &str,
    traffic: &[Req],
) -> (Vec<String>, HashMap<&'static str, Stats>) {
    let mut lines = vec![
        String::new(),
        format!("== {title}: {} requests, limit {LIMIT}/s ==", traffic.len()),
        format!(
            "{:<16}{:>9}{:>9}{:>14}{:>12}",
            "limiter", "allowed", "denied", "max in 1s", "bytes/key"
        ),
    ];
    let mut out = HashMap::new();
    for mut l in lineup() {
        let s = run_global(l.as_mut(), traffic);
        lines.push(format!(
            "{:<16}{:>9}{:>9}{:>14}{:>12}",
            l.name(),
            s.allowed,
            s.denied,
            s.max_window,
            l.state_bytes()
        ));
        out.insert(l.name(), s);
    }
    (lines, out)
}

/// (allowed, total) for tenants matching `pick`.
pub(super) fn tally(
    traffic: &[Req],
    decisions: &[bool],
    pick: impl Fn(u32) -> bool,
) -> (usize, usize) {
    let sel = traffic.iter().zip(decisions).filter(|(r, _)| pick(r.key));
    sel.fold((0, 0), |(a, n), (_, ok)| (a + *ok as usize, n + 1))
}
