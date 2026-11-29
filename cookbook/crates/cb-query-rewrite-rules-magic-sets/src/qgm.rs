//! The catalog and the Query Graph Model (QGM). Three tables with a NOT NULL key in column 0 and NOT NULL foreign keys.
//! A query is a tree of BOXES: a `Base` box is a stored table, a `Select` box owns QUANTIFIERS (how each input feeds
//! the box), PREDICATES, a HEAD and a DISTINCT flag. Builders and an EXPLAIN-style printer come at the end.

pub(crate) const NULL: i64 = i64::MIN;
pub(crate) type Row = Vec<i64>;

/// Three tables, each (key, fk-or-attr, attr). D(k,region,size); E(k,d,sal) with E.d -> D.k; P(k,e,amt) with P.e -> E.k.
/// Column 0 is a NOT NULL unique key; the FK columns are NOT NULL and reference existing parents.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Table {
    D,
    E,
    P,
}
pub(crate) const TABLES: [Table; 3] = [Table::D, Table::E, Table::P];
impl Table {
    pub(crate) fn fk(self, col: usize) -> Option<Table> {
        match (self, col) {
            (Table::E, 1) => Some(Table::D),
            (Table::P, 1) => Some(Table::E),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Table::D => "D",
            Table::E => "E",
            Table::P => "P",
        }
    }
}

