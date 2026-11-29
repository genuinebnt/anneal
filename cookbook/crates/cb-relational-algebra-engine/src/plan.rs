//! Plans: one variant per operator of the algebra (select, project, rename, distinct, the bag set operators, cross,
//! theta, natural, semi and anti joins, division, grouping). A plan knows its children, prints as a tree, and
//! computes its output schema, type-checking every predicate on the way.

use std::fmt::Write as _;

use crate::expr::Expr;
use crate::relation::{Catalog, Schema, Type, pos};
use Plan::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AggFn {
    Count,
    Sum,
    Min,
    Max,
}
#[derive(Clone, Debug)]
pub(crate) enum Plan {
    Scan(String),
    Select(Expr, Box<Plan>),
    Project(Vec<String>, Box<Plan>),
    Rename(Vec<(String, String)>, Box<Plan>),
    Distinct(Box<Plan>),
    UnionAll(Box<Plan>, Box<Plan>),
    Intersect(Box<Plan>, Box<Plan>),
    Except(Box<Plan>, Box<Plan>),
    Cross(Box<Plan>, Box<Plan>),
    Join(Expr, Box<Plan>, Box<Plan>),
    Natural(Box<Plan>, Box<Plan>),
    Semi(Expr, Box<Plan>, Box<Plan>),
    Anti(Expr, Box<Plan>, Box<Plan>),
    Divide(Box<Plan>, Box<Plan>),
    Aggregate {
        group: Vec<String>,
        aggs: Vec<(AggFn, String, String)>,
        input: Box<Plan>,
    }, // (fn, input col, output name)
}

pub(crate) fn b(p: Plan) -> Box<Plan> {
    Box::new(p)
}
pub(crate) fn scan(n: &str) -> Plan {
    Scan(n.into())
}
pub(crate) fn select(e: Expr, p: Plan) -> Plan {
    Select(e, b(p))
}
pub(crate) fn project(cols: &[&str], p: Plan) -> Plan {
    Project(cols.iter().map(|c| c.to_string()).collect(), b(p))
}
pub(crate) fn cross(l: Plan, r: Plan) -> Plan {
    Cross(b(l), b(r))
}
pub(crate) fn natural(l: Plan, r: Plan) -> Plan {
    Natural(b(l), b(r))
}

