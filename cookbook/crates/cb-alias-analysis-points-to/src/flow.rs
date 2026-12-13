//! The flow-sensitive analysis: a state per statement, with strong updates. A store through a pointer that must
//! target one non-null object overwrites; any other store unions. NULL is tracked as an element of the sets, and
//! `if` joins both arms by union.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ir::{NF, Op, Prog, Stmt, pairs_of};

/// The null pointer, tracked as one more element of a points-to set.
pub(crate) const NULL: i64 = -1;

type PSet = BTreeSet<i64>;
type Heap = BTreeMap<(i64, usize), PSet>;
pub(crate) fn okey(site: u32, ctx: u32) -> i64 {
    site as i64 * 100_000 + ctx as i64
}
fn null_set() -> PSet {
    std::iter::once(NULL).collect()
}
fn join_state(a: (Vec<PSet>, Heap), b: (Vec<PSet>, Heap)) -> (Vec<PSet>, Heap) {
    let vars =
        a.0.into_iter()
            .zip(b.0)
            .map(|(mut x, y)| {
                x.extend(y);
                x
            })
            .collect();
    let mut heap = a.1;
    for (k, v) in b.1 {
        heap.entry(k).or_default().extend(v);
    }
    (vars, heap)
}
fn fs_exec(
    prog: &Prog,
    stmts: &[Stmt],
    vars: &mut Vec<PSet>,
    heap: &mut Heap,
    ctx: u32,
    snaps: &mut HashMap<usize, Vec<PSet>>,
) {
    for s in stmts {
        if ctx == 0 {
            snaps.insert(s.id, vars.clone());
        }
        match &s.op {
            Op::New { x, site } => {
                let k = okey(*site, ctx);
                for f in 0..NF {
                    heap.insert((k, f), null_set());
                }
                vars[*x] = std::iter::once(k).collect();
            }
            Op::Null { x } => vars[*x] = null_set(),
            Op::Copy { x, y } => vars[*x] = vars[*y].clone(),
            Op::Load { x, y, f } => {
                let mut r = PSet::new();
                for &o in &vars[*y] {
                    if o == NULL {
                        r.insert(NULL);
                    } else {
                        r.extend(heap.get(&(o, *f)).cloned().unwrap_or_else(null_set));
                    }
                }
                vars[*x] = r;
            }
            Op::Store { x, f, y } => {
                let targets = vars[*x].clone();
                let val = vars[*y].clone();
                let strong = targets.len() == 1 && !targets.contains(&NULL);
                for &o in targets.iter().filter(|&&o| o != NULL) {
                    if strong {
                        heap.insert((o, *f), val.clone()); // STRONG UPDATE: overwrite
                    } else {
                        heap.entry((o, *f)).or_default().extend(val.iter().copied()); // weak
                    }
                }
            }
            Op::Call { x, func, arg } => {
                let fu = &prog.funcs[*func];
                let mut loc = vec![null_set(); fu.nlocals];
                loc[0] = vars[*arg].clone();
                fs_exec(prog, &fu.body, &mut loc, heap, s.id as u32 + 1, snaps);
                vars[*x] = loc[1].clone();
            }
            Op::If(a, b) => {
                let (mut v1, mut h1) = (vars.clone(), heap.clone());
                let (mut v2, mut h2) = (vars.clone(), heap.clone());
                fs_exec(prog, a, &mut v1, &mut h1, ctx, snaps);
                fs_exec(prog, b, &mut v2, &mut h2, ctx, snaps);
                let (v, h) = join_state((v1, h1), (v2, h2));
                *vars = v;
                *heap = h;
            }
        }
    }
}
pub(crate) struct FsRes {
    pub(crate) snaps: HashMap<usize, Vec<PSet>>,
    pub(crate) end: Vec<PSet>,
    pub(crate) heap: Heap,
    pub(crate) pairs: BTreeSet<(usize, usize)>,
}
pub(crate) fn run_flow(prog: &Prog) -> FsRes {
    let mut vars = vec![null_set(); prog.nvars];
    let (mut heap, mut snaps) = (Heap::new(), HashMap::new());
    fs_exec(prog, &prog.body, &mut vars, &mut heap, 0, &mut snaps);
    let pairs = pairs_of(prog.nvars, |x, y| {
        vars[x].iter().any(|o| *o != NULL && vars[y].contains(o))
    });
    FsRes {
        snaps,
        end: vars,
        heap,
        pairs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{B, parse};

    fn flow(src: &str, nvars: usize) -> FsRes {
        let mut b = B::default();
        let body = parse(src, &mut b);
        run_flow(&Prog {
            nvars,
            funcs: vec![],
            body,
        })
    }

    #[test]
    fn a_store_through_a_single_object_overwrites_the_field() {
        let r = flow(
            "x0 = new\nx1 = new\nx2 = new\nx2.0 = x0\nx2.0 = x1\nx3 = x2.0",
            4,
        );
        assert_eq!(r.end[3], [okey(2, 0)].into());
    }

    #[test]
    fn a_store_through_a_maybe_null_pointer_is_weak() {
        // after the `if`, x2 is the box or null: the second store must keep the first value
        let mut b = B::default();
        let mut body = parse("x0 = new\nx1 = new\nx3 = new", &mut b);
        let arm = parse("x2 = x3", &mut b);
        let other = parse("x2 = null", &mut b);
        body.push(b.st(Op::If(arm, other)));
        body.extend(parse("x3.0 = x0\nx2.0 = x1\nx4 = x3.0", &mut b));
        let r = run_flow(&Prog {
            nvars: 5,
            funcs: vec![],
            body,
        });
        assert_eq!(r.end[2], [NULL, okey(3, 0)].into());
        assert_eq!(r.end[4], [okey(1, 0), okey(2, 0)].into());
    }

    #[test]
    fn null_is_tracked_but_never_makes_an_alias() {
        let r = flow("x0 = null\nx1 = null", 2);
        assert_eq!(r.end[0], null_set());
        assert!(r.pairs.is_empty());
    }
}
