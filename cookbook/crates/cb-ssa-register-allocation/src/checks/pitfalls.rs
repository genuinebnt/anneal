//! The parallel-copy sequentialiser on random copy sets, and the two out-of-SSA pitfalls: the swap problem and the
//! lost-copy problem, each shown to break the naive lowering and pass the correct one.

use crate::checks::pipeline::compile_and_check;
use crate::corpus::Rng;
use crate::dom::compute_dom;
use crate::interp::{interp, val};
use crate::ir::{BinOp, Block, Func, Inst, Opnd, Rhs, Term, Var};
use crate::opt::optimise;
use crate::out_of_ssa::{CORRECT, LowerOpts, lower_phis, sequentialise};
use crate::source::{Prog, Stmt, bin, c, eval_prog, lower_prog, v};
use crate::ssa::to_ssa;

/// Returns how many copy cycles needed a temporary.
pub fn test_sequentialiser() -> usize {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut cycles = 0;
    for _ in 0..2000 {
        let n = rng.range(1, 6) as usize;
        let mut dsts: Vec<usize> = (0..6).collect();
        for i in (1..dsts.len()).rev() {
            dsts.swap(i, rng.below(i as u64 + 1) as usize);
        }
        let copies: Vec<(Var, Opnd)> = dsts[..n]
            .iter()
            .map(|&d| {
                (
                    d,
                    if rng.chance(20) {
                        Opnd::Const(rng.range(-9, 9))
                    } else {
                        Opnd::Var(rng.below(6) as usize)
                    },
                )
            })
            .collect();
        let env: Vec<i64> = (0..8).map(|i| 100 + i * 7 + rng.range(0, 3)).collect();
        let mut parallel = env.clone();
        for &(d, s) in &copies {
            parallel[d] = val(&env, s);
        }
        let mut next = 6;
        let (seq, cyc) = sequentialise(copies, &mut || {
            next += 1;
            next - 1
        });
        cycles += cyc;
        let mut serial = env.clone();
        for (d, s) in seq {
            serial[d] = val(&serial, s);
        }
        assert_eq!(
            &serial[..6],
            &parallel[..6],
            "sequentialised copies differ from the parallel semantics"
        );
    }
    cycles
}

/// The swap problem: after copy propagation the loop header holds `a = phi(a0, b)`, `b = phi(b0, a)`.
fn swap_program() -> Prog {
    let (a, b, n, i, t) = (0, 1, 2, 3, 4);
    Prog {
        nparams: 3,
        nvars: 5,
        body: vec![
            Stmt::Assign(i, c(0)),
            Stmt::While(
                bin(BinOp::Lt, v(i), v(n)),
                vec![
                    Stmt::Assign(t, v(a)),
                    Stmt::Assign(a, v(b)),
                    Stmt::Assign(b, v(t)),
                    Stmt::Assign(i, bin(BinOp::Add, v(i), c(1))),
                ],
            ),
        ],
        ret: bin(BinOp::Add, v(a), bin(BinOp::Mul, v(b), c(10))),
    }
}

/// The lost-copy problem needs a do-while loop (the latch block both loops back and exits), built by hand:
/// b0: i=0; b1: t=i; i=i+1; c=i<n; br c b1 b2; b2: ret t.  Returns max(n-1, 0).
fn lost_copy_func() -> Func {
    let (n, i, t, cc) = (0, 1, 2, 3);
    let o = Opnd::Var;
    Func {
        blocks: vec![
            Block {
                phis: vec![],
                insts: vec![Inst::Def(i, Rhs::Copy(Opnd::Const(0)))],
                term: Term::Jump(1),
            },
            Block {
                phis: vec![],
                insts: vec![
                    Inst::Def(t, Rhs::Copy(o(i))),
                    Inst::Def(i, Rhs::Bin(BinOp::Add, o(i), Opnd::Const(1))),
                    Inst::Def(cc, Rhs::Bin(BinOp::Lt, o(i), o(n))),
                ],
                term: Term::Branch(o(cc), 1, 2),
            },
            Block {
                phis: vec![],
                insts: vec![],
                term: Term::Ret(o(t)),
            },
        ],
        params: vec![n],
        names: ["n", "i", "t", "c"].iter().map(|s| s.to_string()).collect(),
        orig: (0..4).collect(),
        nslots: 0,
    }
}

/// What the two out-of-SSA pitfalls showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pitfalls {
    /// Copy cycles the correct lowering broke with a temporary on the swap program.
    pub swap_cycles_broken: usize,
    /// Inputs (of 6) on which the naive in-order copies gave a wrong answer.
    pub swap_wrong: usize,
    /// Critical edges the correct lowering split on the lost-copy program.
    pub lost_copy_edges_split: usize,
    /// Inputs on which copies at the end of the block gave a wrong answer.
    pub lost_copy_wrong: usize,
    /// Inputs the lost-copy program ran on.
    pub lost_copy_inputs: usize,
}

pub fn test_out_of_ssa_pitfalls() -> Pitfalls {
    // Swap problem.
    let p = swap_program();
    let f0 = lower_prog(&p);
    let (mut opt, dom) = (f0.clone(), compute_dom(&f0));
    to_ssa(&mut opt, &dom);
    optimise(&mut opt);
    let inputs: Vec<Vec<i64>> = (0..6).map(|n| vec![3, 8, n]).collect();
    let (mut good, mut naive) = (opt.clone(), opt.clone());
    let gs = lower_phis(&mut good, CORRECT);
    lower_phis(
        &mut naive,
        LowerOpts {
            split_critical: true,
            parallel: false,
        },
    );
    let wrong = inputs
        .iter()
        .filter(|a| interp(&naive, a) != eval_prog(&p, a))
        .count();
    inputs
        .iter()
        .for_each(|a| assert_eq!(interp(&good, a), eval_prog(&p, a)));
    assert!(gs.cycles_broken >= 1, "the swap cycle needs a temporary");
    assert!(
        wrong > 0,
        "naive in-order phi copies should fail the swap test"
    );
    let (swap_cycles_broken, swap_wrong) = (gs.cycles_broken, wrong);
    compile_and_check(&f0, &inputs, &|a| eval_prog(&p, a));

    // Lost copy.
    let f0 = lost_copy_func();
    let expected = |a: &[i64]| (a[0] - 1).max(0);
    let inputs: Vec<Vec<i64>> = (-1..7).map(|n| vec![n]).collect();
    let mut opt = f0.clone();
    to_ssa(&mut opt, &compute_dom(&f0));
    optimise(&mut opt);
    let (mut good, mut naive) = (opt.clone(), opt.clone());
    let gs = lower_phis(&mut good, CORRECT);
    lower_phis(
        &mut naive,
        LowerOpts {
            split_critical: false,
            parallel: true,
        },
    );
    let wrong = inputs
        .iter()
        .filter(|a| interp(&naive, a) != expected(a))
        .count();
    inputs
        .iter()
        .for_each(|a| assert_eq!(interp(&good, a), expected(a)));
    assert!(gs.edges_split >= 1 && wrong > 0);
    compile_and_check(&f0, &inputs, &expected);
    Pitfalls {
        swap_cycles_broken,
        swap_wrong,
        lost_copy_edges_split: gs.edges_split,
        lost_copy_wrong: wrong,
        lost_copy_inputs: inputs.len(),
    }
}
