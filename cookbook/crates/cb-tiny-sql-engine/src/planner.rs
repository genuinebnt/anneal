//! The planner: a `Select` becomes a tree of operators. Scan -> Filter -> Sort -> Limit -> Project, or, with
//! aggregates, Scan -> Filter -> Aggregate -> Sort -> Limit.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{AggFn, Expr, Item, Select};
use crate::bind::{Bound, bind, col_index, expect_ty};
use crate::operators::{Aggregate, Filter, Limit, Operator, Out, Project, Scan, Sort};
use crate::value::{Res, Row, SqlError, Ty, type_err};

pub(crate) struct Table {
    pub(crate) cols: Vec<(String, Ty)>,
    pub(crate) rows: Rc<Vec<Row>>,
}

pub(crate) fn plan(
    sel: &Select,
    tables: &HashMap<String, Table>,
) -> Res<(Box<dyn Operator>, Vec<String>)> {
    let t = tables
        .get(&sel.table)
        .ok_or_else(|| SqlError::Catalog(format!("no such table `{}`", sel.table)))?;
    let mut node: Box<dyn Operator> = Box::new(Scan {
        rows: Rc::clone(&t.rows),
        at: 0,
    });
    if let Some(f) = &sel.filter {
        let (pred, ty) = bind(f, &t.cols)?;
        expect_ty(ty, Ty::Bool, "WHERE clause")?;
        node = Box::new(Filter { child: node, pred });
    }
    let aggregated =
        sel.group_by.is_some() || sel.items.iter().any(|i| matches!(i, Item::Agg { .. }));
    if aggregated {
        plan_aggregate(sel, t, node)
    } else {
        plan_plain(sel, t, node)
    }
}

fn with_sort_limit(
    sel: &Select,
    key: Option<usize>,
    mut node: Box<dyn Operator>,
) -> Box<dyn Operator> {
    if let (Some(key), Some((_, desc))) = (key, &sel.order_by) {
        node = Box::new(Sort {
            child: node,
            key,
            desc: *desc,
            sorted: None,
        });
    }
    match sel.limit {
        Some(n) => Box::new(Limit {
            child: node,
            left: n,
        }),
        None => node,
    }
}

fn plan_plain(
    sel: &Select,
    t: &Table,
    node: Box<dyn Operator>,
) -> Res<(Box<dyn Operator>, Vec<String>)> {
    let key = sel
        .order_by
        .as_ref()
        .map(|(c, _)| col_index(&t.cols, c))
        .transpose()?;
    let node = with_sort_limit(sel, key, node); // sort BEFORE project so ORDER BY can use columns that are not selected
    let (mut exprs, mut names) = (vec![], vec![]);
    for item in &sel.items {
        match item {
            Item::Star => {
                for (i, (n, _)) in t.cols.iter().enumerate() {
                    exprs.push(Bound::Col(i));
                    names.push(n.clone());
                }
            }
            Item::Expr(e, name) => {
                exprs.push(bind(e, &t.cols)?.0);
                names.push(name.clone());
            }
            Item::Agg { .. } => return type_err("aggregate in a non-aggregate query"),
        }
    }
    Ok((Box::new(Project { child: node, exprs }), names))
}

fn plan_aggregate(
    sel: &Select,
    t: &Table,
    node: Box<dyn Operator>,
) -> Res<(Box<dyn Operator>, Vec<String>)> {
    let group = sel
        .group_by
        .as_ref()
        .map(|g| col_index(&t.cols, g))
        .transpose()?;
    let (mut aggs, mut layout, mut names) = (vec![], vec![], vec![]);
    for item in &sel.items {
        match item {
            Item::Star => return type_err("* cannot be combined with aggregates"),
            Item::Expr(Expr::Col(c), name) if sel.group_by.as_deref() == Some(c) => {
                layout.push(Out::Group);
                names.push(name.clone());
            }
            Item::Expr(..) => {
                return type_err("a non-aggregate select item must be the GROUP BY column");
            }
            Item::Agg { f, col, name } => {
                let idx = col.as_ref().map(|c| col_index(&t.cols, c)).transpose()?;
                match idx {
                    None if *f != AggFn::Count => return type_err("only COUNT accepts *"),
                    Some(i) if *f == AggFn::Sum && t.cols[i].1 != Ty::Int => {
                        return type_err("SUM needs an INT column");
                    }
                    _ => {}
                }
                layout.push(Out::Agg(aggs.len()));
                aggs.push((*f, idx));
                names.push(name.clone());
            }
        }
    }
    let node: Box<dyn Operator> = Box::new(Aggregate {
        child: node,
        group,
        aggs,
        layout,
        out: None,
    });
    // after aggregation the schema is the output names, so ORDER BY resolves against those
    let key = match &sel.order_by {
        Some((c, _)) => Some(
            names
                .iter()
                .position(|n| n == c)
                .ok_or_else(|| SqlError::Catalog(format!("unknown output column `{c}`")))?,
        ),
        None => None,
    };
    Ok((with_sort_limit(sel, key, node), names))
}
