//! Stage 6, EXPLAIN: expressions and plans as text, with the estimated rows and cost of every node.

use crate::catalog::Catalog;
use crate::expr::Expr;
use crate::expr::Expr::*;
use crate::logical::Logical;
use crate::logical::Logical as L;
use crate::physical::{Op, Plan};
use crate::util::NULL;

pub(crate) fn show(e: &Expr, cat: &Catalog) -> String {
    // an operator inside an operator keeps its brackets: (a + 1) * 2 is not a + 1 * 2
    let operand = |x: &Expr| match x {
        Bin(..) => format!("({})", show(x, cat)),
        _ => show(x, cat),
    };
    match e {
        Lit(v) if *v == NULL => "NULL".into(),
        Lit(v) => v.to_string(),
        Col(c) => cat.name(*c),
        Bin(op, a, b) => format!(
            "{} {} {}",
            operand(a),
            ["=", "<>", "<", "<=", ">", ">=", "+", "*"][*op as usize],
            operand(b)
        ),
        And(a, b) => format!("({} AND {})", show(a, cat), show(b, cat)),
        Or(a, b) => format!("({} OR {})", show(a, cat), show(b, cat)),
        In(x, vs) => format!("{} IN {:?}", show(x, cat), vs),
    }
}

pub(crate) fn describe(p: &Plan, cat: &Catalog) -> String {
    let opt = |e: &Option<Expr>| {
        e.as_ref()
            .map(|e| format!(" +[{}]", show(e, cat)))
            .unwrap_or_default()
    };
    match &p.op {
        Op::SeqScan(t) => format!("SeqScan {}", cat.tables[*t].name),
        Op::IndexScan { t, c, lo, hi } => format!(
            "IndexScan {}.{} [{}..{}]",
            cat.tables[*t].name,
            cat.tables[*t].cols[*c],
            if *lo <= NULL + 1 {
                "-inf".into()
            } else {
                lo.to_string()
            },
            if *hi == i64::MAX {
                "inf".into()
            } else {
                hi.to_string()
            }
        ),
        Op::Filter(e) => format!("Filter {}", show(e, cat)),
        Op::Project(c) => format!(
            "Project {}",
            c.iter().map(|c| cat.name(*c)).collect::<Vec<_>>().join(",")
        ),
        Op::Nlj(e) => format!("NestedLoop{}", opt(e)),
        Op::HashJoin { lk, rk, resid } => format!(
            "HashJoin probe {} = build {}{}",
            cat.name(*lk),
            cat.name(*rk),
            opt(resid)
        ),
        Op::MergeJoin { lk, rk, resid } => format!(
            "MergeJoin {} = {}{}",
            cat.name(*lk),
            cat.name(*rk),
            opt(resid)
        ),
        Op::Sort(k) => format!("Sort {}", cat.name(*k)),
    }
}

pub(crate) fn explain(p: &Plan, cat: &Catalog, depth: usize, out: &mut String) {
    out.push_str(&format!(
        "{}-> {}  (rows={:.0} cost={:.1})\n",
        "   ".repeat(depth),
        describe(p, cat),
        p.rows,
        p.cost
    ));
    p.kids.iter().for_each(|k| explain(k, cat, depth + 1, out));
}
/// EXPLAIN: the plan as an indented tree, with the estimated rows and cost of every node.
pub fn explained(p: &Plan, cat: &Catalog) -> String {
    let mut s = String::new();
    explain(p, cat, 1, &mut s);
    s
}

pub(crate) fn show_logical(l: &Logical, cat: &Catalog, depth: usize, out: &mut String) {
    let pad = "   ".repeat(depth);
    match l {
        L::Scan(t) => out.push_str(&format!("{pad}Scan {}\n", cat.tables[*t].name)),
        L::Filter(p, x) => {
            out.push_str(&format!("{pad}Filter {}\n", show(p, cat)));
            show_logical(x, cat, depth + 1, out);
        }
        L::Cross(a, b) => {
            out.push_str(&format!("{pad}Cross\n"));
            show_logical(a, cat, depth + 1, out);
            show_logical(b, cat, depth + 1, out);
        }
        L::Join(p, a, b) => {
            out.push_str(&format!("{pad}Join {}\n", show(p, cat)));
            show_logical(a, cat, depth + 1, out);
            show_logical(b, cat, depth + 1, out);
        }
        L::Project(c, x) => {
            out.push_str(&format!(
                "{pad}Project {}\n",
                c.iter().map(|c| cat.name(*c)).collect::<Vec<_>>().join(",")
            ));
            show_logical(x, cat, depth + 1, out);
        }
    }
}
