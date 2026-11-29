//! The big differential check: every pass, and the pipeline, on 1500 random programs with 3 inputs each. The
//! result must match the original exactly, except that a trap only has to stay a trap.

use std::fmt::Write as _;

use crate::bounds::hoist_checks;
use crate::cfg::{dom_info, find_loops};
use crate::checks::generate::{Rng, gen_body, random_inputs};
use crate::front::lower;
use crate::interp::{Fail, interp, same};
use crate::ir::Func;
use crate::licm::licm;
use crate::strength::{dce, strength_reduce};
use crate::unroll::unroll;

#[derive(Default)]
struct Totals {
    applied: usize,
    insns: u64,
    cost: u64,
    runs: u64,
}
/// Every pass and the pipeline on 1500 random programs x 3 inputs, with the table of rewrites and savings.
pub fn verify_passes() -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- 1500 random programs x 3 inputs: every pass preserves behaviour"
    )
    .unwrap();
    type Pass = fn(&mut Func) -> usize;
    fn pipeline(f: &mut Func) -> usize {
        let a = licm(f) + strength_reduce(f) + hoist_checks(f) + unroll(f);
        a + licm(f) + dce(f)
    }
    fn sr_dce(f: &mut Func) -> usize {
        let n = strength_reduce(f);
        n + dce(f)
    }
    fn unroll_dce(f: &mut Func) -> usize {
        unroll(f) + dce(f)
    }
    let passes: [(&str, Pass); 6] = [
        ("licm", licm),
        ("strength reduce", sr_dce),
        ("bounds hoist", hoist_checks),
        ("unroll x4", unroll_dce),
        ("pipeline", pipeline),
        ("dce only", dce),
    ];
    let mut tot: Vec<Totals> = passes.iter().map(|_| Totals::default()).collect();
    let (mut base, mut loops_seen, mut traps, mut multi_loops) =
        (Totals::default(), 0usize, 0usize, 0usize);
    for seed in 0..1500u64 {
        let mut r = Rng::new(0xFACE_FEED ^ (seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let n = 2 + r.below(3) as usize;
        let prog = gen_body(&mut r, &[], n, 0);
        let f0 = lower(&prog);
        let cfg = dom_info(&f0.succ_lists());
        for b in 0..f0.blocks.len() {
            assert!(cfg.reachable(b), "front end produced an unreachable block");
        }
        let loops = find_loops(&f0, &cfg);
        for l in &loops {
            assert!(
                l.body.iter().all(|&b| cfg.dominates(l.header, b)),
                "header must dominate its natural loop"
            );
        }
        loops_seen += loops.len();
        multi_loops += (loops.len() > 1) as usize;
        let transformed: Vec<(Func, usize)> = passes
            .iter()
            .map(|(_, p)| {
                let mut g = f0.clone();
                let k = p(&mut g);
                (g, k)
            })
            .collect();
        for _ in 0..3 {
            let (regs, mem) = random_inputs(&mut r);
            let (o0, i0, c0) = interp(&f0, &regs, &mem);
            assert!(
                !matches!(o0, Err(Fail::Ub | Fail::Fuel)),
                "generated program must not hit UB or run out of fuel: {o0:?}"
            );
            let trapped = o0.is_err();
            traps += trapped as usize;
            if !trapped {
                base.insns += i0;
                base.cost += c0;
                base.runs += 1;
            }
            for (t, (g, k)) in tot.iter_mut().zip(&transformed) {
                let (o1, i1, c1) = interp(g, &regs, &mem);
                assert!(
                    same(&o0, &o1),
                    "behaviour changed (seed {seed})\n original: {o0:?}\n transformed: {o1:?}\n{}",
                    g.dump()
                );
                if !trapped {
                    t.insns += i1;
                    t.cost += c1;
                    t.runs += 1;
                }
                t.applied += *k;
            }
        }
    }
    writeln!(out, "   {loops_seen} natural loops found ({multi_loops} programs with several), {traps} trapping runs (traps must stay traps)").unwrap();
    writeln!(
        out,
        "   {:<16} {:>9} {:>14} {:>14} {:>9}",
        "pass", "rewrites", "dyn insns", "weighted cost", "saved"
    )
    .unwrap();
    writeln!(
        out,
        "   {:<16} {:>9} {:>14} {:>14}",
        "baseline", "-", base.insns, base.cost
    )
    .unwrap();
    for ((name, _), t) in passes.iter().zip(&tot) {
        // only non-trapping runs are summed, so the baseline for the saving is the same set
        let pct = 100.0 * (base.cost as f64 - t.cost as f64) / base.cost as f64;
        writeln!(
            out,
            "   {:<16} {:>9} {:>14} {:>14} {:>8.1}%",
            name, t.applied, t.insns, t.cost, pct
        )
        .unwrap();
        assert!(t.runs == base.runs);
    }
    assert!(
        traps > 100 && base.runs > 2000,
        "need both trapping and non-trapping runs, got {traps} and {}",
        base.runs
    );
    for ((name, _), t) in passes.iter().zip(&tot) {
        if *name != "dce only" {
            assert!(t.applied > 0, "{name} never fired: generator too weak");
        }
        assert!(
            t.cost <= base.cost + base.cost / 50,
            "{name} made programs slower"
        );
    }
    let p = &tot[4];
    assert!(p.cost < base.cost && p.insns < base.insns);
    out
}
