//! The executor. It defines the semantics every rewrite must preserve: three-valued comparison (NULL makes a
//! comparison unknown, and unknown filters the row out), LEFT OUTER padding, EXISTS / NOT EXISTS, and DISTINCT.
//! It counts the candidate rows it visits (`work`), a cost that does not depend on the machine.

use std::collections::HashMap;

use crate::qgm::{Db, Expr, Kind, NULL, Op, Pred, QBox, Row, Select};

pub(crate) type Env = HashMap<usize, Row>;

fn eval(e: &Expr, env: &Env) -> i64 {
    match e {
        Expr::Col(q, c) => env[q][*c],
        Expr::Const(k) => *k,
    }
}
pub(crate) fn holds(p: &Pred, env: &Env) -> bool {
    match p {
        Pred::True => true,
        Pred::False => false,
        Pred::Cmp(op, a, b) => {
            let (x, y) = (eval(a, env), eval(b, env));
            if x == NULL || y == NULL {
                return false; // unknown filters the row out
            }
            match op {
                Op::Eq => x == y,
                Op::Ne => x != y,
                Op::Lt => x < y,
            }
        }
    }
}

struct Exec<'a> {
    db: &'a Db,
    work: u64, // candidate rows visited: a machine-independent cost
}
impl Exec<'_> {
    fn run(&mut self, b: &QBox) -> Vec<Row> {
        match b {
            QBox::Base(t) => self.db.table(*t).clone(),
            QBox::Select(s) => self.run_select(s),
        }
    }
    fn run_select(&mut self, s: &Select) -> Vec<Row> {
        let inputs: Vec<Vec<Row>> = s.quants.iter().map(|q| self.run(&q.input)).collect();
        // Check each WHERE predicate as soon as its last quantifier is bound (stage 0 = constants only), so pushed-down predicates really save work.
        let mut stages: Vec<Vec<&Pred>> = vec![vec![]; s.quants.len() + 1];
        for p in &s.preds {
            let last = p
                .quants()
                .iter()
                .filter_map(|id| s.quants.iter().position(|q| q.id == *id))
                .max();
            stages[last.map_or(0, |m| m + 1)].push(p);
        }
        let mut env = Env::new();
        let mut out = vec![];
        if stages[0].iter().all(|p| holds(p, &env)) {
            self.walk(s, &inputs, &stages, 0, &mut env, &mut out);
        }
        if s.distinct {
            out.sort();
            out.dedup();
        }
        out
    }
    fn walk(
        &mut self,
        s: &Select,
        inputs: &[Vec<Row>],
        stages: &[Vec<&Pred>],
        i: usize,
        env: &mut Env,
        out: &mut Vec<Row>,
    ) {
        if i == s.quants.len() {
            out.push(s.head.iter().map(|e| eval(e, env)).collect());
            return;
        }
        let q = &s.quants[i];
        let on_ok = |env: &Env| q.on.iter().all(|p| holds(p, env));
        let stage_ok = |env: &Env| stages[i + 1].iter().all(|p| holds(p, env));
        match q.kind {
            Kind::ForEach => {
                for row in &inputs[i] {
                    self.work += 1;
                    env.insert(q.id, row.clone());
                    if on_ok(env) && stage_ok(env) {
                        self.walk(s, inputs, stages, i + 1, env, out);
                    }
                }
            }
            Kind::LeftOuter => {
                let mut matched = false;
                for row in &inputs[i] {
                    self.work += 1;
                    env.insert(q.id, row.clone());
                    if !on_ok(env) {
                        continue;
                    }
                    matched = true;
                    if stage_ok(env) {
                        self.walk(s, inputs, stages, i + 1, env, out);
                    }
                }
                if !matched {
                    env.insert(q.id, vec![NULL; q.input.arity()]); // padded row
                    if stage_ok(env) {
                        self.walk(s, inputs, stages, i + 1, env, out);
                    }
                }
            }
            Kind::Exists | Kind::NotExists => {
                let mut found = false;
                for row in &inputs[i] {
                    self.work += 1;
                    env.insert(q.id, row.clone());
                    if on_ok(env) {
                        found = true;
                        break;
                    }
                }
                if found == (q.kind == Kind::Exists) {
                    self.walk(s, inputs, stages, i + 1, env, out);
                }
            }
        }
        env.remove(&q.id);
    }
}

pub(crate) fn run_sorted(db: &Db, q: &QBox) -> (Vec<Row>, u64) {
    let mut ex = Exec { db, work: 0 };
    let mut rows = ex.run(q);
    rows.sort();
    (rows, ex.work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qgm::{Table, base, cmp, col, eq, kc, quant, select};

    fn tiny_db() -> Db {
        Db {
            d: vec![vec![0, 1, 5], vec![1, 2, NULL]],
            e: vec![vec![0, 0, 3], vec![1, 0, NULL], vec![2, 1, 1]],
            p: vec![],
        }
    }

    #[test]
    fn a_comparison_with_null_filters_the_row_out() {
        // SELECT e.k FROM E e WHERE e.sal < 10: the row whose sal is NULL is unknown, so it is dropped.
        let q = select(
            vec![quant(1, Kind::ForEach, vec![], base(Table::E))],
            vec![cmp(Op::Lt, col(1, 2), kc(10))],
            vec![col(1, 0)],
            false,
        );
        assert_eq!(run_sorted(&tiny_db(), &q).0, vec![vec![0], vec![2]]);
    }

    #[test]
    fn left_outer_pads_with_null_and_not_exists_is_an_anti_join() {
        // D LEFT OUTER JOIN E ON e.d = d.k: department 1 has employee 2, department 0 has two.
        let outer = select(
            vec![
                quant(1, Kind::ForEach, vec![], base(Table::D)),
                quant(
                    2,
                    Kind::LeftOuter,
                    vec![eq(col(2, 1), col(1, 0)), cmp(Op::Lt, col(2, 2), kc(2))],
                    base(Table::E),
                ),
            ],
            vec![],
            vec![col(1, 0), col(2, 0)],
            false,
        );
        assert_eq!(
            run_sorted(&tiny_db(), &outer).0,
            vec![vec![0, NULL], vec![1, 2]]
        );
        // Departments with no employee whose salary is below 2: only department 0.
        let anti = select(
            vec![
                quant(1, Kind::ForEach, vec![], base(Table::D)),
                quant(
                    2,
                    Kind::NotExists,
                    vec![eq(col(2, 1), col(1, 0)), cmp(Op::Lt, col(2, 2), kc(2))],
                    base(Table::E),
                ),
            ],
            vec![],
            vec![col(1, 0)],
            false,
        );
        assert_eq!(run_sorted(&tiny_db(), &anti).0, vec![vec![0]]);
    }

    #[test]
    fn distinct_removes_duplicate_rows() {
        let q = select(
            vec![quant(1, Kind::ForEach, vec![], base(Table::E))],
            vec![],
            vec![col(1, 1)],
            true,
        );
        assert_eq!(run_sorted(&tiny_db(), &q).0, vec![vec![0], vec![1]]);
    }
}
