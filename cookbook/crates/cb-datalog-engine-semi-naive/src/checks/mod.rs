//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all and prints
//! what they found. Each panics with a clear message when something is wrong.

mod oracle; // the brute-force reference

use std::collections::{BTreeSet, HashMap};

use crate::checks::oracle::oracle;
use crate::corpus::{ACL, DOM, PRICES, PTS, Rng, SG, TC, gen_program};
use crate::eval::{Mode, Out, evaluate, run_program};
use crate::magic::{magic_rewrite, matches_goal};
use crate::parser::parse;
use crate::program::{Atom, Lit, Program, Term};
use crate::stratify::stratify;

fn has(p: &Program, out: &Out, pred: &str, args: &[&str]) -> bool {
    let t: Vec<i64> = args
        .iter()
        .map(|a| {
            a.parse::<i64>().unwrap_or_else(|_| {
                *p.names
                    .ids
                    .get(*a)
                    .unwrap_or_else(|| panic!("unknown symbol {a}"))
            })
        })
        .collect();
    out.rels.get(pred).is_some_and(|s| s.contains(&t))
}
fn size(out: &Out, pred: &str) -> usize {
    out.rels.get(pred).map_or(0, |s| s.len())
}

/// What the worked programs produced.
#[derive(Debug, Clone)]
pub struct Examples {
    /// Facts of `path` in the transitive closure, and the rounds it took.
    pub path_facts: usize,
    pub path_rounds: usize,
    /// The indexes the transitive closure built: (predicate, key columns).
    pub path_indexes: Vec<(String, Vec<usize>)>,
    pub sg_facts: usize,
    pub pts_facts: usize,
}

/// The five worked programs, each with asserted answers.
pub fn examples() -> Examples {
    let (p, o) = run_program(TC, Mode::SemiNaive).unwrap();
    assert_eq!(size(&o, "path"), 13);
    assert!(
        has(&p, &o, "path", &["3", "3"])
            && !has(&p, &o, "path", &["1", "1"])
            && !has(&p, &o, "path", &["5", "1"])
    );
    let (path_facts, path_rounds, path_indexes) = (size(&o, "path"), o.stats.iterations, o.indexes);

    let (p, o) = run_program(SG, Mode::SemiNaive).unwrap();
    assert!(
        has(&p, &o, "sg", &["frank", "gina"])
            && has(&p, &o, "sg", &["bob", "carol"])
            && !has(&p, &o, "sg", &["frank", "erin"])
    );
    let sg_facts = size(&o, "sg");

    let (p, o) = run_program(PTS, Mode::SemiNaive).unwrap();
    assert!(
        has(&p, &o, "pts", &["e", "o1"])
            && has(&p, &o, "pts", &["g", "o1"])
            && !has(&p, &o, "pts", &["g", "o2"])
    );
    let pts_facts = size(&o, "pts");

    let (p, o) = run_program(ACL, Mode::SemiNaive).unwrap();
    assert!(
        has(&p, &o, "n_allowed", &["alice", "3"])
            && has(&p, &o, "n_allowed", &["carol", "2"])
            && has(&p, &o, "n_allowed", &["bob", "3"])
    );
    assert!(
        !has(&p, &o, "allowed", &["carol", "repo_write"])
            && has(&p, &o, "allowed", &["carol", "vpn"])
    );

    let (p, o) = run_program(PRICES, Mode::SemiNaive).unwrap();
    assert!(has(&p, &o, "cheapest", &["widget", "25"]) && has(&p, &o, "nsup", &["gadget", "2"]));
    assert!(
        has(&p, &o, "best", &["widget", "bolt"]) && size(&o, "best") == 3,
        "ties keep both suppliers"
    );
    Examples {
        path_facts,
        path_rounds,
        path_indexes,
        sg_facts,
        pts_facts,
    }
}

/// How many random rings [`rejections`] builds.
pub const RINGS: usize = 100;

