//! Engine 3b, register bytecode. The same produce / consume walk emits a flat `Vec<Insn>` with jumps, run by one
//! `match` loop. `continue` of the innermost loop is a backward jump; AND / OR become conditional jumps.
//! `bc_verify` checks the program before it runs.

use crate::plan::{BinOp, Db, Expr, FALSE, Plan, Query, TRUE, V, apply, not3, split, width};
use crate::runtime::{AggState, FlatTable, Stats, sw};

type Reg = u32;
#[derive(Debug, Clone)]
pub(crate) enum Insn {
    Rewind {
        cur: Reg,
    },
    /// Load the next row of `table` into consecutive registers, or jump to `done`.
    ScanNext {
        cur: Reg,
        table: usize,
        base: Reg,
        done: usize,
    },
    Const {
        dst: Reg,
        v: V,
    },
    Mov {
        dst: Reg,
        src: Reg,
    },
    Bin {
        op: BinOp,
        dst: Reg,
        a: Reg,
        b: Reg,
    },
    Not {
        dst: Reg,
        a: Reg,
    },
    IsNull {
        dst: Reg,
        a: Reg,
    },
    JumpIfEq {
        r: Reg,
        v: V,
        to: usize,
    }, // value-level short circuit: AND leaves on FALSE, OR on TRUE
    SkipUnlessTrue {
        r: Reg,
        to: usize,
    }, // predicate context: FALSE and NULL both reject
    Insert {
        ht: usize,
        key: Reg,
        srcs: Vec<Reg>,
    },
    ProbeInit {
        // The VM finds the table again from `ProbeNext`; `ht` is here so the listing shows which table a probe starts on.
        #[allow(dead_code)]
        ht: usize,
        key: Reg,
        it: usize,
    },
    ProbeNext {
        it: usize,
        ht: usize,
        base: Reg,
        done: usize,
    },
    Emit {
        srcs: Vec<Reg>,
    },
    Aggregate {
        keys: Vec<Reg>,
        args: Vec<Reg>,
    },
    Jump {
        to: usize,
    },
    Halt,
}
type BcConsumer<'a> = Box<dyn FnOnce(&mut BcGen, &[Reg], usize) + 'a>; // (output registers, `continue` label)

