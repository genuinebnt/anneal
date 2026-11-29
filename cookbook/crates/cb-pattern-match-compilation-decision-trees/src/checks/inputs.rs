//! Inputs for the checks: the seeded generator, every value of a type up to a depth (the brute-force universe), and
//! random arms.

use crate::types::{Arm, Guard, Pat, TYPES, TyDef, TyId, Value};

/// A xorshift generator: small, fast and the same on every machine, so every run draws the same matches.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts at `seed` (which must not be 0: xorshift stays at 0 forever).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

// ---------------------------------------------------------------- brute-force universe and random inputs

/// Every value of `ty` of constructor depth at most `depth`. If no pattern inspects a path longer than `depth - 1`, this is exact for coverage
/// and reachability: any value can be cut off below that point (replacing subvalues by small ones) without changing which patterns match it.
/// Beware the growth: `universe(TREE, 3)` has 723 trees, `universe(TREE, 4)` has over a million.
pub(crate) fn universe(ty: TyId, depth: usize) -> Vec<Value> {
    match &TYPES[ty] {
        TyDef::Int(lo, hi) => (*lo..=*hi).map(Value::I).collect(),
        TyDef::Adt(cs) => {
            let mut out = vec![];
            for (k, (_, args)) in cs.iter().enumerate() {
                if depth == 0 && !args.is_empty() {
                    continue;
                }
                let mut tuples = vec![vec![]];
                for a in args.iter() {
                    let vs = universe(*a, depth.saturating_sub(1));
                    tuples = tuples
                        .iter()
                        .flat_map(|t: &Vec<Value>| {
                            vs.iter().map(|v| [t.clone(), vec![v.clone()]].concat())
                        })
                        .collect();
                }
                out.extend(tuples.into_iter().map(|t| Value::C(k, t)));
            }
            out
        }
    }
}
pub(crate) const PAT_DEPTH: usize = 2;
fn random_pat(r: &mut Rng, ty: TyId, depth: usize, next_var: &mut usize) -> Pat {
    let roll = r.below(100);
    if roll < 10 {
        *next_var += 1;
        return Pat::Bind(*next_var);
    }
    if roll < 25 {
        return Pat::Wild;
    }
    if roll < 33 {
        // or-patterns whose alternatives bind nothing (real languages require every alternative to bind the same names)
        let strip = |p: Pat| unbind(&p);
        return Pat::Or(
            (0..2)
                .map(|_| strip(random_pat(r, ty, depth, next_var)))
                .collect(),
        );
    }
    match &TYPES[ty] {
        TyDef::Int(lo, hi) => {
            let a = lo + r.below((hi - lo + 1) as usize) as i64;
            let b = if r.chance(50) {
                a
            } else {
                a + r.below((hi - a + 1) as usize) as i64
            };
            Pat::Range(a, b)
        }
        TyDef::Adt(cs) => {
            let allowed: Vec<usize> = (0..cs.len())
                .filter(|&k| depth > 0 || cs[k].1.is_empty())
                .collect();
            if allowed.is_empty() {
                return Pat::Wild;
            }
            let k = allowed[r.below(allowed.len())];
            Pat::Ctor(
                k,
                cs[k]
                    .1
                    .iter()
                    .map(|t| random_pat(r, *t, depth.saturating_sub(1), next_var))
                    .collect(),
            )
        }
    }
}
fn unbind(p: &Pat) -> Pat {
    match p {
        Pat::Bind(_) => Pat::Wild,
        Pat::Ctor(k, a) => Pat::Ctor(*k, a.iter().map(unbind).collect()),
        Pat::Or(a) => Pat::Or(a.iter().map(unbind).collect()),
        other => other.clone(),
    }
}
pub(crate) fn random_arms(r: &mut Rng, ty: TyId) -> Vec<Arm> {
    let n = 1 + r.below(7);
    let mut next_var = 0;
    (0..n)
        .map(|_| Arm {
            pat: random_pat(r, ty, PAT_DEPTH, &mut next_var),
            guard: r.chance(18).then(|| Guard { salt: r.next() }),
        })
        .collect()
}
