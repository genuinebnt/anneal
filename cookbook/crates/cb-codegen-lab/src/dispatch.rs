//! Static dispatch, dynamic dispatch and an enum, over the same shapes.
//!
//! - **Generic (`fn total<S: Shape>`)**: the compiler writes one copy per type. A call is a known address, so it can be
//!   inlined and the loop around it vectorized. Cost: code size, and one concrete type per container.
//! - **Trait object (`Box<dyn Shape>`)**: one copy of the code; each call reads the method's address from a table and
//!   jumps to it. The compiler cannot see through the call. Cost: an indirect call per element, a pointer to chase, and
//!   a branch the CPU must predict. Benefit: a container of mixed types, and code that does not grow.
//! - **Enum**: all variants are known, so the compiler can inline each arm. Cost: every variant has the size of the
//!   largest, and adding a variant means editing every `match`.

include!("../snippets/dispatch.rs");

/// `n` shapes whose kinds follow a seeded random sequence (so the CPU cannot learn the pattern).
pub fn mixed(n: usize, seed: u64) -> Vec<Any> {
    let mut r = perf_measure::rng::Rng(seed);
    (0..n)
        .map(|_| {
            let (a, b) = (1 + r.below(1000) as u32, 1 + r.below(1000) as u32);
            match r.below(3) {
                0 => Any::Square(Square(a)),
                1 => Any::Rect(Rect(a, b)),
                _ => Any::Tri(Tri(a, b)),
            }
        })
        .collect()
}

pub fn boxed(v: &[Any]) -> Vec<Box<dyn Shape>> {
    v.iter()
        .map(|s| -> Box<dyn Shape> {
            match s {
                Any::Square(x) => Box::new(Square(x.0)),
                Any::Rect(x) => Box::new(Rect(x.0, x.1)),
                Any::Tri(x) => Box::new(Tri(x.0, x.1)),
            }
        })
        .collect()
}

/// The same shapes, grouped by kind. The data and the answer are unchanged; only the order is.
pub fn grouped(v: &[Any]) -> Vec<Any> {
    let kind = |a: &Any| match a {
        Any::Square(_) => 0,
        Any::Rect(_) => 1,
        Any::Tri(_) => 2,
    };
    let mut out: Vec<Any> = v
        .iter()
        .map(|s| match s {
            Any::Square(x) => Any::Square(Square(x.0)),
            Any::Rect(x) => Any::Rect(Rect(x.0, x.1)),
            Any::Tri(x) => Any::Tri(Tri(x.0, x.1)),
        })
        .collect();
    out.sort_by_key(kind);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts_for;

    fn reference(v: &[Any]) -> u64 {
        v.iter()
            .map(|s| match s {
                Any::Square(x) => x.0 as u64 * x.0 as u64,
                Any::Rect(x) => x.0 as u64 * x.1 as u64,
                Any::Tri(x) => x.0 as u64 * x.1 as u64 / 2,
            })
            .sum()
    }

    #[test]
    fn every_dispatch_gives_the_same_total_for_every_order() {
        for (n, seed) in [(0, 1), (1, 2), (7, 3), (1000, 4), (50_000, 5)] {
            let v = mixed(n, seed);
            let want = reference(&v);
            assert_eq!(dsp_total_enum(&v), want);
            assert_eq!(dsp_total_dyn(&boxed(&v)), want);
            assert_eq!(dsp_total_enum(&grouped(&v)), want, "grouping must not change the answer");
            assert_eq!(dsp_total_dyn(&boxed(&grouped(&v))), want);
        }
        let squares: Vec<Square> = (1..=100).map(Square).collect();
        assert_eq!(dsp_total_square(&squares), (1..=100u64).map(|x| x * x).sum());
        assert_eq!(total_generic(&[Rect(3, 4), Rect(5, 6)]), 42);
    }

    #[test]
    fn the_assembly_shows_an_indirect_call_only_for_the_trait_object() {
        let f: std::collections::HashMap<_, _> = facts_for(include_str!("../snippets/dispatch.rs"), &["dsp_total_dyn", "dsp_total_enum", "dsp_total_square"]).into_iter().collect();
        // An indirect call names a register or a memory operand, such as `24(%rax)`, not a symbol.
        let indirect = |n: &str| f[n].calls.iter().any(|c| c.contains('(') || c.starts_with('x') || c.starts_with('r'));
        assert!(indirect("dsp_total_dyn"), "{:?}", f["dsp_total_dyn"].calls);
        assert!(f["dsp_total_enum"].calls.is_empty() && f["dsp_total_square"].calls.is_empty());
        // One concrete type lets the compiler vectorize; a trait object and a three-way match do not.
        assert!(f["dsp_total_square"].simd);
        assert!(!f["dsp_total_dyn"].simd);
    }

    /// The order of the data matters more than the dispatch mechanism. With kinds in random order the CPU cannot predict
    /// which arm or which method comes next; grouped, it can. Margins are wide: the measured gap is about 5x.
    #[test]
    fn unpredictable_kinds_cost_more_than_the_choice_between_enum_and_trait_object() {
        use perf_measure::harness::{Config, bench};
        let cfg = Config::quick();
        let mix = mixed(300_000, 9);
        let grp = grouped(&mix);
        let t = |f: &dyn Fn() -> u64| bench(&cfg, f).summary().median;
        let (mixed_t, grouped_t) = (t(&|| dsp_total_enum(&mix)), t(&|| dsp_total_enum(&grp)));
        assert!(mixed_t > 1.5 * grouped_t, "mixed {mixed_t:.0} ns vs grouped {grouped_t:.0} ns");
        let squares: Vec<Square> = (0..300_000u32).map(|i| Square(1 + i % 1000)).collect();
        let one: Vec<Box<dyn Shape>> = squares.iter().map(|s| Box::new(Square(s.0)) as Box<dyn Shape>).collect();
        let (generic_t, dyn_t) = (t(&|| dsp_total_square(&squares)), t(&|| dsp_total_dyn(&one)));
        assert!(dyn_t > 2.0 * generic_t, "dyn {dyn_t:.0} ns vs generic {generic_t:.0} ns");
    }
}
