//! Constraint generation. Every analysis but the flow-sensitive one starts from the same list of four kinds:
//! `Addr`, `Copy`, `Load` and `Store`. The configuration decides field sensitivity (`fs`) and the calling context
//! depth (`k` = 0 or 1): with k=1 a callee's locals and the objects it allocates are cloned per call site.

use std::collections::{HashMap, HashSet};

use crate::ir::{Op, Prog, Stmt};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Con {
    Addr(u32, u32),
    Copy(u32, u32),
    Load(u32, u32, usize),
    Store(u32, usize, u32),
}

#[derive(Default)]
pub(crate) struct Cons {
    pub(crate) cons: Vec<Con>,
    pub(crate) vars: HashMap<(usize, u32, usize), u32>, // (function+1 or 0 for main, ctx, local) -> node
    pub(crate) objs: HashMap<(u32, u32), u32>,          // (site, ctx) -> object
    pub(crate) nvars: u32,
    pub(crate) fs: bool,
    pub(crate) k: usize,
    seen: HashSet<(usize, u32)>,
}

impl Cons {
    fn node(&mut self, fid: usize, ctx: u32, v: usize) -> u32 {
        let n = self.nvars;
        let id = *self.vars.entry((fid, ctx, v)).or_insert(n);
        if id == n {
            self.nvars += 1;
        }
        id
    }
    fn obj(&mut self, site: u32, ctx: u32) -> u32 {
        let c = if self.k == 0 { 0 } else { ctx };
        let n = self.objs.len() as u32;
        *self.objs.entry((site, c)).or_insert(n)
    }
    fn fld(&self, f: usize) -> usize {
        if self.fs { f } else { 0 }
    }
    fn walk(&mut self, prog: &Prog, stmts: &[Stmt], fid: usize, ctx: u32) {
        for s in stmts {
            match &s.op {
                Op::New { x, site } => {
                    let (n, o) = (self.node(fid, ctx, *x), self.obj(*site, ctx));
                    self.cons.push(Con::Addr(n, o));
                }
                Op::Null { .. } => {}
                Op::Copy { x, y } => {
                    let (a, b) = (self.node(fid, ctx, *x), self.node(fid, ctx, *y));
                    self.cons.push(Con::Copy(a, b));
                }
                Op::Load { x, y, f } => {
                    let (a, b, f) = (
                        self.node(fid, ctx, *x),
                        self.node(fid, ctx, *y),
                        self.fld(*f),
                    );
                    self.cons.push(Con::Load(a, b, f));
                }
                Op::Store { x, f, y } => {
                    let (a, b, f) = (
                        self.node(fid, ctx, *x),
                        self.node(fid, ctx, *y),
                        self.fld(*f),
                    );
                    self.cons.push(Con::Store(a, f, b));
                }
                Op::Call { x, func, arg } => {
                    let cctx = if self.k == 0 { 0 } else { s.id as u32 + 1 };
                    let (callee, a, xr) =
                        (func + 1, self.node(fid, ctx, *arg), self.node(fid, ctx, *x));
                    let (param, ret) = (self.node(callee, cctx, 0), self.node(callee, cctx, 1));
                    self.cons.push(Con::Copy(param, a));
                    self.cons.push(Con::Copy(xr, ret));
                    if self.seen.insert((callee, cctx)) {
                        self.walk(prog, &prog.funcs[*func].body, callee, cctx);
                    }
                }
                Op::If(a, b) => {
                    self.walk(prog, a, fid, ctx);
                    self.walk(prog, b, fid, ctx);
                }
            }
        }
    }
}
pub(crate) fn gen_cons(prog: &Prog, k: usize, fs: bool) -> Cons {
    let mut c = Cons {
        fs,
        k,
        ..Default::default()
    };
    for v in 0..prog.nvars {
        c.node(0, 0, v); // main variables get nodes even if unused, so queries never miss
    }
    c.walk(prog, &prog.body, 0, 0);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{B, Func, make_func, parse};

    fn prog(src: &str, nvars: usize, funcs: &[usize]) -> Prog {
        let mut b = B::default();
        let funcs: Vec<Func> = funcs.iter().map(|&k| make_func(k, &mut b)).collect();
        let body = parse(src, &mut b);
        Prog { nvars, funcs, body }
    }

    #[test]
    fn field_insensitive_constraints_fold_every_field_to_zero() {
        let p = prog("x0 = new\nx0.1 = x0\nx1 = x0.1", 2, &[]);
        for fs in [true, false] {
            let c = gen_cons(&p, 0, fs);
            let fields: Vec<usize> = c
                .cons
                .iter()
                .filter_map(|k| match *k {
                    Con::Load(_, _, f) | Con::Store(_, f, _) => Some(f),
                    _ => None,
                })
                .collect();
            assert_eq!(fields, if fs { vec![1, 1] } else { vec![0, 0] });
        }
    }

    #[test]
    fn with_k1_each_call_site_gets_its_own_copy_of_the_callee() {
        // the factory (kind 3) allocates: k=0 has one object for both calls, k=1 one per call site
        let p = prog("x0 = call f0(x0)\nx1 = call f0(x0)", 2, &[3]);
        assert_eq!(gen_cons(&p, 0, true).objs.len(), 1);
        assert_eq!(gen_cons(&p, 1, true).objs.len(), 2);
    }
}
