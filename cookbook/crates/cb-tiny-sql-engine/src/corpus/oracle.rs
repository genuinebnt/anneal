//! The random tables and predicates for the property tests. A `Pred` prints itself as SQL and also evaluates
//! itself with plain Rust `Option<bool>` logic: that second, independent answer is the oracle.

use crate::database::Database;

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const GRPS: [&str; 4] = ["a", "b", "c", "it's"];
#[derive(Clone)]
pub(crate) struct OracleRow {
    pub(crate) id: i64,
    pub(crate) score: Option<i64>,
    pub(crate) grp: Option<&'static str>,
    flag: Option<bool>,
}

/// Random predicate tree that can both print itself as SQL and evaluate itself with plain Rust `Option<bool>` logic.
pub(crate) enum Pred {
    Score(&'static str, i64),
    Arith(&'static str, i64), // score + id * 2 <op> k
    Grp(&'static str, &'static str),
    Flag(bool),
    IsNull(usize, bool),
    Not(Box<Pred>),
    And(Box<Pred>, Box<Pred>),
    Or(Box<Pred>, Box<Pred>),
}
const OPS: [&str; 6] = ["=", "<>", "<", "<=", ">", ">="];
fn cmp_op<T: Ord>(op: &str, a: &T, b: &T) -> bool {
    match op {
        "=" => a == b,
        "<>" => a != b,
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        _ => a >= b,
    }
}
impl Pred {
    pub(crate) fn random(r: &mut Rng, depth: u32) -> Pred {
        let op = OPS[r.below(6) as usize];
        match r.below(if depth == 0 { 6 } else { 9 }) {
            0 => Pred::Score(op, r.below(30) as i64 - 15),
            1 => Pred::Arith(op, r.below(60) as i64 - 10),
            2 => Pred::Grp(op, GRPS[r.below(4) as usize]),
            3 => Pred::Flag(r.below(2) == 0),
            4 => Pred::IsNull(1 + r.below(3) as usize, r.below(2) == 0),
            5 => Pred::Score(op, r.below(30) as i64 - 15),
            6 => Pred::Not(Box::new(Pred::random(r, depth - 1))),
            7 => Pred::And(
                Box::new(Pred::random(r, depth - 1)),
                Box::new(Pred::random(r, depth - 1)),
            ),
            _ => Pred::Or(
                Box::new(Pred::random(r, depth - 1)),
                Box::new(Pred::random(r, depth - 1)),
            ),
        }
    }
    pub(crate) fn sql(&self) -> String {
        match self {
            Pred::Score(op, k) => format!("score {op} {k}"),
            Pred::Arith(op, k) => format!("score + id * 2 {op} {k}"),
            Pred::Grp(op, g) => format!("grp {op} '{}'", g.replace('\'', "''")),
            Pred::Flag(b) => format!("flag = {b}"),
            Pred::IsNull(c, neg) => format!(
                "{} IS {}NULL",
                ["id", "score", "grp", "flag"][*c],
                if *neg { "NOT " } else { "" }
            ),
            Pred::Not(p) => format!("NOT ({})", p.sql()),
            Pred::And(a, b) => format!("({}) AND ({})", a.sql(), b.sql()),
            Pred::Or(a, b) => format!("({}) OR ({})", a.sql(), b.sql()),
        }
    }
    pub(crate) fn eval(&self, r: &OracleRow) -> Option<bool> {
        match self {
            Pred::Score(op, k) => r.score.map(|s| cmp_op(op, &s, k)),
            Pred::Arith(op, k) => r.score.map(|s| cmp_op(op, &(s + r.id * 2), k)),
            Pred::Grp(op, g) => r.grp.map(|x| cmp_op(op, &x, g)),
            Pred::Flag(b) => r.flag.map(|f| f == *b),
            Pred::IsNull(c, neg) => {
                Some([false, r.score.is_none(), r.grp.is_none(), r.flag.is_none()][*c] != *neg)
            }
            Pred::Not(p) => p.eval(r).map(|v| !v),
            Pred::And(a, b) => match (a.eval(r), b.eval(r)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            Pred::Or(a, b) => match (a.eval(r), b.eval(r)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
        }
    }
}

pub(crate) fn random_table(r: &mut Rng, db: &mut Database) -> Vec<OracleRow> {
    db.execute("CREATE TABLE t (id INT, score INT, grp TEXT, flag BOOL)")
        .unwrap();
    let n = r.below(40) as usize;
    let rows: Vec<OracleRow> = (0..n as i64)
        .map(|id| OracleRow {
            id,
            score: (r.below(5) != 0).then(|| r.below(30) as i64 - 15),
            grp: (r.below(5) != 0).then(|| GRPS[r.below(4) as usize]),
            flag: (r.below(5) != 0).then(|| r.below(2) == 0),
        })
        .collect();
    if !rows.is_empty() {
        let lit = |o: Option<String>| o.unwrap_or_else(|| "NULL".into());
        let tuples: Vec<String> = rows
            .iter()
            .map(|x| {
                let grp = x.grp.map(|g| format!("'{}'", g.replace('\'', "''")));
                format!(
                    "({}, {}, {}, {})",
                    x.id,
                    lit(x.score.map(|s| s.to_string())),
                    lit(grp),
                    lit(x.flag.map(|f| f.to_string()))
                )
            })
            .collect();
        db.execute(&format!("INSERT INTO t VALUES {}", tuples.join(", ")))
            .unwrap();
    }
    rows
}