#[derive(Default)]
pub(crate) struct BcGen {
    pub(crate) code: Vec<Insn>,
    pub(crate) regs: Reg,
    cursors: Reg,
    tables: Vec<usize>, // row width of each hash table
    iters: usize,
}
impl BcGen {
    fn reg(&mut self) -> Reg {
        self.regs += 1;
        self.regs - 1
    }
    fn block(&mut self, n: usize) -> Vec<Reg> {
        (0..n).map(|_| self.reg()).collect()
    }
    fn patch_done(&mut self, at: usize, target: usize) {
        match &mut self.code[at] {
            Insn::ScanNext { done, .. } | Insn::ProbeNext { done, .. } => *done = target,
            other => panic!("not patchable: {other:?}"),
        }
    }
    fn expr(&mut self, e: &Expr, map: &[Reg]) -> Reg {
        match e {
            Expr::Col(i) => map[*i], // already in a register: no instruction at all
            Expr::Lit(v) => {
                let dst = self.reg();
                self.code.push(Insn::Const { dst, v: *v });
                dst
            }
            Expr::Not(a) => {
                let a = self.expr(a, map);
                let dst = self.reg();
                self.code.push(Insn::Not { dst, a });
                dst
            }
            Expr::IsNull(a) => {
                let a = self.expr(a, map);
                let dst = self.reg();
                self.code.push(Insn::IsNull { dst, a });
                dst
            }
            Expr::Bin(op @ (BinOp::And | BinOp::Or), a, b) => {
                let a = self.expr(a, map);
                let dst = self.reg();
                self.code.push(Insn::Mov { dst, src: a });
                let at = self.code.len();
                let short = if *op == BinOp::And { FALSE } else { TRUE };
                self.code.push(Insn::JumpIfEq {
                    r: dst,
                    v: short,
                    to: 0,
                });
                let b = self.expr(b, map);
                self.code.push(Insn::Bin {
                    op: *op,
                    dst,
                    a: dst,
                    b,
                });
                let end = self.code.len();
                self.code[at] = Insn::JumpIfEq {
                    r: dst,
                    v: short,
                    to: end,
                };
                dst
            }
            Expr::Bin(op, a, b) => {
                let a = self.expr(a, map);
                let b = self.expr(b, map);
                let dst = self.reg();
                self.code.push(Insn::Bin { op: *op, dst, a, b });
                dst
            }
        }
    }
}
/// `outer` is the label to jump to when this producer's loop is exhausted.
fn bc_produce<'a>(p: &'a Plan, db: &'a Db, g: &mut BcGen, consume: BcConsumer<'a>) {
    match p {
        Plan::Scan(t) => {
            let regs = g.block(db[*t].cols.len());
            let cur = g.cursors;
            g.cursors += 1;
            g.code.push(Insn::Rewind { cur });
            let top = g.code.len();
            g.code.push(Insn::ScanNext {
                cur,
                table: *t,
                base: regs[0],
                done: 0,
            });
            consume(g, &regs, top);
            g.code.push(Insn::Jump { to: top });
            let done = g.code.len();
            g.patch_done(top, done); // falls through to the next pipeline
        }
        Plan::Filter(child, e) => bc_produce(
            child,
            db,
            g,
            Box::new(move |g, regs, cont| {
                for c in split(e) {
                    let r = g.expr(&c, regs);
                    g.code.push(Insn::SkipUnlessTrue { r, to: cont });
                }
                consume(g, regs, cont);
            }),
        ),
        Plan::Project(child, es) => bc_produce(
            child,
            db,
            g,
            Box::new(move |g, regs, cont| {
                let out: Vec<Reg> = es.iter().map(|e| g.expr(e, regs)).collect();
                consume(g, &out, cont);
            }),
        ),
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => {
            let ht = g.tables.len();
            let bw = width(build, db);
            g.tables.push(bw);
            let (bk, pk) = (*build_key, *probe_key);
            bc_produce(
                build,
                db,
                g,
                Box::new(move |g, regs, _| {
                    g.code.push(Insn::Insert {
                        ht,
                        key: regs[bk],
                        srcs: regs.to_vec(),
                    })
                }),
            );
            bc_produce(
                probe,
                db,
                g,
                Box::new(move |g, probe_regs, outer| {
                    let it = g.iters;
                    g.iters += 1;
                    let mine = g.block(bw);
                    g.code.push(Insn::ProbeInit {
                        ht,
                        key: probe_regs[pk],
                        it,
                    });
                    let top = g.code.len();
                    g.code.push(Insn::ProbeNext {
                        it,
                        ht,
                        base: mine[0],
                        done: outer,
                    }); // exhausted: continue the OUTER loop
                    let mut all = probe_regs.to_vec();
                    all.extend(&mine);
                    consume(g, &all, top); // `continue` now means: next match
                    g.code.push(Insn::Jump { to: top });
                }),
            );
        }
    }
}
pub(crate) fn bc_compile(q: &Query, db: &Db) -> BcGen {
    let mut g = BcGen::default();
    bc_produce(
        &q.plan,
        db,
        &mut g,
        Box::new(move |g, regs, _| match &q.agg {
            Some(a) => {
                let args = a.aggs.iter().map(|(_, e)| g.expr(e, regs)).collect();
                g.code.push(Insn::Aggregate {
                    keys: a.group.iter().map(|&k| regs[k]).collect(),
                    args,
                });
            }
            None => g.code.push(Insn::Emit {
                srcs: regs.to_vec(),
            }),
        }),
    );
    g.code.push(Insn::Halt);
    g
}
pub(crate) fn bc_verify(g: &BcGen) {
    let n = g.code.len();
    for i in &g.code {
        match i {
            Insn::Jump { to } | Insn::JumpIfEq { to, .. } | Insn::SkipUnlessTrue { to, .. } => {
                assert!(*to < n)
            }
            Insn::ScanNext { done, .. } | Insn::ProbeNext { done, .. } => {
                assert!(*done > 0 && *done < n, "unpatched or wild exit label")
            }
            _ => {}
        }
    }
    assert!(matches!(g.code.last(), Some(Insn::Halt)));
}
pub(crate) fn bc_run<const C: bool>(g: &BcGen, q: &Query, db: &Db, s: &mut Stats) -> Vec<Vec<V>> {
    let mut r: Vec<V> = vec![None; g.regs as usize];
    let mut cur = vec![0usize; g.cursors as usize];
    let mut hts: Vec<FlatTable> = g.tables.iter().map(|_| Default::default()).collect();
    let mut iters: Vec<(Option<i64>, usize)> = vec![(None, 0); g.iters];
    let mut agg = q.agg.as_ref().map(AggState::new);
    let mut out = vec![];
    let (mut kb, mut ab): (Vec<V>, Vec<V>) = (vec![], vec![]);
    let mut pc = 0;
    loop {
        sw::<C>(s);
        let insn = &g.code[pc];
        pc += 1;
        match insn {
            Insn::Rewind { cur: c } => cur[*c as usize] = 0,
            Insn::ScanNext {
                cur: c,
                table,
                base,
                done,
            } => {
                let t = &db[*table];
                let i = cur[*c as usize];
                if i == t.rows {
                    pc = *done;
                } else {
                    for (k, col) in t.cols.iter().enumerate() {
                        r[*base as usize + k] = col[i];
                    }
                    cur[*c as usize] = i + 1;
                }
            }
            Insn::Const { dst, v } => r[*dst as usize] = *v,
            Insn::Mov { dst, src } => r[*dst as usize] = r[*src as usize],
            Insn::Bin { op, dst, a, b } => {
                r[*dst as usize] = apply(*op, r[*a as usize], r[*b as usize])
            }
            Insn::Not { dst, a } => r[*dst as usize] = not3(r[*a as usize]),
            Insn::IsNull { dst, a } => r[*dst as usize] = Some(r[*a as usize].is_none() as i64),
            Insn::JumpIfEq { r: x, v, to } => {
                if r[*x as usize] == *v {
                    pc = *to;
                }
            }
            Insn::SkipUnlessTrue { r: x, to } => {
                if C {
                    s.pred_evals += 1;
                }
                if r[*x as usize] != TRUE {
                    pc = *to;
                }
            }
            Insn::Insert { ht, key, srcs } => {
                if let Some(k) = r[*key as usize] {
                    let (map, rows) = &mut hts[*ht];
                    map.entry(k)
                        .or_default()
                        .push((rows.len() / srcs.len()) as u32);
                    rows.extend(srcs.iter().map(|&x| r[x as usize]));
                }
            }
            Insn::ProbeInit { key, it, .. } => iters[*it] = (r[*key as usize], 0),
            Insn::ProbeNext { it, ht, base, done } => {
                let (key, pos) = iters[*it];
                let (map, rows) = &hts[*ht];
                // the hash lookup is repeated per match to keep the iterator state a plain (key, position) pair
                match key.and_then(|k| map.get(&k)).and_then(|m| m.get(pos)) {
                    Some(&m) => {
                        let w = g.tables[*ht];
                        r[*base as usize..*base as usize + w]
                            .copy_from_slice(&rows[m as usize * w..(m as usize + 1) * w]);
                        iters[*it].1 = pos + 1;
                    }
                    None => pc = *done,
                }
            }
            Insn::Emit { srcs } => out.push(srcs.iter().map(|&x| r[x as usize]).collect()),
            Insn::Aggregate { keys, args } => {
                kb.clear();
                kb.extend(keys.iter().map(|&x| r[x as usize]));
                ab.clear();
                ab.extend(args.iter().map(|&x| r[x as usize]));
                agg.as_mut().unwrap().update(&kb, &ab);
            }
            Insn::Jump { to } => pc = *to,
            Insn::Halt => break,
        }
    }
    agg.map_or(out, AggState::finish)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::gen_case;
    use crate::oracle::oracle;
    use crate::runtime::sorted;

    #[test]
    fn compiled_programs_verify_end_in_halt_and_match_the_oracle() {
        for seed in 1..=60 {
            let (db, q) = gen_case(seed);
            let g = bc_compile(&q, &db);
            bc_verify(&g);
            assert!(matches!(g.code.last(), Some(Insn::Halt)));
            let mut s = Stats::default();
            let got = bc_run::<true>(&g, &q, &db, &mut s);
            assert_eq!(sorted(got), oracle(&q, &db), "seed {seed}");
            assert_eq!(s.indirect, 0, "the bytecode loop makes no indirect calls");
        }
    }
}
