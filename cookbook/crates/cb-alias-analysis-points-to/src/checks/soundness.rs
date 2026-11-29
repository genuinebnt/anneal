//! The oracle and the soundness checks. A concrete interpreter runs a program with random branch choices and calls an
//! observer before every main-level statement. At each one, every concrete pointer must be in its abstract set and
//! every concrete alias must be reported. At the end the heap fields are checked too, and so is the precision order.

use std::collections::BTreeSet;

use crate::andersen::{AndRes, run_andersen};
use crate::checks::generate::Rng;
use crate::constraints::{Cons, gen_cons};
use crate::flow::{FsRes, NULL, okey, run_flow};
use crate::ir::{NF, Op, Prog, Stmt};
use crate::steensgaard::run_steens;

#[derive(Clone)]
struct CObj {
    site: u32,
    ctx: u32,
    f: [Option<usize>; NF],
}
type Obs<'a> = &'a mut dyn FnMut(usize, &[Option<usize>], &[CObj]);

fn exec(
    prog: &Prog,
    stmts: &[Stmt],
    vars: &mut Vec<Option<usize>>,
    heap: &mut Vec<CObj>,
    ctx: u32,
    rng: &mut Rng,
    obs: Obs,
) {
    for s in stmts {
        if ctx == 0 {
            obs(s.id, vars, heap); // state BEFORE the statement, main frame only
        }
        match &s.op {
            Op::New { x, site } => {
                heap.push(CObj {
                    site: *site,
                    ctx,
                    f: [None; NF],
                });
                vars[*x] = Some(heap.len() - 1);
            }
            Op::Null { x } => vars[*x] = None,
            Op::Copy { x, y } => vars[*x] = vars[*y],
            Op::Load { x, y, f } => vars[*x] = vars[*y].and_then(|o| heap[o].f[*f]),
            Op::Store { x, f, y } => {
                if let Some(o) = vars[*x] {
                    heap[o].f[*f] = vars[*y]; // storing through null is a no-op (keeps the oracle total)
                }
            }
            Op::Call { x, func, arg } => {
                let fu = &prog.funcs[*func];
                let mut loc = vec![None; fu.nlocals];
                loc[0] = vars[*arg];
                exec(prog, &fu.body, &mut loc, heap, s.id as u32 + 1, rng, obs);
                vars[*x] = loc[1];
            }
            Op::If(a, b) => {
                let arm = if rng.chance(50) { a } else { b };
                exec(prog, arm, vars, heap, ctx, rng, obs);
            }
        }
    }
}

pub(crate) struct Suite {
    pub(crate) a_fs0: AndRes,
    pub(crate) a_nf0: AndRes,
    pub(crate) a_fs1: AndRes,
    c_fs0: Cons,
    c_nf0: Cons,
    c_fs1: Cons,
    pub(crate) st_fs: BTreeSet<(usize, usize)>,
    pub(crate) st_nf: BTreeSet<(usize, usize)>,
    pub(crate) fl: FsRes,
}
pub(crate) fn analyse(p: &Prog) -> Suite {
    let (c_fs0, c_nf0, c_fs1) = (
        gen_cons(p, 0, true),
        gen_cons(p, 0, false),
        gen_cons(p, 1, true),
    );
    Suite {
        a_fs0: run_andersen(&c_fs0, p.nvars, true, true),
        a_nf0: run_andersen(&c_nf0, p.nvars, true, true),
        a_fs1: run_andersen(&c_fs1, p.nvars, true, true),
        st_fs: run_steens(&c_fs0, p.nvars).0,
        st_nf: run_steens(&c_nf0, p.nvars).0,
        fl: run_flow(p),
        c_fs0,
        c_nf0,
        c_fs1,
    }
}

