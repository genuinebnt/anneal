//! The terms: display text, normalized key and a decayed popularity kept as a log2 weight (it only grows, so
//! promoting one term never reorders the others), and `rank_cmp`, the total order every list uses.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::text::normalize;

#[derive(Clone)]
pub(crate) struct Term {
    pub(crate) text: String,
    pub(crate) norm: String,
    /// log2 of the sum of count * 2^(t / HALF_LIFE). It only grows, and the ORDER of terms is what decay preserves.
    /// The sum itself would overflow f64 after 1024 half-lives; -inf means "never counted".
    pub(crate) weight: f64,
    last: u64,
    hits: u64,
}

pub(crate) const HALF_LIFE: f64 = 3600.0;

/// log2 of `count` selections made at time `now`.
fn boost(count: u32, now: u64) -> f64 {
    f64::from(count).log2() + now as f64 / HALF_LIFE
}

/// log2(2^a + 2^b), without ever forming 2^a or 2^b.
fn log_add(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
    if lo == f64::NEG_INFINITY {
        return hi;
    }
    hi + (lo - hi).exp2().ln_1p() / std::f64::consts::LN_2
}

/// The popularity shown to clients: the sum decayed to time `now`.
pub(crate) fn score_at(weight: f64, now: u64) -> f64 {
    (weight - now as f64 / HALF_LIFE).exp2()
}

/// A write: add terms with a count (or count an existing one again), or record that a suggestion was chosen.
#[derive(Clone)]
pub enum Op {
    Add(Vec<(String, u32)>),
    Event(String),
}

#[derive(Clone, Default)]
pub(crate) struct Terms {
    pub(crate) list: Vec<Term>,
    by_norm: HashMap<String, u32>,
}

impl Terms {
    fn bump(&mut self, id: u32, count: u32, now: u64) {
        let t = &mut self.list[id as usize];
        t.weight = log_add(t.weight, boost(count, now));
        t.last = t.last.max(now);
        t.hits += count as u64;
    }
    /// Applies an operation to the term table; returns false when nothing changed. `on_touch(table, id, is_new)` runs
    /// after EACH change, before the next one: a sorted list can only absorb one moved element at a time.
    pub(crate) fn apply(
        &mut self,
        op: &Op,
        now: u64,
        mut on_touch: impl FnMut(&Terms, u32, bool),
    ) -> bool {
        let mut touched = false;
        match op {
            Op::Add(list) => {
                for (text, count) in list {
                    let norm = normalize(text);
                    if norm.is_empty() {
                        continue;
                    }
                    if let Some(&id) = self.by_norm.get(&norm) {
                        self.bump(id, *count, now);
                        on_touch(self, id, false);
                        touched = true;
                    } else {
                        let id = self.list.len() as u32;
                        self.by_norm.insert(norm.clone(), id);
                        self.list.push(Term {
                            text: text.trim().to_string(),
                            norm,
                            weight: boost(*count, now),
                            last: now,
                            hits: *count as u64,
                        });
                        on_touch(self, id, true);
                        touched = true;
                    }
                }
            }
            Op::Event(text) => {
                let Some(&id) = self.by_norm.get(&normalize(text)) else {
                    return false;
                };
                self.bump(id, 1, now);
                on_touch(self, id, false);
                touched = true;
            }
        }
        touched
    }
    /// Total order: more popular, then more recent, then text, then id (so no two terms ever tie).
    pub(crate) fn rank_cmp(&self, a: u32, b: u32) -> Ordering {
        let (x, y) = (&self.list[a as usize], &self.list[b as usize]);
        y.weight
            .total_cmp(&x.weight)
            .then(y.last.cmp(&x.last))
            .then_with(|| x.norm.cmp(&y.norm))
            .then(a.cmp(&b))
    }
}
