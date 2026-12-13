//! Checks for section 2: completion of the three group axioms gives the known ten-rule system, its normal forms keep
//! their meaning in the concrete group S3, commutativity cannot be oriented, and a small non-confluent system is
//! repaired by completion.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::checks::Rng;
use crate::parser::{Parser, parse_one};
use crate::rewrite::{Rule, canon_pair, complete, confluent, group_prec, lpo_gt, nf, rule_text};
use crate::terms::T::{F, V};
use crate::terms::{T, app, atom, show};
use crate::unify::{Sub, subst1};

// concrete S3 as the semantic oracle
type Perm = [usize; 3];
fn compose(a: Perm, b: Perm) -> Perm {
    [a[b[0]], a[b[1]], a[b[2]]]
}
fn inverse(a: Perm) -> Perm {
    let mut r = [0; 3];
    for i in 0..3 {
        r[a[i]] = i;
    }
    r
}
fn eval_group(t: &T, env: &[Perm; 3]) -> Perm {
    match t {
        V(v) => env[*v],
        F(f, a) => match (f.as_str(), a.len()) {
            ("e", 0) => [0, 1, 2],
            ("i", 1) => inverse(eval_group(&a[0], env)),
            ("mul", 2) => compose(eval_group(&a[0], env), eval_group(&a[1], env)),
            _ => panic!("bad group term"),
        },
    }
}
fn rand_group_term(rng: &mut Rng, depth: u32) -> T {
    if depth == 0 || rng.chance(20) {
        return if rng.chance(75) {
            V(rng.below(3) as usize)
        } else {
            atom("e")
        };
    }
    if rng.chance(25) {
        app("i", vec![rand_group_term(rng, depth - 1)])
    } else {
        app(
            "mul",
            vec![
                rand_group_term(rng, depth - 1),
                rand_group_term(rng, depth - 1),
            ],
        )
    }
}
pub(crate) fn check_group_completion(rng: &mut Rng) -> String {
    let mut out = String::new();
    let eq = |s: &str| {
        let F(_, a) = parse_one(s) else {
            panic!("equation expected")
        };
        canon_pair(&a[0], &a[1])
    };
    let axioms = [
        eq("mul(e,X) = X"),
        eq("mul(i(X),X) = e"),
        eq("mul(mul(X,Y),Z) = mul(X,mul(Y,Z))"),
    ];
    let rules = complete(&axioms, &group_prec()).expect("group axioms must complete");
    let mut got: Vec<String> = rules.iter().map(rule_text).collect();
    got.sort();
    let known = [
        "mul(e,_0) -> _0",
        "mul(i(_0),_0) -> e",
        "mul(mul(_0,_1),_2) -> mul(_0,mul(_1,_2))",
        "mul(i(_0),mul(_0,_1)) -> _1",
        "i(e) -> e",
        "mul(_0,e) -> _0",
        "i(i(_0)) -> _0",
        "mul(_0,i(_0)) -> e",
        "mul(_0,mul(i(_0),_1)) -> _1",
        "i(mul(_0,_1)) -> mul(i(_1),i(_0))",
    ];
    let mut want: Vec<String> = known.iter().map(|s| rule_text(&parse_rule(s))).collect();
    want.sort();
    writeln!(
        out,
        "  completed the 3 group axioms into {} rules:",
        rules.len()
    )
    .unwrap();
    for r in &got {
        writeln!(out, "    {r}").unwrap();
    }
    assert_eq!(
        got, want,
        "completion must reproduce the classic ten-rule system"
    );
    assert!(
        rules.iter().all(|r| lpo_gt(&r.l, &r.r, &group_prec())),
        "every rule decreases in the LPO, so the system terminates"
    );
    assert!(
        confluent(&rules),
        "all critical pairs of the result are joinable"
    );
    // semantics: normal forms agree with S3 evaluation, and equal normal forms imply equality in S3
    let perms: [Perm; 6] = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let envs: Vec<[Perm; 3]> = (0..216)
        .map(|c| [perms[c % 6], perms[c / 6 % 6], perms[c / 36]])
        .collect();
    let (mut shrunk, mut equal_nf) = (0, 0);
    for _ in 0..400 {
        let (s, t) = (rand_group_term(rng, 4), rand_group_term(rng, 4));
        let (ns, nt) = (nf(&s, &rules), nf(&t, &rules));
        assert_eq!(nf(&ns, &rules), ns, "normal form is stable");
        for env in &envs {
            assert_eq!(
                eval_group(&s, env),
                eval_group(&ns, env),
                "rewriting must preserve meaning: {} vs {}",
                show(&s),
                show(&ns)
            );
        }
        if ns == nt {
            equal_nf += 1;
            assert!(envs.iter().all(|e| eval_group(&s, e) == eval_group(&t, e)));
        }
        if show(&ns).len() < show(&s).len() {
            shrunk += 1;
        }
    }
    // also: terms that are provably equal but syntactically different now have equal normal forms
    let (l, r) = (
        parse_one("i(mul(X,mul(Y,i(X))))"),
        parse_one("mul(X,mul(i(Y),i(X)))"),
    );
    assert_eq!(nf(&l, &rules), nf(&r, &rules));
    writeln!(
        out, "  400 random terms: normal forms preserve meaning in S3 for all 216 assignments ({shrunk} got smaller, {equal_nf} random pairs had equal normal forms)"
    ).unwrap();
    // commutativity cannot be oriented by any reduction order
    let comm = eq("mul(X,Y) = mul(Y,X)");
    let r = complete(&[comm], &group_prec());
    writeln!(out, "  completion of commutativity: {:?}", r.as_ref().err()).unwrap();
    assert!(r.is_err());
    // a non-confluent system gains the rule that joins its critical pair
    let prec: HashMap<String, usize> = [("f", 2), ("a", 1), ("b", 1), ("c", 0)]
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .collect();
    let start = [
        Rule {
            l: parse_one("f(a)"),
            r: parse_one("b"),
        },
        Rule {
            l: parse_one("a"),
            r: parse_one("c"),
        },
    ];
    assert!(!confluent(&start));
    let done = complete(
        &start
            .iter()
            .map(|r| (r.l.clone(), r.r.clone()))
            .collect::<Vec<_>>(),
        &prec,
    )
    .unwrap();
    writeln!(
        out,
        "  {{f(a)->b, a->c}} is not confluent (f(c) vs b); completion yields {:?}",
        done.iter().map(rule_text).collect::<Vec<_>>()
    )
    .unwrap();
    assert!(confluent(&done));
    out
}

fn parse_rule(s: &str) -> Rule {
    let (l, r) = s.split_once("->").unwrap();
    // variables are written _0,_1: parse them as Prolog variables named _0,_1 ... (anonymous would differ), so map names by hand
    let fix = |x: &str| {
        let mut x = x.trim().to_string();
        for i in (0..4).rev() {
            x = x.replace(&format!("_{i}"), &format!("V{i}"));
        }
        let mut p = Parser::new(&x);
        let t = p.term(9);
        // variables were numbered by first occurrence per parse; renumber by the digit in their name instead
        let names = p.order.clone();
        let m: Sub = names
            .iter()
            .map(|n| (p.names[n], V(n[1..].parse::<usize>().unwrap())))
            .collect();
        subst1(&t, &m)
    };
    Rule {
        l: fix(l),
        r: fix(r),
    }
}
