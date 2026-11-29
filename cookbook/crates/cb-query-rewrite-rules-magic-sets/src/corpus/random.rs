//! Seeded randomness: the xorshift generator, random databases (small value domains so equalities match, NULLs in
//! attribute columns) and random query graphs (nested views, DISTINCT, outer, EXISTS and NOT EXISTS quantifiers,
//! contradictions).

use crate::qgm::{
    Db, Kind, NULL, Op, Pred, QBox, Quant, Select, TABLES, Table, cmp, col, eq, kc, quant,
};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 16) % n.max(1) as u64) as usize
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

fn attr(rng: &mut Rng) -> i64 {
    if rng.chance(10) {
        NULL
    } else {
        rng.below(6) as i64
    }
}

/// Small value domains (0..5) make random equalities and constants actually match; duplicates and NULLs appear in attribute columns.
pub(crate) fn gen_db(rng: &mut Rng) -> Db {
    let nd = 1 + rng.below(6);
    let ne = rng.below(10);
    let np = if ne > 0 { rng.below(10) } else { 0 };
    let d = (0..nd)
        .map(|i| vec![i as i64, rng.below(6) as i64, attr(rng)])
        .collect();
    let e = (0..ne)
        .map(|i| vec![i as i64, rng.below(nd) as i64, attr(rng)])
        .collect();
    let p = (0..np)
        .map(|i| vec![i as i64, rng.below(ne) as i64, attr(rng)])
        .collect();
    Db { d, e, p }
}

type Visible = (usize, usize, Option<Table>); // (quantifier id, arity, base table if any)

fn gen_link(
    rng: &mut Rng,
    earlier: &[Visible],
    id: usize,
    arity: usize,
    tbl: Option<Table>,
) -> Pred {
    let (pid, parity, ptbl) = earlier[rng.below(earlier.len())];
    if let (Some(t), Some(pt)) = (tbl, ptbl) {
        for c in 1..3 {
            if t.fk(c) == Some(pt) && rng.chance(70) {
                return eq(col(id, c), col(pid, 0)); // child.fk = parent.key
            }
            if pt.fk(c) == Some(t) && rng.chance(70) {
                return eq(col(pid, c), col(id, 0));
            }
        }
        if t == pt && rng.chance(40) {
            return eq(col(id, 0), col(pid, 0)); // self-join on the key
        }
    }
    let op = if rng.chance(10) { Op::Lt } else { Op::Eq };
    let c = if rng.chance(30) { 0 } else { rng.below(arity) };
    cmp(op, col(id, c), col(pid, rng.below(parity)))
}

pub(crate) fn gen_select(rng: &mut Rng, ids: &mut usize, depth: u32) -> Select {
    let nq = 1 + rng.below(3);
    let mut quants: Vec<Quant> = vec![];
    let mut visible: Vec<Visible> = vec![];
    let mut preds = vec![];
    for i in 0..nq {
        let (input, tbl) = if depth > 0 && rng.chance(35) {
            (QBox::Select(gen_select(rng, ids, depth - 1)), None)
        } else {
            let t = TABLES[rng.below(3)];
            (QBox::Base(t), Some(t))
        };
        let id = *ids;
        *ids += 1;
        let kind = match (i, rng.below(10)) {
            (0, _) | (_, 0..=4) => Kind::ForEach,
            (_, 5 | 6) => Kind::LeftOuter,
            (_, 7 | 8) => Kind::Exists,
            _ => Kind::NotExists,
        };
        let arity = input.arity();
        let mut link = vec![];
        if i > 0 {
            link.push(gen_link(rng, &visible, id, arity, tbl));
            if rng.chance(15) {
                link.push(cmp(
                    Op::Lt,
                    col(id, rng.below(arity)),
                    kc(rng.below(6) as i64),
                ));
            }
        }
        let on = if kind == Kind::ForEach {
            preds.extend(link);
            vec![]
        } else {
            link
        };
        if matches!(kind, Kind::ForEach | Kind::LeftOuter) {
            visible.push((id, arity, tbl));
        }
        quants.push(quant(id, kind, on, input));
    }
    for _ in 0..rng.below(3) {
        let (id, ar, _) = visible[rng.below(visible.len())];
        let op = [Op::Eq, Op::Eq, Op::Lt, Op::Ne][rng.below(4)];
        preds.push(cmp(op, col(id, rng.below(ar)), kc(rng.below(6) as i64)));
    }
    if rng.chance(6) {
        let (id, ar, _) = visible[rng.below(visible.len())];
        let c = rng.below(ar);
        preds.push(eq(col(id, c), kc(1)));
        preds.push(eq(col(id, c), kc(2)));
    }
    let head = (0..1 + rng.below(3))
        .map(|_| {
            if rng.chance(8) {
                kc(rng.below(3) as i64)
            } else {
                let (id, ar, _) = visible[rng.below(visible.len())];
                col(id, rng.below(ar))
            }
        })
        .collect();
    Select {
        quants,
        preds,
        head,
        distinct: rng.chance(30),
    }
}
