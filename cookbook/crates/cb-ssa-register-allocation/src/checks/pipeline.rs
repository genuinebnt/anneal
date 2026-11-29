//! The whole-pipeline differential check: compile one function through every stage and run each stage's output on
//! the same inputs. AST == IR == SSA == optimised == phi-lowered == machine code, for K = 3 to 6 and both allocators.

use crate::dom::{check_dominators, compute_dom};
use crate::interp::interp;
use crate::ir::Func;
use crate::machine::{MInst, emit_machine, run_machine};
use crate::opt::{OptStats, optimise};
use crate::out_of_ssa::{CORRECT, LowerStats, lower_phis};
use crate::regalloc::{Strategy, allocate, check_allocation};
use crate::ssa::{check_ssa, to_ssa};

/// What one compilation counted. The arrays are indexed `[K - 3][strategy]`, strategy 0 being graph colouring and 1
/// linear scan.
#[derive(Default)]
pub struct Report {
    /// Phis inserted by SSA construction.
    pub phis: usize,
    /// Definitions in the SSA form.
    pub ssa_defs: usize,
    /// What the optimiser did.
    pub opt: OptStats,
    /// What out-of-SSA did.
    pub lower: LowerStats,
    /// Instructions before the optimiser.
    pub insts_before: usize,
    /// Instructions after it.
    pub insts_after: usize,
    /// Variables spilled to the stack.
    pub spills: [[usize; 2]; 4],
    /// Static machine instructions.
    pub code_size: [[usize; 2]; 4],
    /// Loads and stores (`ld` + `st`).
    pub mem_ops: [[usize; 2]; 4],
    /// Moves left out because both sides got the same register.
    pub elided: [[usize; 2]; 4],
}

/// Compiles `f0` through every stage and runs each stage on `inputs`; `expected` gives the right answers.
pub(crate) fn compile_and_check(
    f0: &Func,
    inputs: &[Vec<i64>],
    expected: &dyn Fn(&[i64]) -> i64,
) -> Report {
    let mut r = Report::default();
    let want: Vec<i64> = inputs.iter().map(|a| expected(a)).collect();
    let agree = |f: &Func, what: &str| {
        for (a, w) in inputs.iter().zip(&want) {
            assert_eq!(interp(f, a), *w, "{what} disagrees on {a:?}");
        }
    };
    agree(f0, "pre-SSA IR");
    let dom = compute_dom(f0);
    check_dominators(f0, &dom);
    let mut ssa = f0.clone();
    r.phis = to_ssa(&mut ssa, &dom);
    r.ssa_defs = check_ssa(&ssa);
    agree(&ssa, "SSA");
    let mut opt = ssa.clone();
    r.insts_before = opt.count_insts();
    r.opt = optimise(&mut opt);
    r.insts_after = opt.count_insts();
    check_ssa(&opt);
    agree(&opt, "optimised SSA");
    let mut low = opt.clone();
    r.lower = lower_phis(&mut low, CORRECT);
    assert!(low.blocks.iter().all(|b| b.phis.is_empty()));
    agree(&low, "phi-lowered IR");
    for k in 3..=6 {
        for (si, strat) in [Strategy::GraphColouring, Strategy::LinearScan]
            .into_iter()
            .enumerate()
        {
            let a = allocate(&low, k, strat);
            check_allocation(&a, k);
            agree(&a.func, "spilled IR");
            let m = emit_machine(&a, k);
            for (args, w) in inputs.iter().zip(&want) {
                assert_eq!(
                    run_machine(&m, args),
                    *w,
                    "machine code ({strat:?}, K={k}) disagrees on {args:?}"
                );
            }
            r.spills[k - 3][si] += a.spilled;
            r.code_size[k - 3][si] += m.insts.len();
            r.mem_ops[k - 3][si] += m
                .insts
                .iter()
                .filter(|i| matches!(i, MInst::Ld(..) | MInst::St(..)))
                .count();
            r.elided[k - 3][si] += m.elided_moves;
        }
    }
    r
}
