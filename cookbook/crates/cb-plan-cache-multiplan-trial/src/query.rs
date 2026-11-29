//! Queries, the SQL text they print as, and the FINGERPRINT the plan cache keys on: lowercase, literals become `?`,
//! conjuncts are sorted and IN lists collapse. Hints stay in the fingerprint, because they select a different plan.

use crate::catalog::{COLS, T};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pred {
    pub(crate) c: usize,
    pub(crate) lo: i64,
    pub(crate) hi: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Hint {
    Seq,
    Index(usize),
    Build(usize), // table to build the hash join on
}

#[derive(Clone, Debug)]
pub(crate) struct Query {
    pub(crate) preds: Vec<Pred>,
    pub(crate) join: bool, // join U on t.c = u.c and count the pairs
    pub(crate) hints: Vec<Hint>,
}

pub(crate) fn sql(q: &Query) -> String {
    let hint = q
        .hints
        .iter()
        .map(|h| match h {
            Hint::Seq => "SEQ".to_string(),
            Hint::Index(c) => format!("INDEX({})", COLS[*c]),
            Hint::Build(t) => format!("BUILD({})", if *t == T { "t" } else { "u" }),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut conj: Vec<String> = vec![];
    for p in &q.preds {
        if p.lo == p.hi {
            conj.push(format!("{} = {}", COLS[p.c], p.lo));
        } else {
            conj.push(format!("{} >= {}", COLS[p.c], p.lo));
            conj.push(format!("{} <= {}", COLS[p.c], p.hi));
        }
    }
    format!(
        "SELECT {}count(*) FROM t{} {}",
        if hint.is_empty() {
            String::new()
        } else {
            format!("/*+ {hint} */ ")
        },
        if q.join { " JOIN u ON t.c = u.c" } else { "" },
        if conj.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conj.join(" AND "))
        }
    )
}

/// Normalise: lowercase, literals -> ?, conjuncts sorted, IN lists collapsed, whitespace squeezed. Hints stay: they select a different plan.
pub(crate) fn fingerprint(sql: &str) -> String {
    let s = sql.to_lowercase();
    let (head, tail) = match s.find(" where ") {
        Some(i) => (&s[..i], &s[i + 7..]),
        None => (&s[..], ""),
    };
    let strip = |t: &str| -> String {
        let mut out = String::new();
        let mut in_num = false;
        let mut in_list = false;
        for ch in t.chars() {
            if in_list {
                if ch == ')' {
                    in_list = false;
                    out.push_str("(?)");
                }
                continue;
            }
            if ch.is_ascii_digit() || (ch == '-' && !in_num && out.ends_with(' ')) {
                if !in_num {
                    out.push('?');
                }
                in_num = true;
                continue;
            }
            in_num = false;
            if out.ends_with(" in ") && ch == '(' {
                in_list = true;
                continue;
            }
            out.push(ch);
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut conj: Vec<String> = tail
        .split(" and ")
        .filter(|c| !c.trim().is_empty())
        .map(&strip)
        .collect();
    conj.sort();
    format!("{} where {}", strip(head), conj.join(" and "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sql_text_shows_hints_ranges_and_points() {
        let q = Query {
            preds: vec![Pred { c: 0, lo: 1, hi: 9 }, Pred { c: 2, lo: 4, hi: 4 }],
            join: true,
            hints: vec![Hint::Index(0), Hint::Build(T)],
        };
        assert_eq!(
            sql(&q),
            "SELECT /*+ INDEX(a) BUILD(t) */ count(*) FROM t JOIN u ON t.c = u.c WHERE a >= 1 AND a <= 9 AND c = 4"
        );
    }

    #[test]
    fn negative_literals_and_extra_spaces_do_not_change_the_fingerprint() {
        assert_eq!(
            fingerprint("SELECT count(*) FROM t WHERE a >= -5"),
            fingerprint("select count(*)   from t where a >= 17")
        );
        assert_eq!(
            fingerprint("SELECT count(*) FROM t"),
            "select count(*) from t where "
        );
    }
}
