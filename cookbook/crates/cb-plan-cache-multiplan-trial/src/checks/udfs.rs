//! Section 6: inlining keeps the value on 300 random UDF bodies; every call strategy returns the same matches; the
//! cost annotation moves the expensive UDF last.

use std::collections::HashMap;

use crate::catalog::{Rng, gen_db};
use crate::udf::{CALL_COST, E, UdfMode, eval, fold, size, substitute, udf_scan};

fn random_expr(r: &mut Rng, depth: u32) -> E {
    if depth == 0 || r.below(5) == 0 {
        return if r.below(2) == 0 {
            E::Arg
        } else {
            E::Const(r.below(20) as i64 - 5)
        };
    }
    let (a, b) = (
        Box::new(random_expr(r, depth - 1)),
        Box::new(random_expr(r, depth - 1)),
    );
    match r.below(4) {
        0 => E::Add(a, b),
        1 => E::Mul(a, b),
        2 => E::Mod(a, 1 + r.below(12) as i64),
        _ => E::Lt(a, b),
    }
}

pub fn section_udf() {
    println!("\n== 6. UDF optimisation: semantics, call strategies and cost annotation ==");
    let mut r = Rng::new(6);
    // (a) inlining preserves semantics on 300 random UDF bodies and arguments
    let mut shrunk = 0;
    for _ in 0..300 {
        let body = random_expr(&mut r, 4);
        let inner = random_expr(&mut r, 2); // the caller passes an expression, not only a column: udf(inner(c))
        let inlined = fold(&substitute(&body, &inner));
        shrunk += (size(&inlined) < size(&body) + size(&inner)) as usize;
        for _ in 0..50 {
            let c = r.below(200) as i64 - 50;
            assert_eq!(
                eval(&body, eval(&inner, c)),
                eval(&inlined, c),
                "inlining changed semantics of {body:?} on {inner:?}"
            );
        }
    }
    println!(
        "  inlining + constant folding preserved the value on 300 random bodies x 50 inputs ({shrunk} of 300 got smaller after folding)"
    );

    // (b) one realistic UDF over the table: bucket(c) = ((c * 7 + 3) % 11) < 4
    let db = gen_db(66);
    let body = E::Lt(
        Box::new(E::Mod(
            Box::new(E::Add(
                Box::new(E::Mul(Box::new(E::Arg), Box::new(E::Const(7)))),
                Box::new(E::Const(3)),
            )),
            11,
        )),
        Box::new(E::Const(4)),
    );
    let inlined = fold(&substitute(&body, &E::Arg));
    let (x, y) = (6000, 500);
    // Estimated per-conjunct (selectivity, cost): the UDF annotation says 20 per call; without annotation the optimizer assumes 1.
    let sel = [0.36, x as f64 / 10_000.0, y as f64 / 1000.0];
    let ordered = |cost: [f64; 3]| {
        let mut o = vec![0usize, 1, 2];
        o.sort_by(|&a, &b| {
            ((1.0 - sel[b]) / cost[b])
                .partial_cmp(&((1.0 - sel[a]) / cost[a]))
                .unwrap()
        });
        o
    };
    let (o_ann, o_none) = (ordered([CALL_COST, 1.0, 1.0]), ordered([1.0, 1.0, 1.0]));
    println!("  conjunct order with cost annotation {o_ann:?} (UDF last), without {o_none:?}");
    let reference = udf_scan(&db, &body, &inlined, UdfMode::Opaque, &[0, 1, 2], x, y);
    println!("  {:<28} {:>10} {:>12}", "strategy", "matches", "work");
    let mut works = HashMap::new();
    for (name, mode, order) in [
        ("opaque, UDF first (no cost)", UdfMode::Opaque, &o_none),
        ("opaque, annotated order", UdfMode::Opaque, &o_ann),
        ("inlined, annotated order", UdfMode::Inlined, &o_ann),
        ("batched 1024, annotated", UdfMode::Batched, &o_ann),
        ("memoised, annotated", UdfMode::Memoised, &o_ann),
        ("inlined, UDF first", UdfMode::Inlined, &o_none),
    ] {
        let (c, w) = udf_scan(&db, &body, &inlined, mode, order, x, y);
        println!("  {name:<28} {c:>10} {w:>12.0}");
        assert_eq!(c, reference.0, "{name}: result differs from the reference");
        works.insert(name, w);
    }
    assert!(
        works["opaque, annotated order"] < works["opaque, UDF first (no cost)"],
        "cost annotation must reorder the expensive UDF last"
    );
    assert!(works["inlined, annotated order"] < works["opaque, annotated order"]);
    assert!(
        works["memoised, annotated"] < works["opaque, annotated order"]
            && works["batched 1024, annotated"] < works["opaque, annotated order"]
    );
}