/// Bad programs are rejected for the right reason; a random ring is rejected iff it has a negative edge.
pub fn rejections() {
    let bad = [
        ("win(X) :- move(X,Y), not win(Y).", "not stratifiable"),
        ("p(X) :- q(X), not r(X). r(X) :- p(X).", "not stratifiable"),
        ("c(X, count(Y)) :- e(X,Y), c(Y,Z).", "not stratifiable"),
        ("p(X) :- not q(X).", "unsafe"),
        ("p(X,Y) :- q(X).", "unsafe"),
        ("p(X) :- q(X), X != Y.", "unsafe"),
        ("p(X). ", "ground"),
        ("p(1). p(1,2).", "arities"),
        ("p(X) :- q(X)", "expected"),
    ];
    for (src, why) in bad {
        let e = run_program(src, Mode::SemiNaive)
            .err()
            .unwrap_or_else(|| panic!("accepted bad program {src}"));
        assert!(
            e.contains(why),
            "`{src}` rejected for the wrong reason: {e}"
        );
    }
    let mut r = Rng::new(2024);
    for _ in 0..RINGS {
        let k = 2 + r.below(4) as usize;
        let neg: Vec<bool> = (0..k).map(|_| r.chance(35)).collect();
        let mut s = String::from("e2(1). e2(2).\n");
        for (i, &negated) in neg.iter().enumerate() {
            s += &format!(
                "p{i}(X) :- e2(X), {}p{}(X).\n",
                if negated { "not " } else { "" },
                (i + 1) % k
            );
        }
        let res = run_program(&s, Mode::SemiNaive);
        assert_eq!(
            res.is_err(),
            neg.iter().any(|&b| b),
            "ring {neg:?}: rejected iff a negative edge is on the cycle"
        );
    }
}

/// How many random programs [`random_programs`] checks.
pub const RANDOM_PROGRAMS: usize = 500;

/// What [`random_programs`] counted over all cases.
#[derive(Debug, Clone, Default)]
pub struct RandomPrograms {
    pub with_neg: usize,
    pub with_agg: usize,
    /// Facts the oracle derived, summed over the IDB predicates of every case.
    pub facts_out: usize,
    pub naive_rounds: usize,
    pub semi_rounds: usize,
    pub naive_work: u64,
    pub semi_work: u64,
    /// Goals the magic rewrite answered identically, and goals it could not rewrite.
    pub magic_ok: usize,
    pub magic_skipped: usize,
}

/// Random programs: naive == semi-naive == the brute-force oracle, and magic-set answers equal the filtered full ones.
pub fn random_programs() -> RandomPrograms {
    let mut r = Rng::new(0xDA7A_1042);
    let (mut naive_work, mut semi_work, mut naive_rounds, mut semi_rounds) =
        (0u64, 0u64, 0usize, 0usize);
    let (mut magic_ok, mut magic_skipped, mut with_neg, mut with_agg, mut facts_out) =
        (0, 0, 0, 0, 0usize);
    for case in 0..RANDOM_PROGRAMS {
        let (src, order) = gen_program(&mut r);
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("generator produced a bad program ({e}):\n{src}"));
        let strata = stratify(&prog)
            .unwrap_or_else(|e| panic!("generated program should stratify ({e}):\n{src}"));
        with_neg += prog
            .rules
            .iter()
            .any(|r| r.body.iter().any(|l| matches!(l, Lit::Neg(_)))) as usize;
        with_agg += prog.rules.iter().any(|r| r.agg.is_some()) as usize;
        let naive = evaluate(&prog, &strata, Mode::Naive);
        let semi = evaluate(&prog, &strata, Mode::SemiNaive);
        let want = oracle(&prog, &order);
        for p in &order {
            let w = want.get(p).cloned().unwrap_or_default();
            assert_eq!(
                naive.rels.get(p).cloned().unwrap_or_default(),
                w,
                "naive != oracle on {p} (case {case})\n{src}"
            );
            assert_eq!(
                semi.rels.get(p).cloned().unwrap_or_default(),
                w,
                "semi-naive != oracle on {p} (case {case})\n{src}"
            );
            facts_out += w.len();
        }
        naive_work += naive.stats.work;
        semi_work += semi.stats.work;
        naive_rounds += naive.stats.iterations;
        semi_rounds += semi.stats.iterations;
        // magic sets: goal on the last IDB predicate with a random binding pattern
        let last = order.last().unwrap().clone();
        if prog
            .rules
            .iter()
            .any(|r| r.head.pred == last && r.agg.is_some())
        {
            magic_skipped += 1;
            continue;
        }
        let args: Vec<Term> = (0..2)
            .map(|i| {
                if r.chance(50) {
                    Term::Const(r.below(DOM) as i64)
                } else {
                    Term::Var(i)
                }
            })
            .collect();
        let mut goal_prog = prog.clone();
        goal_prog.query = Some(Atom {
            pred: last.clone(),
            args,
        });
        match magic_rewrite(&goal_prog) {
            Err(_) => magic_skipped += 1,
            Ok((mp, adorned, _)) => {
                let ms = stratify(&mp).expect("magic program must stratify");
                let mo = evaluate(&mp, &ms, Mode::SemiNaive);
                let q = goal_prog.query.as_ref().unwrap();
                let got: BTreeSet<_> = mo
                    .rels
                    .get(&adorned)
                    .into_iter()
                    .flatten()
                    .filter(|t| matches_goal(t, q))
                    .cloned()
                    .collect();
                let want: BTreeSet<_> = semi.rels[&last]
                    .iter()
                    .filter(|t| matches_goal(t, q))
                    .cloned()
                    .collect();
                assert_eq!(
                    got, want,
                    "magic answers differ (case {case}), goal {q:?}\n{src}"
                );
                magic_ok += 1;
            }
        }
    }
    assert!(magic_ok > 50, "too few goals exercised the magic rewrite");
    assert!(
        semi_work <= naive_work,
        "semi-naive must never fetch more than naive"
    );
    RandomPrograms {
        with_neg,
        with_agg,
        facts_out,
        naive_rounds,
        semi_rounds,
        naive_work,
        semi_work,
        magic_ok,
        magic_skipped,
    }
}

