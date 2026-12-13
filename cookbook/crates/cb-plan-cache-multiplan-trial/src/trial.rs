//! The multi-plan trial, MongoDB style. Every candidate access path runs in small quanta of work. The first to
//! produce 100 results or reach the end wins; if the budget runs out, the best results per work wins. The winner
//! carries on from where it stopped, so none of its work is repeated. No statistics are read.

use crate::catalog::{Db, NT, T};
use crate::optimizer::{Access, candidates, matches};
use crate::query::Query;

const TRIAL_RESULTS: usize = 100;

struct Racer {
    access: Access,
    pos: usize,
    started: bool,
    work: f64,
    results: Vec<usize>,
    done: bool,
    total_steps: usize,
}

impl Racer {
    fn new(db: &Db, q: &Query, access: Access) -> Racer {
        let total_steps = match access {
            Access::Seq => NT,
            Access::Idx(c) => {
                let idx = db.t[T].idx[c].as_ref().unwrap();
                let p = q.preds.iter().find(|p| p.c == c).unwrap();
                idx.partition_point(|e| e.0 <= p.hi) - idx.partition_point(|e| e.0 < p.lo)
            }
        };
        Racer {
            access,
            pos: 0,
            started: false,
            work: 0.0,
            results: vec![],
            done: total_steps == 0,
            total_steps,
        }
    }
    /// Advance by roughly `units` of work; each step is one row (cost 1) or one index entry (cost 4).
    fn run(&mut self, db: &Db, q: &Query, units: f64) {
        let target = self.work + units;
        while !self.done && self.work < target {
            match self.access {
                Access::Seq => {
                    self.work += 1.0;
                    if matches(db, q, self.pos) {
                        self.results.push(self.pos);
                    }
                }
                Access::Idx(c) => {
                    let idx = db.t[T].idx[c].as_ref().unwrap();
                    let p = q.preds.iter().find(|p| p.c == c).unwrap();
                    if !self.started {
                        self.started = true;
                        self.work += 2.0;
                        self.pos = idx.partition_point(|e| e.0 < p.lo);
                        self.total_steps += self.pos;
                    }
                    self.work += 4.0;
                    let r = idx[self.pos].1 as usize;
                    if matches(db, q, r) {
                        self.results.push(r);
                    }
                }
            }
            self.pos += 1;
            if self.pos >= self.total_steps {
                self.done = true;
            }
        }
    }
    fn progress(&self) -> f64 {
        self.pos as f64 / self.total_steps.max(1) as f64
    }
}

/// Race the candidate access paths; returns (winner access, total work incl. completing the winner, answer count).
pub(crate) fn trial(db: &Db, q: &Query) -> (Access, f64, u64) {
    let mut racers: Vec<Racer> = candidates(db, q)
        .into_iter()
        .map(|a| Racer::new(db, q, a))
        .collect();
    let budget = 0.29 * NT as f64;
    let mut winner = None;
    while winner.is_none() {
        for r in racers.iter_mut() {
            r.run(db, q, 4.0);
        }
        if let Some(i) = racers
            .iter()
            .position(|r| r.results.len() >= TRIAL_RESULTS || r.done)
        {
            winner = Some(i); // first past the post: enough results, or EOF
        } else if racers.iter().all(|r| r.work >= budget) {
            // budget exhausted: best productivity (results per work), falling back to progress per work when nothing matched yet
            let score = |r: &Racer| {
                if r.results.is_empty() {
                    r.progress() / r.work * 1e-6
                } else {
                    r.results.len() as f64 / r.work
                }
            };
            winner = Some(
                (0..racers.len())
                    .max_by(|&a, &b| score(&racers[a]).partial_cmp(&score(&racers[b])).unwrap())
                    .unwrap(),
            );
        }
    }
    let w = winner.unwrap();
    let trial_work: f64 = racers.iter().map(|r| r.work).sum();
    let before = racers[w].work;
    racers[w].run(db, q, f64::INFINITY); // the winner CONTINUES: its trial work is not repeated
    let total = trial_work + (racers[w].work - before);
    (racers[w].access, total, racers[w].results.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::gen_db;
    use crate::optimizer::{Plan, execute};
    use crate::query::Pred;

    #[test]
    fn a_narrow_index_range_wins_the_race_by_reaching_its_end() {
        let db = gen_db(3);
        let q = Query {
            preds: vec![
                Pred {
                    c: 0,
                    lo: 50,
                    hi: 52,
                },
                Pred {
                    c: 1,
                    lo: 0,
                    hi: 999,
                },
            ],
            join: false,
            hints: vec![],
        };
        let (winner, work, count) = trial(&db, &q);
        assert_eq!(winner, Access::Idx(0));
        assert_eq!(
            count,
            execute(
                &db,
                &q,
                Plan {
                    access: Access::Seq,
                    build: T
                }
            )
            .0
        );
        assert!(
            work < 200.0,
            "three racers for a few quanta each, then nothing left to do: {work}"
        );
    }
}
