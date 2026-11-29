//! The seeded generator and random programs: eight kinds of statement, calls into three random callees, and one
//! level of `if`.

use crate::ir::{B, Func, NF, Op, Prog, Stmt, make_func};

pub(crate) struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed` (any value but 0).
    pub(crate) fn new(seed: u64) -> Self {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

fn gen_stmts(
    r: &mut Rng,
    b: &mut B,
    nvars: usize,
    n: usize,
    nfuncs: usize,
    depth: usize,
    call_pct: u64,
) -> Vec<Stmt> {
    let mut v = vec![];
    for _ in 0..n {
        let x = r.below(nvars as u64) as usize;
        let y = r.below(nvars as u64) as usize;
        let f = r.below(NF as u64) as usize;
        let roll = r.below(100);
        let st = match roll {
            0..=17 => b.new_obj(x),
            18..=19 => b.st(Op::Null { x }),
            20..=39 => b.st(Op::Copy { x, y }),
            40..=59 => b.st(Op::Load { x, y, f }),
            60..=81 => b.st(Op::Store { x, f, y }),
            82..=93 if nfuncs > 0 && r.chance(call_pct * 100 / 12 + 1) => {
                let func = r.below(nfuncs as u64) as usize;
                b.st(Op::Call { x, func, arg: y })
            }
            94..=99 if depth == 0 && call_pct > 0 => {
                let na = 1 + r.below(3) as usize;
                let a = gen_stmts(r, b, nvars, na, nfuncs, 1, call_pct);
                let nc = 1 + r.below(3) as usize;
                let c = gen_stmts(r, b, nvars, nc, nfuncs, 1, call_pct);
                b.st(Op::If(a, c))
            }
            _ => b.st(Op::Copy { x, y }),
        };
        v.push(st);
    }
    v
}

pub(crate) fn gen_prog(r: &mut Rng, nvars: usize, nstmts: usize, call_pct: u64) -> Prog {
    let mut b = B::default();
    let funcs: Vec<Func> = (0..3)
        .map(|_| make_func(r.below(4) as usize, &mut b))
        .collect();
    let body = gen_stmts(r, &mut b, nvars, nstmts, funcs.len(), 0, call_pct);
    Prog { nvars, funcs, body }
}
