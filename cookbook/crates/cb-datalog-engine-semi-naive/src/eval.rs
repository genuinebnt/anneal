//! Stages 4 and 6: the evaluator. Strata run bottom-up; inside one, NAIVE re-applies every rule to the full database
//! and SEMI-NAIVE joins the previous round's delta into each rule variant. Aggregates run once, above their input.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::parser::parse;
use crate::plan::{Src, Step, StepKind, make_plan};
use crate::program::{AggKind, Lit, Program, Rule, Term};
use crate::relation::Rel;
use crate::stratify::stratify;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Mode {
    Naive,
    SemiNaive,
}
#[derive(Default, Clone, Debug)]
pub(crate) struct Stats {
    pub(crate) iterations: usize, // rounds executed over all strata (including each stratum's final fruitless round)
    pub(crate) work: u64,         // tuples fetched through scans/indexes
    pub(crate) derived: usize,    // distinct facts derived by rules
}
pub(crate) struct Out {
    pub(crate) rels: BTreeMap<String, BTreeSet<Vec<i64>>>,
    pub(crate) stats: Stats,
    pub(crate) indexes: Vec<(String, Vec<usize>)>,
}
struct Db {
    rels: HashMap<String, Rel>,
    delta: HashMap<String, (usize, usize)>,
}
impl Db {
    fn range(&self, pred: &str, src: Src) -> (usize, usize) {
        let len = self.rels[pred].tuples.len();
        let (dl, dh) = self.delta.get(pred).copied().unwrap_or((len, len));
        match src {
            Src::Full => (0, len),
            Src::Delta => (dl, dh),
            Src::Old => (0, dl),
        }
    }
    fn val(t: &Term, bind: &[Option<i64>]) -> i64 {
        match t {
            Term::Const(c) => *c,
            Term::Var(v) => bind[*v].expect("plan must bind variables before use"),
        }
    }
    fn run(
        &self,
        rule: &Rule,
        plan: &[Step],
        si: usize,
        bind: &mut Vec<Option<i64>>,
        out: &mut Vec<Vec<i64>>,
        work: &mut u64,
    ) {
        if si == plan.len() {
            out.push(rule.head.args.iter().map(|t| Self::val(t, bind)).collect());
            return;
        }
        let step = &plan[si];
        match (&step.kind, &rule.body[step.lit]) {
            (StepKind::Neq, Lit::Neq(a, b)) => {
                if Self::val(a, bind) != Self::val(b, bind) {
                    self.run(rule, plan, si + 1, bind, out, work);
                }
            }
            (StepKind::Neg, Lit::Neg(a)) => {
                let t: Vec<i64> = a.args.iter().map(|x| Self::val(x, bind)).collect();
                if !self.rels[&a.pred].set.contains(&t) {
                    self.run(rule, plan, si + 1, bind, out, work);
                }
            }
            (StepKind::Pos(src, cols), Lit::Pos(a)) => {
                let (lo, hi) = self.range(&a.pred, *src);
                let key: Vec<i64> = cols.iter().map(|&c| Self::val(&a.args[c], bind)).collect();
                for t in self.rels[&a.pred].candidates(cols, &key, lo, hi) {
                    *work += 1;
                    let (mut newly, mut ok) = (vec![], true);
                    for (c, arg) in a.args.iter().enumerate() {
                        match arg {
                            Term::Const(x) if t[c] != *x => ok = false,
                            Term::Var(v) => match bind[*v] {
                                Some(x) if x != t[c] => ok = false,
                                Some(_) => {}
                                None => {
                                    bind[*v] = Some(t[c]);
                                    newly.push(*v);
                                }
                            },
                            _ => {}
                        }
                        if !ok {
                            break;
                        }
                    }
                    if ok {
                        self.run(rule, plan, si + 1, bind, out, work);
                    }
                    for v in newly {
                        bind[v] = None;
                    }
                }
            }
            _ => unreachable!("plan step does not match literal"),
        }
    }
}
pub(crate) fn aggregate(rule: &Rule, rows: Vec<Vec<i64>>) -> Vec<Vec<i64>> {
    let (pos, kind) = rule.agg.unwrap();
    let mut groups: BTreeMap<Vec<i64>, BTreeSet<i64>> = BTreeMap::new();
    for mut r in rows {
        let v = r.remove(pos);
        groups.entry(r).or_default().insert(v); // DISTINCT values per group
    }
    groups
        .into_iter()
        .map(|(mut key, vals)| {
            let a = match kind {
                AggKind::Count => vals.len() as i64,
                AggKind::Min => *vals.iter().next().unwrap(),
                AggKind::Max => *vals.iter().next_back().unwrap(),
                AggKind::Sum => vals.iter().sum(),
            };
            key.insert(pos, a);
            key
        })
        .collect()
}
pub(crate) fn evaluate(prog: &Program, strata: &HashMap<String, usize>, mode: Mode) -> Out {
    let mut db = Db {
        rels: HashMap::new(),
        delta: HashMap::new(),
    };
    let note = |p: &str, db: &mut Db| {
        db.rels.entry(p.to_string()).or_default();
    };
    for r in &prog.rules {
        note(&r.head.pred, &mut db);
        for l in &r.body {
            if let Lit::Pos(a) | Lit::Neg(a) = l {
                note(&a.pred, &mut db);
            }
        }
    }
    for (p, t) in &prog.facts {
        note(p, &mut db);
        db.rels.get_mut(p).unwrap().insert(t.clone());
    }
    let st = |p: &str| strata.get(p).copied().unwrap_or(0);
    // plans for every rule, and for every recursive positive atom when semi-naive; they decide the indexes
    let mut plans: HashMap<(usize, Option<usize>), Vec<Step>> = HashMap::new();
    for (ri, r) in prog.rules.iter().enumerate() {
        plans.insert((ri, None), make_plan(r, None));
        if r.agg.is_none() {
            for (j, l) in r.body.iter().enumerate() {
                if matches!(l, Lit::Pos(a) if st(&a.pred) == st(&r.head.pred)) {
                    plans.insert((ri, Some(j)), make_plan(r, Some(j)));
                }
            }
        }
    }
    let mut indexes = BTreeSet::new();
    for ((ri, _), plan) in &plans {
        for s in plan {
            if let (StepKind::Pos(_, cols), Lit::Pos(a)) = (&s.kind, &prog.rules[*ri].body[s.lit])
                && !cols.is_empty()
            {
                db.rels.get_mut(&a.pred).unwrap().ensure_index(cols);
                indexes.insert((a.pred.clone(), cols.clone()));
            }
        }
    }
    let mut stats = Stats::default();
    let max_s = prog
        .rules
        .iter()
        .map(|r| st(&r.head.pred))
        .max()
        .unwrap_or(0);
    for s in 0..=max_s {
        let rules: Vec<usize> = (0..prog.rules.len())
            .filter(|&i| st(&prog.rules[i].head.pred) == s)
            .collect();
        let stratum_preds: HashSet<String> = rules
            .iter()
            .map(|&i| prog.rules[i].head.pred.clone())
            .collect();
        let mut round = 0;
        loop {
            round += 1;
            stats.iterations += 1;
            let mut buf: Vec<(String, Vec<i64>)> = vec![];
            for &ri in &rules {
                let r = &prog.rules[ri];
                let variants: Vec<Option<usize>> =
                    if round == 1 || mode == Mode::Naive || r.agg.is_some() {
                        if round > 1 && mode == Mode::SemiNaive {
                            continue; // aggregates never re-fire: their inputs are in lower strata
                        }
                        vec![None]
                    } else {
                        r.body
                        .iter()
                        .enumerate()
                        .filter(
                            |(_, l)| matches!(l, Lit::Pos(a) if stratum_preds.contains(&a.pred)),
                        )
                        .map(|(j, _)| Some(j))
                        .collect()
                    };
                for v in variants {
                    let mut rows = vec![];
                    let mut bind = vec![None; r.nvars];
                    db.run(
                        r,
                        &plans[&(ri, v)],
                        0,
                        &mut bind,
                        &mut rows,
                        &mut stats.work,
                    );
                    let rows = if r.agg.is_some() {
                        aggregate(r, rows)
                    } else {
                        rows
                    };
                    buf.extend(rows.into_iter().map(|t| (r.head.pred.clone(), t)));
                }
            }
            let before: HashMap<String, usize> = stratum_preds
                .iter()
                .map(|p| (p.clone(), db.rels[p].tuples.len()))
                .collect();
            let mut new = 0;
            for (p, t) in buf {
                if db.rels.get_mut(&p).unwrap().insert(t) {
                    new += 1;
                }
            }
            stats.derived += new;
            for p in &stratum_preds {
                db.delta
                    .insert(p.clone(), (before[p], db.rels[p].tuples.len()));
            }
            if new == 0 {
                break;
            }
        }
        for p in &stratum_preds {
            db.delta.remove(p);
        }
    }
    Out {
        rels: db
            .rels
            .iter()
            .map(|(k, v)| (k.clone(), v.tuples.iter().cloned().collect()))
            .collect(),
        stats,
        indexes: indexes.into_iter().collect(),
    }
}
pub(crate) fn run_program(src: &str, mode: Mode) -> Result<(Program, Out), String> {
    let prog = parse(src)?;
    let strata = stratify(&prog)?;
    let out = evaluate(&prog, &strata, mode);
    Ok((prog, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_count_distinct_values_per_group() {
        let (p, o) = run_program(
            "e(1,5). e(1,5). e(1,6). e(2,7). n(X, count(Y)) :- e(X,Y).",
            Mode::Naive,
        )
        .unwrap();
        assert_eq!(p.rules.len(), 1);
        let n: Vec<_> = o.rels["n"].iter().cloned().collect();
        assert_eq!(n, [vec![1, 2], vec![2, 1]]);
    }

    #[test]
    fn both_modes_reach_the_same_fixpoint_and_semi_naive_reads_less() {
        let src = "e(1,2). e(2,3). e(3,4). e(4,5). t(X,Y) :- e(X,Y). t(X,Z) :- t(X,Y), e(Y,Z).";
        let (_, naive) = run_program(src, Mode::Naive).unwrap();
        let (_, semi) = run_program(src, Mode::SemiNaive).unwrap();
        assert_eq!(naive.rels, semi.rels);
        assert_eq!(semi.rels["t"].len(), 10);
        assert!(semi.stats.work < naive.stats.work);
    }
}