fn chain_program(n: usize, linear: bool) -> String {
    let mut s: String = (1..n).map(|i| format!("edge({i},{}). ", i + 1)).collect();
    s += "path(X,Y) :- edge(X,Y). ";
    s += if linear {
        "path(X,Z) :- path(X,Y), edge(Y,Z)."
    } else {
        "path(X,Z) :- path(X,Y), path(Y,Z)."
    };
    s
}
/// One row of the chain table.
#[derive(Debug, Clone)]
pub struct ChainRow {
    /// "linear" or "non-linear".
    pub shape: &'static str,
    /// "Naive" or "SemiNaive".
    pub mode: String,
    pub rounds: usize,
    pub work: u64,
    pub derived: usize,
}

/// What [`work_saved`] measured: the chain table, then the magic-set run on a goal.
#[derive(Debug, Clone)]
pub struct WorkSaved {
    pub rows: Vec<ChainRow>,
    pub adornment: String,
    pub answers: usize,
    pub derived_magic: usize,
    pub derived_full: usize,
    pub work_magic: u64,
    pub work_full: u64,
}

/// Work counters on an 80-node chain: semi-naive reads far fewer tuples, doubling needs fewer rounds, and magic sets
/// derive far fewer facts for a bound goal.
pub fn work_saved() -> WorkSaved {
    let mut rows = Vec::new();
    let mut results = HashMap::new();
    for linear in [true, false] {
        for mode in [Mode::Naive, Mode::SemiNaive] {
            let (_, o) = run_program(&chain_program(80, linear), mode).unwrap();
            assert_eq!(size(&o, "path"), 80 * 79 / 2);
            rows.push(ChainRow {
                shape: if linear { "linear" } else { "non-linear" },
                mode: format!("{mode:?}"),
                rounds: o.stats.iterations,
                work: o.stats.work,
                derived: o.stats.derived,
            });
            results.insert((linear, mode), o.stats);
        }
    }
    let (n, s) = (
        &results[&(true, Mode::Naive)],
        &results[&(true, Mode::SemiNaive)],
    );
    assert!(
        n.work > 10 * s.work,
        "semi-naive should read >10x fewer tuples on a long chain ({} vs {})",
        n.work,
        s.work
    );
    assert_eq!(n.derived, s.derived);
    assert!(
        results[&(false, Mode::SemiNaive)].iterations < s.iterations,
        "doubling (non-linear) needs fewer rounds: log n vs n"
    );

    // magic sets on two disjoint components: the goal only touches one
    let mut src = chain_program(80, true);
    src += " edge(101,102). edge(102,103). edge(103,104). edge(104,105). edge(105,106). edge(106,107). ?- path(70,X).";
    let prog = parse(&src).unwrap();
    let strata = stratify(&prog).unwrap();
    let full = evaluate(&prog, &strata, Mode::SemiNaive);
    let (mp, adorned, ad) = magic_rewrite(&prog).unwrap();
    let mo = evaluate(&mp, &stratify(&mp).unwrap(), Mode::SemiNaive);
    let q = prog.query.as_ref().unwrap();
    let want: BTreeSet<_> = full.rels["path"]
        .iter()
        .filter(|t| matches_goal(t, q))
        .collect();
    let got: BTreeSet<_> = mo.rels[&adorned]
        .iter()
        .filter(|t| matches_goal(t, q))
        .collect();
    assert_eq!(want, got);
    assert_eq!(got.len(), 10);
    assert!(
        mo.stats.derived * 10 < full.stats.derived,
        "magic must derive far fewer facts for a bound goal"
    );
    WorkSaved {
        rows,
        adornment: ad,
        answers: got.len(),
        derived_magic: mo.stats.derived,
        derived_full: full.stats.derived,
        work_magic: mo.stats.work,
        work_full: full.stats.work,
    }
}