pub(crate) struct Db {
    pub(crate) d: Vec<Row>,
    pub(crate) e: Vec<Row>,
    pub(crate) p: Vec<Row>,
}
impl Db {
    pub(crate) fn table(&self, t: Table) -> &Vec<Row> {
        match t {
            Table::D => &self.d,
            Table::E => &self.e,
            Table::P => &self.p,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Expr {
    Col(usize, usize), // (quantifier id, column)
    Const(i64),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Op {
    Eq,
    Ne,
    Lt,
}
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Pred {
    True,
    False,
    Cmp(Op, Expr, Expr),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    ForEach,
    LeftOuter,
    Exists,
    NotExists,
}
#[derive(Clone, Debug)]
pub(crate) struct Quant {
    pub(crate) id: usize, // unique across the whole query, so merged boxes never clash
    pub(crate) kind: Kind,
    pub(crate) on: Vec<Pred>, // join condition for LEFT OUTER, correlation condition for EXISTS / NOT EXISTS
    pub(crate) input: QBox,
}
#[derive(Clone, Debug)]
pub(crate) struct Select {
    pub(crate) quants: Vec<Quant>,
    pub(crate) preds: Vec<Pred>,
    pub(crate) head: Vec<Expr>,
    pub(crate) distinct: bool,
}
#[derive(Clone, Debug)]
pub(crate) enum QBox {
    Base(Table),
    Select(Select),
}
impl QBox {
    pub(crate) fn arity(&self) -> usize {
        match self {
            QBox::Base(_) => 3,
            QBox::Select(s) => s.head.len(),
        }
    }
}

impl Expr {
    pub(crate) fn mentions(&self, id: usize) -> bool {
        matches!(self, Expr::Col(q, _) if *q == id)
    }
    fn subst(&self, f: &dyn Fn(usize, usize) -> Option<Expr>) -> Expr {
        match self {
            Expr::Col(q, c) => f(*q, *c).unwrap_or_else(|| self.clone()),
            k => k.clone(),
        }
    }
}
impl Pred {
    pub(crate) fn subst(&self, f: &dyn Fn(usize, usize) -> Option<Expr>) -> Pred {
        match self {
            Pred::Cmp(op, a, b) => Pred::Cmp(*op, a.subst(f), b.subst(f)),
            p => p.clone(),
        }
    }
    pub(crate) fn mentions(&self, id: usize) -> bool {
        matches!(self, Pred::Cmp(_, a, b) if a.mentions(id) || b.mentions(id))
    }
    pub(crate) fn quants(&self) -> Vec<usize> {
        let mut v = vec![];
        if let Pred::Cmp(_, a, b) = self {
            for e in [a, b] {
                if let Expr::Col(q, _) = e
                    && !v.contains(q)
                {
                    v.push(*q);
                }
            }
        }
        v
    }
    /// Equality is symmetric, so `a = b` and `b = a` are the same fact.
    pub(crate) fn same(&self, o: &Pred) -> bool {
        match (self, o) {
            (Pred::Cmp(Op::Eq, a, b), Pred::Cmp(Op::Eq, c, d)) => {
                (a == c && b == d) || (a == d && b == c)
            }
            _ => self == o,
        }
    }
}

pub(crate) fn subst_select(s: &mut Select, f: &dyn Fn(usize, usize) -> Option<Expr>) {
    s.preds = s.preds.iter().map(|p| p.subst(f)).collect();
    s.head = s.head.iter().map(|e| e.subst(f)).collect();
    for q in &mut s.quants {
        q.on = q.on.iter().map(|p| p.subst(f)).collect();
    }
}

// ---------------------------------------------------------------- builders and printing
pub(crate) fn col(q: usize, c: usize) -> Expr {
    Expr::Col(q, c)
}
pub(crate) fn kc(v: i64) -> Expr {
    Expr::Const(v)
}
pub(crate) fn cmp(op: Op, a: Expr, b: Expr) -> Pred {
    Pred::Cmp(op, a, b)
}
pub(crate) fn eq(a: Expr, b: Expr) -> Pred {
    Pred::Cmp(Op::Eq, a, b)
}
pub(crate) fn base(t: Table) -> QBox {
    QBox::Base(t)
}
pub(crate) fn quant(id: usize, kind: Kind, on: Vec<Pred>, input: QBox) -> Quant {
    Quant {
        id,
        kind,
        on,
        input,
    }
}
pub(crate) fn select(
    quants: Vec<Quant>,
    preds: Vec<Pred>,
    head: Vec<Expr>,
    distinct: bool,
) -> QBox {
    QBox::Select(Select {
        quants,
        preds,
        head,
        distinct,
    })
}

fn fe(e: &Expr) -> String {
    match e {
        Expr::Col(q, c) => format!("q{q}.{c}"),
        Expr::Const(k) => k.to_string(),
    }
}
fn fp(p: &Pred) -> String {
    match p {
        Pred::True => "TRUE".into(),
        Pred::False => "FALSE".into(),
        Pred::Cmp(op, a, b) => {
            let o = match op {
                Op::Eq => "=",
                Op::Ne => "<>",
                Op::Lt => "<",
            };
            format!("{} {o} {}", fe(a), fe(b))
        }
    }
}
fn join_preds(ps: &[Pred]) -> String {
    ps.iter().map(fp).collect::<Vec<_>>().join(" AND ")
}

/// EXPLAIN-style rendering of a query graph.
fn show(b: &QBox, ind: usize, out: &mut String) {
    let pad = " ".repeat(ind);
    match b {
        QBox::Base(t) => out.push_str(&format!("{pad}BASE {}\n", t.name())),
        QBox::Select(s) => {
            let head: Vec<_> = s.head.iter().map(fe).collect();
            let d = if s.distinct { "DISTINCT " } else { "" };
            out.push_str(&format!("{pad}SELECT {d}[{}]\n", head.join(", ")));
            if !s.preds.is_empty() {
                out.push_str(&format!("{pad}  WHERE {}\n", join_preds(&s.preds)));
            }
            for q in &s.quants {
                let on = if q.on.is_empty() {
                    String::new()
                } else {
                    format!(" ON {}", join_preds(&q.on))
                };
                out.push_str(&format!("{pad}  q{} {:?}{on}\n", q.id, q.kind));
                show(&q.input, ind + 6, out);
            }
        }
    }
}
pub(crate) fn render(b: &QBox) -> String {
    let mut s = String::new();
    show(b, 2, &mut s);
    s
}
