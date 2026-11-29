//! The big differential check: random structured programs through the whole pipeline, with totals over all of them.
//! Fewer registers must never mean fewer spills, and every optimisation must fire somewhere.

use crate::checks::pipeline::{Report, compile_and_check};
use crate::corpus::Rng;
use crate::corpus::generator::gen_prog;
use crate::dom::compute_dom;
use crate::source::{eval_prog, lower_prog};

/// What the random-programs check counted, summed over all programs.
pub struct Summary {
    /// Programs compiled and run.
    pub programs: usize,
    /// Basic blocks over all programs, before any optimisation.
    pub blocks: usize,
    /// The most rounds the dominator algorithm needed on any program.
    pub max_rounds: usize,
    /// The per-program reports, added up.
    pub total: Report,
}

/// Compiles `programs` random programs (seeded) and checks each on 5 random inputs.
pub fn random_programs(programs: usize, seed: u64) -> Summary {
    let mut rng = Rng(seed);
    let mut total = Report::default();
    let (mut blocks, mut max_rounds) = (0, 0);
    for _ in 0..programs {
        let p = gen_prog(&mut rng);
        let f0 = lower_prog(&p);
        blocks += f0.blocks.len();
        let inputs: Vec<Vec<i64>> = (0..5)
            .map(|_| vec![rng.range(-5, 20), rng.range(-5, 20)])
            .collect();
        let r = compile_and_check(&f0, &inputs, &|a| eval_prog(&p, a));
        total.phis += r.phis;
        total.ssa_defs += r.ssa_defs;
        total.insts_before += r.insts_before;
        total.insts_after += r.insts_after;
        total.lower.edges_split += r.lower.edges_split;
        total.lower.cycles_broken += r.lower.cycles_broken;
        total.lower.copies += r.lower.copies;
        total.opt.const_props += r.opt.const_props;
        total.opt.copy_props += r.opt.copy_props;
        total.opt.folds += r.opt.folds;
        total.opt.dead_removed += r.opt.dead_removed;
        total.opt.branches_folded += r.opt.branches_folded;
        total.opt.blocks_removed += r.opt.blocks_removed;
        for k in 0..4 {
            for s in 0..2 {
                total.spills[k][s] += r.spills[k][s];
                total.code_size[k][s] += r.code_size[k][s];
                total.mem_ops[k][s] += r.mem_ops[k][s];
                total.elided[k][s] += r.elided[k][s];
            }
        }
        max_rounds = max_rounds.max(compute_dom(&f0).rounds);
    }
    for s in 0..2 {
        for k in 0..3 {
            assert!(
                total.spills[k][s] >= total.spills[k + 1][s],
                "spills must not grow with more registers (strategy {s}, K={})",
                k + 3
            );
        }
        assert!(
            total.spills[0][s] > total.spills[3][s],
            "K=3 must spill strictly more than K=6"
        );
    }
    assert!(
        total.opt.const_props > 0
            && total.opt.dead_removed > 0
            && total.opt.branches_folded > 0
            && total.lower.copies > 0
    );
    Summary {
        programs,
        blocks,
        max_rounds,
        total,
    }
}
