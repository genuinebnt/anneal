//! The filter language's tree: comparisons, `in` lists and ranges, `and`, `or`, `not`. It evaluates on a row's
//! metadata (two-valued: a comparison on a missing field is false) and prints back as text the parser reads.

use std::cmp::Ordering;

use crate::error::{Result, schema_err};
use crate::schema::{FieldType, Meta, Schema, Value};

// ============================================================ filter language ============================================================
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
impl CmpOp {
    pub(crate) const ALL: [CmpOp; 6] = [
        CmpOp::Eq,
        CmpOp::Ne,
        CmpOp::Lt,
        CmpOp::Le,
        CmpOp::Gt,
        CmpOp::Ge,
    ];
    pub(crate) fn symbol(self) -> &'static str {
        ["=", "!=", "<", "<=", ">", ">="][self as usize]
    }
    fn holds(self, o: Ordering) -> bool {
        match self {
            CmpOp::Eq => o == Ordering::Equal,
            CmpOp::Ne => o != Ordering::Equal,
            CmpOp::Lt => o == Ordering::Less,
            CmpOp::Le => o != Ordering::Greater,
            CmpOp::Gt => o == Ordering::Greater,
            CmpOp::Ge => o != Ordering::Less,
        }
    }
}
/// And/Or are n-ary, so a long chain `a and b and c ...` stays shallow and cannot overflow the stack when evaluated.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Filter {
    Cmp(String, CmpOp, Value),
    In(String, Vec<Value>),
    /// inclusive on both ends
    Range(String, i64, i64),
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Not(Box<Filter>),
}
impl Filter {
    /// Reference semantics, row by row. The bitmap evaluation must agree with this.
    pub(crate) fn matches(&self, meta: &Meta) -> bool {
        match self {
            // `!=` is also false on a missing field
            Filter::Cmp(f, op, v) => meta.get(f).is_some_and(|x| op.holds(x.cmp(v))),
            Filter::In(f, set) => meta.get(f).is_some_and(|x| set.contains(x)),
            Filter::Range(f, lo, hi) => {
                matches!(meta.get(f), Some(Value::Int(x)) if lo <= x && x <= hi)
            }
            Filter::And(fs) => fs.iter().all(|f| f.matches(meta)),
            Filter::Or(fs) => fs.iter().any(|f| f.matches(meta)),
            Filter::Not(f) => !f.matches(meta),
        }
    }
    pub(crate) fn type_check(&self, schema: &Schema) -> Result<()> {
        let field = |name: &str| match schema.fields.get(name) {
            None => schema_err(format!("unknown field '{name}' in filter")),
            Some(FieldType::Text) => schema_err(format!(
                "text field '{name}' cannot be filtered; use a text query"
            )),
            Some(t) => Ok(*t),
        };
        let value = |name: &str, t: FieldType, v: &Value| {
            if v.fits(t) {
                Ok(())
            } else {
                schema_err(format!("'{name}' is {}, compared with {v}", t.name()))
            }
        };
        match self {
            Filter::Cmp(f, op, v) => {
                let t = field(f)?;
                if t == FieldType::Bool && !matches!(op, CmpOp::Eq | CmpOp::Ne) {
                    return schema_err(format!("'{f}' is bool: only = and != apply"));
                }
                value(f, t, v)
            }
            Filter::In(f, set) => {
                let t = field(f)?;
                set.iter().try_for_each(|v| value(f, t, v))
            }
            Filter::Range(f, ..) => match field(f)? {
                FieldType::Int => Ok(()),
                t => schema_err(format!("range needs an int field, '{f}' is {}", t.name())),
            },
            Filter::And(fs) | Filter::Or(fs) => fs.iter().try_for_each(|f| f.type_check(schema)),
            Filter::Not(f) => f.type_check(schema),
        }
    }
}
impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let join = |f: &mut std::fmt::Formatter<'_>, fs: &[Filter], word: &str| {
            write!(f, "(")?;
            for (i, x) in fs.iter().enumerate() {
                if i > 0 {
                    write!(f, " {word} ")?;
                }
                write!(f, "{x}")?;
            }
            write!(f, ")")
        };
        match self {
            Filter::Cmp(n, op, v) => write!(f, "{n} {} {v}", op.symbol()),
            Filter::In(n, set) => write!(
                f,
                "{n} in [{}]",
                set.iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Filter::Range(n, lo, hi) => write!(f, "{n} in {lo}..{hi}"),
            Filter::And(fs) => join(f, fs, "and"),
            Filter::Or(fs) => join(f, fs, "or"),
            Filter::Not(x) => write!(f, "not {x}"),
        }
    }
}
