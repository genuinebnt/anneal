//! The simulated world around the nodes. All randomness comes from one seeded xorshift, so a seed replays a whole
//! schedule exactly. Messages and timers are events in one time-ordered queue; `Net` says how lossy the wire is.

use crate::N;
use crate::protocol::{Cmd, Msg};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..4).for_each(|_| {
            r.next();
        });
        r
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
    pub(crate) fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo)
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Net {
    pub(crate) drop_pct: u64,
    pub(crate) dup_pct: u64,
    pub(crate) min_delay: u64,
    pub(crate) max_delay: u64,
    pub(crate) spike_pct: u64,
}

impl Net {
    pub(crate) fn lossy() -> Net {
        Net {
            drop_pct: 10,
            dup_pct: 5,
            min_delay: 5,
            max_delay: 40,
            spike_pct: 5,
        }
    }
    pub(crate) fn calm() -> Net {
        Net {
            drop_pct: 0,
            dup_pct: 0,
            min_delay: 5,
            max_delay: 25,
            spike_pct: 0,
        }
    }
}

pub(crate) enum Ev {
    Deliver {
        from: usize,
        to: usize,
        msg: Msg,
    },
    Election {
        node: usize,
        epoch: u64,
    },
    Heartbeat {
        node: usize,
        epoch: u64,
    },
    Crash(usize),
    Restart(usize),
    Partition([u8; N]),
    Propose(Cmd),
    /// End of the chaos phase: heal, calm the network, restart everyone except `down`.
    Stabilize {
        down: Vec<usize>,
    },
}

macro_rules! say {
    ($s:expr, $($a:tt)*) => {
        if $s.trace { println!("  [{:>5}ms] {}", $s.now, format!($($a)*)); }
    };
}
pub(crate) use say;

#[derive(Default, Clone, Debug)]
pub(crate) struct Stats {
    pub(crate) sent: u64,
    pub(crate) dropped: u64,
    pub(crate) duplicated: u64,
    pub(crate) events: u64,
    pub(crate) leaders_elected: u64,
    pub(crate) crashes: u64,
    pub(crate) max_term: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_seed_gives_one_sequence_of_draws() {
        let (mut a, mut b, mut c) = (Rng::new(7), Rng::new(7), Rng::new(8));
        let draws = |r: &mut Rng| (0..20).map(|_| r.range(5, 40)).collect::<Vec<_>>();
        let (da, db, dc) = (draws(&mut a), draws(&mut b), draws(&mut c));
        assert_eq!(da, db);
        assert_ne!(da, dc);
        assert!(da.iter().all(|d| (5..40).contains(d)));
    }

    #[test]
    fn a_calm_network_never_drops_or_duplicates() {
        let mut r = Rng::new(1);
        let calm = Net::calm();
        assert!((0..1000).all(|_| !r.chance(calm.drop_pct) && !r.chance(calm.dup_pct)));
    }
}
