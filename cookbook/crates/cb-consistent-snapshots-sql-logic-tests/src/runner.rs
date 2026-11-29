//! A sqllogictest-style runner: `statement ok`, `statement error`, `query` with a sort mode and a label, `skipif` /
//! `onlyif`, and `hash-threshold`. Completion mode lets a trusted engine write the expected output.

use std::collections::HashMap;

use crate::engine::{Db, Engine};
use crate::sql::{Coverage, Row, Select};

pub(crate) fn render(rows: &[Row], sort: &str) -> Vec<String> {
    let mut text: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| v.map_or("NULL".into(), |i| i.to_string()))
                .collect()
        })
        .collect();
    if sort == "rowsort" {
        text.sort();
    }
    let mut flat: Vec<String> = text.into_iter().flatten().collect(); // one value per line, as in the real format
    if sort == "valuesort" {
        flat.sort();
    }
    flat
}
fn fnv(lines: &[String]) -> u64 {
    lines
        .iter()
        .flat_map(|l| l.bytes().chain(*b"\n"))
        .fold(0xcbf29ce484222325, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        })
}
#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) passed: usize,
    pub(crate) skipped: usize,
    pub(crate) failures: Vec<(usize, String)>, // (1-based script line, message)
}
pub(crate) fn run_script(script: &str, engine: Engine) -> Report {
    let name = if engine == Engine::Reference {
        "reference"
    } else {
        "optimised"
    };
    let (mut db, mut rep, mut threshold) = (Db::default(), Report::default(), usize::MAX);
    let mut labels: HashMap<String, Vec<String>> = HashMap::new();
    let lines: Vec<&str> = script.lines().collect();
    let mut i = 0;
    let mut skip_next = false;
    while i < lines.len() {
        let head: Vec<&str> = lines[i].split_whitespace().collect();
        let at = i + 1;
        i += 1;
        match head.first().copied() {
            None => {}
            Some(w) if w.starts_with('#') => {}
            Some("hash-threshold") => threshold = head[1].parse().unwrap(),
            Some("skipif") => skip_next |= head[1] == name,
            Some("onlyif") => skip_next |= head[1] != name,
            Some(kind @ ("statement" | "query")) => {
                let mut sql = vec![];
                while i < lines.len() && !lines[i].trim().is_empty() && lines[i] != "----" {
                    sql.push(lines[i]);
                    i += 1;
                }
                let mut expected = vec![];
                if i < lines.len() && lines[i] == "----" {
                    i += 1;
                    while i < lines.len() && !lines[i].trim().is_empty() {
                        expected.push(lines[i].to_string());
                        i += 1;
                    }
                }
                if std::mem::take(&mut skip_next) {
                    rep.skipped += 1;
                    continue;
                }
                let result = db.execute(&sql.join(" "), engine);
                let verdict: Result<(), String> = if kind == "statement" {
                    match (head[1], result) {
                        ("ok", Ok(_)) => Ok(()),
                        ("error", Err(e)) if e.contains(&head[2..].join(" ")) => Ok(()),
                        (want, got) => Err(format!("statement {want}: got {got:?}")),
                    }
                } else {
                    // query <types: one letter per column> <sortmode> [label]
                    result.and_then(|rows| {
                        if let Some(r) = rows.iter().find(|r| r.len() != head[1].len()) {
                            return Err(format!("type string {} but row has {} columns", head[1], r.len()));
                        }
                        let got = render(&rows, head.get(2).copied().unwrap_or("nosort"));
                        if let Some(label) = head.get(3) {
                            let first = labels.entry(label.to_string()).or_insert_with(|| got.clone());
                            if *first != got {
                                return Err(format!("label {label}: result differs from an earlier query with this label"));
                            }
                        }
                        let shown = if got.len() > threshold { vec![format!("{} values hashing to {:016x}", got.len(), fnv(&got))] } else { got };
                        if shown == expected { Ok(()) } else { Err(format!("expected {expected:?}, got {shown:?}")) }
                    })
                };
                match verdict {
                    Ok(()) => rep.passed += 1,
                    Err(m) => rep.failures.push((at, m)),
                }
            }
            Some(other) => rep.failures.push((at, format!("unknown record {other}"))),
        }
    }
    rep
}

/// "Completion mode": let a trusted engine fill in the expected output, as sqllogictest does when writing a corpus.
pub(crate) fn complete(setup: &str, queries: &[Select], db: &Db, threshold: usize) -> String {
    let mut s = format!("hash-threshold {threshold}\n\n{setup}");
    for q in queries {
        let rows = db
            .select(q, Engine::Reference, &mut Coverage::new())
            .unwrap();
        let width = rows.first().map_or(1, Vec::len);
        let mut out = render(&rows, "rowsort");
        if out.len() > threshold {
            out = vec![format!(
                "{} values hashing to {:016x}",
                out.len(),
                fnv(&out)
            )];
        }
        s += &format!(
            "query {} rowsort\n{}\n----\n{}\n\n",
            "I".repeat(width),
            q.sql(),
            out.join("\n")
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rowsort_ignores_order_and_a_wrong_value_is_reported_by_line() {
        let ok = "statement ok\nCREATE TABLE t(a)\n\nstatement ok\nINSERT INTO t VALUES (2), (1)\n\n\
query I rowsort\nSELECT * FROM t\n----\n1\n2\n";
        let rep = run_script(ok, Engine::Reference);
        assert!(rep.failures.is_empty(), "{:?}", rep.failures);
        let bad = ok.replace("----\n1\n2", "----\n1\n3");
        let rep = run_script(&bad, Engine::Reference);
        assert_eq!(rep.failures.len(), 1);
        assert_eq!(rep.failures[0].0, 7, "the line of the query record");
    }

    #[test]
    fn the_result_hash_depends_on_every_line() {
        let a = fnv(&["1".into(), "2".into()]);
        assert_eq!(a, fnv(&["1".into(), "2".into()]));
        assert_ne!(a, fnv(&["1".into(), "3".into()]));
    }
}
