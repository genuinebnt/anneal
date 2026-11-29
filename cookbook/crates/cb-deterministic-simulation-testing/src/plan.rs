//! The seed's two outputs. `Rng` is the one generator the whole world draws from. `gen_plan` turns a seed into an
//! explicit list of external events (client operations, crashes, partitions and heals) so a failing plan can be shrunk.

use crate::{N, T_END};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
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
        self.next() % n
    }
    pub(crate) fn pm(&mut self, p: u64) -> bool {
        self.below(1000) < p
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OpSpec {
    pub(crate) id: usize,
    pub(crate) key: u32,
    pub(crate) put: Option<i64>, // None = GET
}

#[derive(Clone, Debug)]
pub(crate) enum Ext {
    Crash { node: usize, down_for: u64 },
    Partition { group: [u8; N] },
    Heal,
    Op(OpSpec),
}

#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub(crate) at: u64,
    pub(crate) ext: Ext,
}
pub(crate) type Plan = Vec<Item>;

pub(crate) fn gen_plan(seed: u64) -> Plan {
    let mut rng = Rng::new(seed ^ 0xA5A5_5A5A_1234_5678);
    let mut plan = vec![];
    let n_ops = 30 + rng.below(25) as usize;
    for id in 0..n_ops {
        let key = rng.below(3) as u32;
        let put = if rng.pm(500) {
            Some(id as i64 + 1)
        } else {
            None
        }; // unique values make linearizability checking easy
        plan.push(Item {
            at: 10 + rng.below(T_END - 40),
            ext: Ext::Op(OpSpec { id, key, put }),
        });
    }
    for _ in 0..(2 + rng.below(5)) {
        plan.push(Item {
            at: 20 + rng.below(T_END - 120),
            ext: Ext::Crash {
                node: rng.below(N as u64) as usize,
                down_for: 5 + rng.below(60),
            },
        });
    }
    for _ in 0..(1 + rng.below(3)) {
        let at = 20 + rng.below(T_END - 160);
        let lone = rng.below(N as u64) as usize;
        let mut group = [0u8; N];
        group[lone] = 1;
        plan.push(Item {
            at,
            ext: Ext::Partition { group },
        });
        plan.push(Item {
            at: at + 20 + rng.below(100),
            ext: Ext::Heal,
        });
    }
    plan.sort_by_key(|i| i.at);
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_a_sorted_function_of_its_seed_and_ends_before_t_end() {
        let (a, b) = (gen_plan(5), gen_plan(5));
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
        assert_ne!(format!("{a:?}"), format!("{:?}", gen_plan(6)));
        assert!(a.windows(2).all(|w| w[0].at <= w[1].at));
        assert!(a.iter().all(|i| i.at < T_END));
        assert!(a.iter().any(|i| matches!(i.ext, Ext::Crash { .. })));
    }
}