impl Plan {
    fn children(&self) -> Vec<&Plan> {
        match self {
            Scan(_) => vec![],
            Select(_, p) | Project(_, p) | Rename(_, p) | Distinct(p) => vec![p],
            Aggregate { input, .. } => vec![input],
            UnionAll(l, r)
            | Intersect(l, r)
            | Except(l, r)
            | Cross(l, r)
            | Join(_, l, r)
            | Natural(l, r)
            | Semi(_, l, r)
            | Anti(_, l, r)
            | Divide(l, r) => vec![l, r],
        }
    }
    /// Rebuild this node with each child replaced by `f(child)`.
    pub(crate) fn map_children(&self, f: &mut dyn FnMut(&Plan) -> Plan) -> Plan {
        match self {
            Scan(n) => Scan(n.clone()),
            Select(e, p) => Select(e.clone(), b(f(p))),
            Project(c, p) => Project(c.clone(), b(f(p))),
            Rename(m, p) => Rename(m.clone(), b(f(p))),
            Distinct(p) => Distinct(b(f(p))),
            Aggregate { group, aggs, input } => Aggregate {
                group: group.clone(),
                aggs: aggs.clone(),
                input: b(f(input)),
            },
            UnionAll(l, r) => UnionAll(b(f(l)), b(f(r))),
            Intersect(l, r) => Intersect(b(f(l)), b(f(r))),
            Except(l, r) => Except(b(f(l)), b(f(r))),
            Cross(l, r) => Cross(b(f(l)), b(f(r))),
            Join(e, l, r) => Join(e.clone(), b(f(l)), b(f(r))),
            Natural(l, r) => Natural(b(f(l)), b(f(r))),
            Semi(e, l, r) => Semi(e.clone(), b(f(l)), b(f(r))),
            Anti(e, l, r) => Anti(e.clone(), b(f(l)), b(f(r))),
            Divide(l, r) => Divide(b(f(l)), b(f(r))),
        }
    }
    pub(crate) fn label(&self) -> String {
        match self {
            Scan(n) => n.clone(),
            Select(e, _) => format!("σ[{}]", e.show(true)),
            Project(c, _) => format!("π[{}]", c.join(",")),
            Rename(m, _) => format!(
                "ρ[{}]",
                m.iter()
                    .map(|(a, b)| format!("{a}→{b}"))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Distinct(_) => "δ".into(),
            UnionAll(..) => "∪ALL".into(),
            Intersect(..) => "∩".into(),
            Except(..) => "−".into(),
            Cross(..) => "×".into(),
            Join(e, ..) => format!("⋈[{}]", e.show(true)),
            Natural(..) => "⋈".into(),
            Semi(e, ..) => format!("⋉[{}]", e.show(true)),
            Anti(e, ..) => format!("▷[{}]", e.show(true)),
            Divide(..) => "÷".into(),
            Aggregate { group, aggs, .. } => {
                let a: Vec<String> = aggs
                    .iter()
                    .map(|(f, c, o)| format!("{f:?}({c})→{o}").to_lowercase())
                    .collect();
                format!("γ[{}; {}]", group.join(","), a.join(", "))
            }
        }
    }
    /// Indented tree printer: one node per line, children below with a branch marker.
    pub(crate) fn tree(&self) -> String {
        fn go(p: &Plan, depth: usize, out: &mut String) {
            let _ = writeln!(
                out,
                "{}{}{}",
                "  ".repeat(depth),
                if depth > 0 { "└ " } else { "" },
                p.label()
            );
            for c in p.children() {
                go(c, depth + 1, out);
            }
        }
        let mut s = String::new();
        go(self, 0, &mut s);
        s
    }

    /// Output schema, with full type checking of every predicate.
    pub(crate) fn schema(&self, cat: &Catalog) -> Result<Schema, String> {
        let same = |l: &Schema, r: &Schema| {
            if l == r {
                Ok(l.clone())
            } else {
                Err(format!("schema mismatch {l:?} vs {r:?}"))
            }
        };
        let concat = |l: Schema, r: Schema| -> Result<Schema, String> {
            if let Some((n, _)) = l.iter().find(|(n, _)| r.iter().any(|(m, _)| m == n)) {
                return Err(format!("duplicate column {n}; rename first"));
            }
            Ok(l.into_iter().chain(r).collect())
        };
        match self {
            Scan(n) => cat.get(n).cloned().ok_or(format!("unknown table {n}")),
            Select(e, p) => {
                let s = p.schema(cat)?;
                (e.typecheck(&s)? == Type::Bool)
                    .then_some(s)
                    .ok_or("predicate must be Bool".into())
            }
            Project(cs, p) => {
                let s = p.schema(cat)?;
                cs.iter().map(|c| Ok(s[pos(&s, c)?].clone())).collect()
            }
            Rename(m, p) => {
                let mut s = p.schema(cat)?;
                for (old, new) in m {
                    let i = pos(&s, old)?;
                    s[i].0 = new.clone();
                }
                Ok(s)
            }
            Distinct(p) => p.schema(cat),
            UnionAll(l, r) | Intersect(l, r) | Except(l, r) => {
                same(&l.schema(cat)?, &r.schema(cat)?)
            }
            Cross(l, r) => concat(l.schema(cat)?, r.schema(cat)?),
            Join(e, l, r) | Semi(e, l, r) | Anti(e, l, r) => {
                let (ls, rs) = (l.schema(cat)?, r.schema(cat)?);
                let both = concat(ls.clone(), rs)?;
                if e.typecheck(&both)? != Type::Bool {
                    return Err("join predicate must be Bool".into());
                }
                Ok(if matches!(self, Join(..)) { both } else { ls })
            }
            Natural(l, r) => {
                let (ls, rs) = (l.schema(cat)?, r.schema(cat)?);
                for (n, t) in &rs {
                    if let Some((_, lt)) = ls.iter().find(|(m, _)| m == n)
                        && lt != t
                    {
                        return Err(format!("shared column {n} has two types"));
                    }
                }
                Ok(ls
                    .iter()
                    .cloned()
                    .chain(
                        rs.iter()
                            .filter(|(n, _)| !ls.iter().any(|(m, _)| m == n))
                            .cloned(),
                    )
                    .collect())
            }
            Divide(l, r) => {
                let (ls, rs) = (l.schema(cat)?, r.schema(cat)?);
                for c in &rs {
                    if !ls.contains(c) {
                        return Err(format!("divisor column {} missing in dividend", c.0));
                    }
                }
                Ok(ls.into_iter().filter(|c| !rs.contains(c)).collect())
            }
            Aggregate { group, aggs, input } => {
                let s = input.schema(cat)?;
                let mut out: Schema = group
                    .iter()
                    .map(|g| Ok(s[pos(&s, g)?].clone()))
                    .collect::<Result<_, String>>()?;
                for (f, c, name) in aggs {
                    let t = if *f == AggFn::Count {
                        Type::Int
                    } else {
                        s[pos(&s, c)?].1
                    };
                    if *f == AggFn::Sum && t != Type::Int {
                        return Err("SUM needs Int".into());
                    }
                    out.push((name.clone(), if *f == AggFn::Count { Type::Int } else { t }));
                }
                Ok(out)
            }
        }
    }
}
