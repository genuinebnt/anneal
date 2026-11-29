//! The demo the binary prints first: one small loop, shown after every stage (IR, SSA, optimised SSA, machine code at
//! K = 6 and K = 3), with the dominator tree and the liveness numbers in between.

use std::fmt::Write as _;

use crate::dom::compute_dom;
use crate::ir::BinOp;
use crate::liveness::{build_graph, liveness};
use crate::machine::{emit_machine, run_machine};
use crate::opt::optimise;
use crate::out_of_ssa::{CORRECT, lower_phis};
use crate::regalloc::{Strategy, allocate, check_allocation};
use crate::source::{Prog, Stmt, bin, c, eval_prog, lower_prog, v};
use crate::ssa::{check_ssa, to_ssa};

/// Returns the text the binary prints. Panics if the machine code disagrees with the source program.
pub fn demo() -> String {
    let mut out = String::new();
    // s = 0; i = 0; t = 2 * 3; unused = k * 7; while i < n { s = s + i * t; i = i + 1 }; return s + k * 1
    let (n, k, s, i, t, u) = (0, 1, 2, 3, 4, 5);
    let p = Prog {
        nparams: 2,
        nvars: 6,
        body: vec![
            Stmt::Assign(s, c(0)),
            Stmt::Assign(i, c(0)),
            Stmt::Assign(t, bin(BinOp::Mul, c(2), c(3))),
            Stmt::Assign(u, bin(BinOp::Mul, v(k), c(7))),
            Stmt::While(
                bin(BinOp::Lt, v(i), v(n)),
                vec![
                    Stmt::Assign(s, bin(BinOp::Add, v(s), bin(BinOp::Mul, v(i), v(t)))),
                    Stmt::Assign(i, bin(BinOp::Add, v(i), c(1))),
                ],
            ),
        ],
        ret: bin(BinOp::Add, v(s), bin(BinOp::Mul, v(k), c(1))),
    };
    let f0 = lower_prog(&p);
    writeln!(
        out,
        "--- IR before SSA ({} insts) ---\n{f0}",
        f0.count_insts()
    )
    .unwrap();
    let dom = compute_dom(&f0);
    writeln!(
        out,
        "idom = {:?}, dominance frontiers = {:?}, CHK rounds = {}",
        dom.idom, dom.frontier, dom.rounds
    )
    .unwrap();
    let mut ssa = f0.clone();
    let phis = to_ssa(&mut ssa, &dom);
    check_ssa(&ssa);
    writeln!(
        out,
        "--- SSA ({} insts, {phis} phis inserted) ---\n{ssa}",
        ssa.count_insts()
    )
    .unwrap();
    let st = optimise(&mut ssa);
    check_ssa(&ssa);
    writeln!(
        out,
        "--- optimised SSA ({} insts): {st:?} ---\n{ssa}",
        ssa.count_insts()
    )
    .unwrap();
    lower_phis(&mut ssa, CORRECT);
    let lv = liveness(&ssa);
    let g = build_graph(&ssa, &lv);
    writeln!(
        out,
        "liveness fixpoint in {} rounds; interference graph: {} vars, {} edges",
        lv.rounds,
        g.present.iter().filter(|&&x| x).count(),
        g.edges()
    )
    .unwrap();
    for kk in [6, 3] {
        let a = allocate(&ssa, kk, Strategy::GraphColouring);
        check_allocation(&a, kk);
        let m = emit_machine(&a, kk);
        writeln!(
            out, "--- machine code, K={kk}, graph colouring: {} insts, {} spilled, {} moves coalesced ---\n{m}",
            m.insts.len(),
            a.spilled,
            m.elided_moves
        ).unwrap();
        for arg in [[5, 3], [0, 9], [8, -2]] {
            assert_eq!(run_machine(&m, &arg), eval_prog(&p, &arg));
        }
    }
    out
}
