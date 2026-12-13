//! Checks for section 1: the three unifiers agree on random pairs, and the answer is a MOST GENERAL unifier, checked
//! against every ground unifier built from a small universe. Plus the exponential family: an answer with 2^2001 tree
//! nodes, unified on a linear graph.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::checks::Rng;
use crate::rewrite::term_size;
use crate::terms::T::{F, V};
use crate::terms::{T, app, atom, show, vars_of};
use crate::unify::{Dag, Sub, apply_full, canon, mgu_mm, mgu_robinson, mgu_uf, subst1};

fn rand_term(rng: &mut Rng, depth: u32) -> T {
    if depth == 0 || rng.chance(25) {
        return if rng.chance(55) {
            V(rng.below(3) as usize)
        } else {
            atom(["a", "b"][rng.below(2) as usize])
        };
    }
    if rng.chance(45) {
        app("f", vec![rand_term(rng, depth - 1)])
    } else {
        app(
            "g",
            vec![rand_term(rng, depth - 1), rand_term(rng, depth - 1)],
        )
    }
}
/// Replace random subterms by random terms so that pairs are often (but not always) unifiable.
fn perturb(rng: &mut Rng, t: &T) -> T {
    match t {
        F(f, a) if !rng.chance(25) => F(f.clone(), a.iter().map(|x| perturb(rng, x)).collect()),
        _ => rand_term(rng, 2),
    }
}
fn ground_universe() -> Vec<T> {
    let d0 = [atom("a"), atom("b")];
    let mut u: Vec<T> = d0.to_vec();
    for x in &d0 {
        u.push(app("f", vec![x.clone()]));
    }
    for x in &d0 {
        for y in &d0 {
            u.push(app("g", vec![x.clone(), y.clone()]));
        }
    }
    u
}
pub(crate) fn check_unification(rng: &mut Rng) -> String {
    let mut out = String::new();
    let universe = ground_universe();
    let (mut unifiable, mut total, mut theta_checked) = (0, 0, 0u64);
    for _ in 0..1500 {
        let s = rand_term(rng, 3);
        let t = if rng.chance(55) {
            perturb(rng, &s)
        } else {
            rand_term(rng, 3)
        };
        total += 1;
        let results = [mgu_robinson(&s, &t), mgu_mm(&s, &t), mgu_uf(&s, &t)];
        assert!(
            results.iter().all(|r| r.is_some() == results[0].is_some()),
            "algorithms disagree on {} =? {}",
            show(&s),
            show(&t)
        );
        let mut vs = vec![];
        vars_of(&s, &mut vs);
        vars_of(&t, &mut vs);
        // enumerate every assignment of the (at most 3) variables to the 8 ground terms
        let assignments = universe.len().pow(vs.len() as u32);
        let theta_of = |code: usize| -> Sub {
            let mut c = code;
            vs.iter()
                .map(|v| {
                    let g = universe[c % universe.len()].clone();
                    c /= universe.len();
                    (*v, g)
                })
                .collect()
        };
        match &results[0] {
            None => {
                for code in 0..assignments {
                    let th = theta_of(code);
                    assert_ne!(
                        subst1(&s, &th),
                        subst1(&t, &th),
                        "no unifier reported but theta unifies {} and {}",
                        show(&s),
                        show(&t)
                    );
                    theta_checked += 1;
                }
            }
            Some(_) => {
                unifiable += 1;
                let canon_u: Vec<T> = results
                    .iter()
                    .map(|r| canon(&subst1(&s, r.as_ref().unwrap())))
                    .collect();
                assert!(
                    canon_u.iter().all(|u| *u == canon_u[0]),
                    "unified terms differ up to renaming"
                );
                for r in &results {
                    let sg = r.as_ref().unwrap();
                    let ap = |x: &T| apply_full(x, sg);
                    assert_eq!(ap(&s), ap(&t), "not a unifier");
                    assert!(
                        sg.iter().all(|(k, v)| apply_full(v, sg) == *v
                            && !{
                                let mut o = vec![];
                                vars_of(v, &mut o);
                                o.contains(k)
                            }),
                        "not idempotent"
                    );
                }
                let sg = results[0].as_ref().unwrap();
                for code in 0..assignments {
                    let th = theta_of(code);
                    theta_checked += 1;
                    if subst1(&s, &th) == subst1(&t, &th) {
                        for v in &vs {
                            assert_eq!(
                                subst1(&apply_full(&V(*v), sg), &th),
                                th[v],
                                "sigma is not most general for {} =? {}",
                                show(&s),
                                show(&t)
                            );
                        }
                    }
                }
            }
        }
    }
    writeln!(
        out, "  {total} random pairs ({unifiable} unifiable): 3 algorithms agree, mgu property checked against {theta_checked} ground substitutions"
    ).unwrap();
    out
}

/// f(x1, ..., xn) =? f(g(x0,x0), ..., g(x(n-1),x(n-1))): the INPUT has O(n) nodes but sigma(xn) written as a tree has 2^(n+1)-1 nodes.
/// A shared graph plus union-find only ever touches the O(n) input nodes, as long as nobody asks for the answer to be written out as a tree.
pub(crate) fn exponential_family() -> String {
    let mut out = String::new();
    let family = |n: usize| {
        (
            app("f", (1..=n).map(V).collect()),
            app("f", (0..n).map(|i| app("g", vec![V(i), V(i)])).collect()),
        )
    };
    // small n: the extracted answer really is exponential, and all three algorithms agree on it
    for n in [1usize, 4, 10] {
        let (a, b) = family(n);
        for sg in [mgu_robinson(&a, &b), mgu_mm(&a, &b), mgu_uf(&a, &b)] {
            let sg = sg.expect("the family is unifiable");
            assert_eq!(term_size(&sg[&n]), (1 << (n + 1)) - 1);
        }
    }
    let n = 2000; // sigma(x2000) has about 2^2001 tree nodes: it could never be built
    let (a, b) = family(n);
    let mut d = Dag {
        parent: vec![],
        kind: vec![],
    };
    let mut vars = HashMap::new();
    let (na, nb) = (d.build(&a, &mut vars), d.build(&b, &mut vars));
    let t0 = std::time::Instant::now();
    assert!(d.unify(na, nb) && d.acyclic());
    assert!(
        d.kind.len() <= 5 * n + 4,
        "the graph stays linear in n: {}",
        d.kind.len()
    );
    writeln!(
        out, "  exponential family, n = {n}: unified on a {}-node graph in {:?}; written as a tree the answer would have ~2^{} nodes",
        d.kind.len(),
        t0.elapsed(),
        n + 1
    ).unwrap();
    out
}
