//! The syntax tree the parser builds: expressions, select items (with the aggregate functions) and the three
//! statements.

use crate::value::{Ty, Value};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Lit(Value),
    Col(String),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    IsNull(Box<Expr>, bool), // bool: negated (IS NOT NULL)
    Bin(BinOp, Box<Expr>, Box<Expr>),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AggFn {
    Count,
    Sum,
    Min,
    Max,
}
impl AggFn {
    pub(crate) fn from_name(s: &str) -> Option<AggFn> {
        Some(match s {
            "count" => AggFn::Count,
            "sum" => AggFn::Sum,
            "min" => AggFn::Min,
            "max" => AggFn::Max,
            _ => return None,
        })
    }
}
#[derive(Debug, Clone)]
pub(crate) enum Item {
    Star,
    Expr(Expr, String),
    Agg {
        f: AggFn,
        col: Option<String>,
        name: String,
    }, // col None = COUNT(*)
}
#[derive(Debug, Clone)]
pub(crate) struct Select {
    pub(crate) items: Vec<Item>,
    pub(crate) table: String,
    pub(crate) filter: Option<Expr>,
    pub(crate) group_by: Option<String>,
    pub(crate) order_by: Option<(String, bool)>, // (column, descending)
    pub(crate) limit: Option<usize>,
}
#[derive(Debug, Clone)]
pub(crate) enum Stmt {
    Create {
        name: String,
        cols: Vec<(String, Ty)>,
    },
    Insert {
        table: String,
        rows: Vec<Vec<Expr>>,
    },
    Select(Select),
}