/// Is the concrete object (site, ctx) inside the Andersen set `s` under this config?
fn in_set(c: &Cons, s: &BTreeSet<u32>, o: &CObj) -> bool {
    let key = (o.site, if c.k == 0 { 0 } else { o.ctx });
    c.objs.get(&key).is_some_and(|id| s.contains(id))
}
fn check_andersen(
    c: &Cons,
    r: &AndRes,
    vars: &[Option<usize>],
    heap: &[CObj],
    fin: bool,
    tag: &str,
) {
    for (x, v) in vars.iter().enumerate() {
        if let Some(o) = v {
            assert!(
                in_set(c, &r.pts[x], &heap[*o]),
                "{tag}: x{x} points to o{} but set misses it",
                heap[*o].site
            );
        }
        for (y, w) in vars.iter().enumerate().skip(x + 1) {
            if v.is_some() && v == w {
                assert!(
                    r.pairs.contains(&(x, y)),
                    "{tag}: concrete alias (x{x},x{y}) not reported"
                );
            }
        }
    }
    if fin {
        for o in heap {
            let key = (o.site, if c.k == 0 { 0 } else { o.ctx });
            let Some(&oid) = c.objs.get(&key) else {
                panic!("{tag}: object never seen by analysis")
            };
            for f in 0..NF {
                if let Some(t) = o.f[f] {
                    let fk = if c.fs { f } else { 0 };
                    let set = r.fieldpts.get(&(oid, fk)).expect("field node exists");
                    assert!(
                        in_set(c, set, &heap[t]),
                        "{tag}: heap field missing a target"
                    );
                }
            }
        }
    }
}
fn check_flow(fl: &FsRes, id: usize, vars: &[Option<usize>], heap: &[CObj]) {
    let st = if id == usize::MAX {
        &fl.end
    } else {
        &fl.snaps[&id]
    };
    let key = |o: &CObj| okey(o.site, o.ctx);
    for (x, v) in vars.iter().enumerate() {
        match v {
            Some(o) => assert!(
                st[x].contains(&key(&heap[*o])),
                "flow: x{x} object missing at stmt {id}"
            ),
            None => assert!(
                st[x].contains(&NULL),
                "flow: x{x} is null but NULL not in set at stmt {id}"
            ),
        }
        for y in x + 1..vars.len() {
            if v.is_some() && *v == vars[y] {
                assert!(
                    st[x].intersection(&st[y]).any(|o| *o != NULL),
                    "flow: alias (x{x},x{y}) lost at stmt {id}"
                );
            }
        }
    }
}
pub(crate) fn check_program(p: &Prog, seed: u64) {
    let su = analyse(p);
    for run in 0..3u64 {
        let mut rng = Rng::new(seed * 7 + run + 1);
        let (mut vars, mut heap) = (vec![None; p.nvars], vec![]);
        let mut obs = |id: usize, v: &[Option<usize>], h: &[CObj]| {
            check_andersen(&su.c_fs0, &su.a_fs0, v, h, false, "andersen k0 fs");
            check_andersen(&su.c_nf0, &su.a_nf0, v, h, false, "andersen k0 nf");
            check_andersen(&su.c_fs1, &su.a_fs1, v, h, false, "andersen k1 fs");
            check_flow(&su.fl, id, v, h);
            for x in 0..v.len() {
                for y in x + 1..v.len() {
                    if v[x].is_some() && v[x] == v[y] {
                        assert!(
                            su.st_fs.contains(&(x, y)) && su.st_nf.contains(&(x, y)),
                            "steensgaard missed alias"
                        );
                    }
                }
            }
        };
        exec(p, &p.body, &mut vars, &mut heap, 0, &mut rng, &mut obs);
        obs(usize::MAX, &vars, &heap);
        check_andersen(&su.c_fs0, &su.a_fs0, &vars, &heap, true, "andersen k0 fs");
        check_andersen(&su.c_nf0, &su.a_nf0, &vars, &heap, true, "andersen k0 nf");
        check_andersen(&su.c_fs1, &su.a_fs1, &vars, &heap, true, "andersen k1 fs");
        for o in &heap {
            for f in 0..NF {
                let set = su
                    .fl
                    .heap
                    .get(&(okey(o.site, o.ctx), f))
                    .expect("flow heap cell");
                match o.f[f] {
                    Some(t) => assert!(
                        set.contains(&okey(heap[t].site, heap[t].ctx)),
                        "flow heap target missing"
                    ),
                    None => assert!(set.contains(&NULL), "flow heap null missing"),
                }
            }
        }
    }
    // precision lattice
    assert!(
        su.a_fs0.pairs.is_subset(&su.st_fs),
        "Andersen must refine Steensgaard"
    );
    assert!(
        su.a_nf0.pairs.is_subset(&su.st_nf),
        "Andersen (nf) must refine Steensgaard (nf)"
    );
    assert!(
        su.a_fs0.pairs.is_subset(&su.a_nf0.pairs),
        "field sensitivity must not lose precision"
    );
    assert!(
        su.a_fs1.pairs.is_subset(&su.a_fs0.pairs),
        "k=1 must refine k=0"
    );
    assert!(
        su.fl.pairs.is_subset(&su.a_fs1.pairs),
        "flow-sensitive end state must refine flow-insensitive"
    );
}
