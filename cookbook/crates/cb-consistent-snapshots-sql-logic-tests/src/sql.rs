//! The SQL subset: values (`Option<i64>`, so NULL is `None` and booleans are 1 / 0 / NULL), expressions with
//! three-valued logic, SELECT with joins, and the statements. `eval` records the coverage features it reaches.

use std::collections::BTreeSet;

pub(crate) type Val = Option<i64>; // None = SQL NULL; booleans are 1 / 0 / NULL
pub(crate) type Row = Vec<Val>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub(crate) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Add,
}
impl Op {
    pub(crate) fn sql(self) -> &'static str {
        ["=", "<>", "<", "<=", ">", ">=", "AND", "OR", "+"][self as usize]
    }
    /// Binding power for the precedence-climbing parser: OR < AND < NOT(3) < comparison < +
    pub(crate) fn power(self) -> u8 {
        match self {
            Op::Or => 1,
            Op::And => 2,
            Op::Add => 5,
            _ => 4,
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Expr {
    Col(String), // "t.a"
    Lit(Val),
    Bin(Op, Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    IsNull(Box<Expr>),
}
impl Expr {
    pub(crate) fn sql(&self) -> String {
        match self {
            Expr::Col(c) => c.clone(),
            Expr::Lit(v) => v.map_or("NULL".into(), |i| i.to_string()),
            Expr::Bin(o, a, b) => format!("({} {} {})", a.sql(), o.sql(), b.sql()),
            Expr::Not(a) => format!("(NOT {})", a.sql()),
            Expr::IsNull(a) => format!("({} IS NULL)", a.sql()),
        }
    }
    pub(crate) fn size(&self) -> usize {
        match self {
            Expr::Col(_) | Expr::Lit(_) => 1,
            Expr::Bin(_, a, b) => 1 + a.size() + b.size(),
            Expr::Not(a) | Expr::IsNull(a) => 1 + a.size(),
        }
    }
    pub(crate) fn tables(&self, out: &mut BTreeSet<String>) {
        match self {
            Expr::Col(c) => {
                out.insert(c.split('.').next().unwrap().to_string());
            }
            Expr::Lit(_) => {}
            Expr::Bin(_, a, b) => {
                a.tables(out);
                b.tables(out);
            }
            Expr::Not(a) | Expr::IsNull(a) => a.tables(out),
        }
    }
    fn kind(&self) -> String {
        match self {
            Expr::Col(c) => format!("col:{}", &c[..1]),
            Expr::Lit(v) => {
                if v.is_none() {
                    "null".into()
                } else {
                    "int".into()
                }
            }
            Expr::Bin(o, _, _) => o.sql().into(),
            Expr::Not(_) => "NOT".into(),
            Expr::IsNull(_) => "ISNULL".into(),
        }
    }
}

/// Three-valued logic: this one function is shared by both engines (so differential testing cannot see bugs in it).
pub(crate) fn apply(op: Op, a: Val, b: Val) -> Val {
    let truth = |v: Val| v.map(|x| x != 0);
    match op {
        Op::And => match (truth(a), truth(b)) {
            (Some(false), _) | (_, Some(false)) => Some(0),
            (Some(true), Some(true)) => Some(1),
            _ => None,
        },
        Op::Or => match (truth(a), truth(b)) {
            (Some(true), _) | (_, Some(true)) => Some(1),
            (Some(false), Some(false)) => Some(0),
            _ => None,
        },
        _ => {
            let (a, b) = (a?, b?); // every comparison and + is NULL-propagating
            Some(match op {
                Op::Eq => (a == b) as i64,
                Op::Ne => (a != b) as i64,
                Op::Lt => (a < b) as i64,
                Op::Le => (a <= b) as i64,
                Op::Gt => (a > b) as i64,
                Op::Ge => (a >= b) as i64,
                Op::Add => a.wrapping_add(b),
                Op::And | Op::Or => unreachable!(),
            })
        }
    }
}

pub(crate) type Coverage = BTreeSet<String>;
pub(crate) fn eval(
    e: &Expr,
    cols: &[String],
    row: &[Val],
    cov: &mut Coverage,
) -> Result<Val, String> {
    Ok(match e {
        Expr::Col(c) => {
            row[cols
                .iter()
                .position(|x| x == c)
                .ok_or_else(|| format!("no such column: {c}"))?]
        }
        Expr::Lit(v) => *v,
        Expr::Bin(o, a, b) => {
            let (x, y) = (eval(a, cols, row, cov)?, eval(b, cols, row, cov)?);
            let r = apply(*o, x, y);
            cov.insert(format!(
                "{}({},{})->{:?}",
                o.sql(),
                a.kind(),
                b.kind(),
                r.map(|v| v.signum())
            ));
            r
        }
        Expr::Not(a) => {
            let r = eval(a, cols, row, cov)?.map(|v| (v == 0) as i64);
            cov.insert(format!("NOT({})->{r:?}", a.kind()));
            r
        }
        Expr::IsNull(a) => {
            let r = Some(eval(a, cols, row, cov)?.is_none() as i64);
            cov.insert(format!("ISNULL({})->{r:?}", a.kind()));
            r
        }
    })
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Join {
    pub(crate) table: String,
    pub(crate) left_outer: bool,
    pub(crate) on: Expr,
}
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Select {
    pub(crate) items: Option<Vec<Expr>>, // None = *
    pub(crate) from: String,
    pub(crate) join: Option<Join>,
    pub(crate) filter: Option<Expr>,
}
impl Select {
    pub(crate) fn sql(&self) -> String {
        let items = self.items.as_ref().map_or("*".into(), |v| {
            v.iter().map(Expr::sql).collect::<Vec<_>>().join(", ")
        });
        let mut s = format!("SELECT {items} FROM {}", self.from);
        if let Some(j) = &self.join {
            s += &format!(
                " {}JOIN {} ON {}",
                if j.left_outer { "LEFT " } else { "" },
                j.table,
                j.on.sql()
            );
        }
        if let Some(f) = &self.filter {
            s += &format!(" WHERE {}", f.sql());
        }
        s
    }
}
#[derive(Debug)]
pub(crate) enum Stmt {
    Create(String, Vec<String>),
    Insert(String, Vec<Row>),
    Select(Select),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_is_unknown_and_and_or_absorb_it_where_sql_says() {
        assert_eq!(apply(Op::Eq, None, Some(1)), None, "NULL = 1 is unknown");
        assert_eq!(
            apply(Op::And, Some(0), None),
            Some(0),
            "FALSE AND NULL is FALSE"
        );
        assert_eq!(
            apply(Op::Or, Some(1), None),
            Some(1),
            "TRUE OR NULL is TRUE"
        );
        assert_eq!(apply(Op::Add, Some(2), Some(3)), Some(5));
        assert_eq!(apply(Op::Add, Some(2), None), None);
    }

    #[test]
    fn expressions_print_fully_parenthesised() {
        let e = Expr::Not(Box::new(Expr::IsNull(Box::new(Expr::Col("t.a".into())))));
        assert_eq!(e.sql(), "(NOT (t.a IS NULL))");
        assert_eq!(e.size(), 3);
    }
}
