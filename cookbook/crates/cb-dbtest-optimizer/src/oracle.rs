//! Brute force: the meaning of `SELECT out FROM tables WHERE pred`, computed from the definition.
use query_optimizer::{BinOp, ColRef, Expr, NULL, Row};

/// Evaluate an expression over one combined row (`rows[t]` is the current row of table `t`). Comparisons with NULL are false;
/// arithmetic with NULL is NULL; a condition holds only for a non-zero, non-NULL value.
pub fn eval(e: &Expr, rows: &[Option<&Row>]) -> i64 {
    match e {
        Expr::Lit(v) => *v,
        Expr::Col(ColRef { t, c }) => rows[*t].expect("column of a table not in the query")[*c],
        Expr::Bin(op, a, b) => {
            let (x, y) = (eval(a, rows), eval(b, rows));
            match op {
                BinOp::Add | BinOp::Mul if x == NULL || y == NULL => NULL,
                BinOp::Add => x.wrapping_add(y),
                BinOp::Mul => x.wrapping_mul(y),
                _ if x == NULL || y == NULL => 0,
                BinOp::Eq => (x == y) as i64,
                BinOp::Ne => (x != y) as i64,
                BinOp::Lt => (x < y) as i64,
                BinOp::Le => (x <= y) as i64,
                BinOp::Gt => (x > y) as i64,
                BinOp::Ge => (x >= y) as i64,
            }
        }
        Expr::And(a, b) => (truthy(eval(a, rows)) && truthy(eval(b, rows))) as i64,
        Expr::Or(a, b) => (truthy(eval(a, rows)) || truthy(eval(b, rows))) as i64,
        Expr::In(a, list) => {
            let x = eval(a, rows);
            (x != NULL && list.contains(&x)) as i64
        }
    }
}

pub fn truthy(v: i64) -> bool {
    v != 0 && v != NULL
}

/// The cross product of `tables`, filtered by `pred`, projected on `out`, sorted (a bag).
pub fn answer(data: &[Vec<Row>], tables: &[usize], pred: &Expr, out: &[ColRef]) -> Vec<Row> {
    fn go<'a>(data: &'a [Vec<Row>], tables: &[usize], i: usize, cur: &mut Vec<Option<&'a Row>>, pred: &Expr, out: &[ColRef], acc: &mut Vec<Row>) {
        if i == tables.len() {
            if truthy(eval(pred, cur)) {
                acc.push(out.iter().map(|c| cur[c.t].unwrap()[c.c]).collect());
            }
            return;
        }
        for r in &data[tables[i]] {
            cur[tables[i]] = Some(r);
            go(data, tables, i + 1, cur, pred, out, acc);
        }
        cur[tables[i]] = None;
    }
    let mut acc = Vec::new();
    go(data, tables, 0, &mut vec![None; data.len()], pred, out, &mut acc);
    acc.sort();
    acc
}
