//! Layer 9, the line protocol: CREATE, INSERT, UPSERT, DELETE, GET, SEARCH, COUNT, FLUSH, COMPACT, CHECKPOINT and
//! METRICS, with `+`, `-ERR`, `:n` and `*n` replies as in RESP. Errors become replies, never panics.

use std::collections::{BTreeMap, BTreeSet};

use crate::db::Db;
use crate::error::{DbError, Result};
use crate::filter_parser::{Parser, Tok, lex};
use crate::query::Query;
use crate::schema::{FieldType, Meta, Metric, Schema, Value};

// ============================================================ line protocol ============================================================
/// Split at whitespace that is outside "quotes" and [brackets]; returns (byte offset, word).
pub(crate) fn words(line: &str) -> Result<Vec<(usize, &str)>> {
    let (mut out, mut start, mut quoted, mut escaped, mut depth) =
        (vec![], None, false, false, 0i32);
    for (i, c) in line.char_indices() {
        if !quoted && depth == 0 && c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, &line[s..i]));
            }
            continue;
        }
        start.get_or_insert(i);
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '[' if !quoted => depth += 1,
            ']' if !quoted => depth -= 1,
            _ => {}
        }
    }
    if quoted || depth != 0 {
        return Err(DbError::BadQuery("unbalanced quotes or brackets".into()));
    }
    out.extend(start.map(|s| (s, &line[s..])));
    Ok(out)
}
pub(crate) fn literal(s: &str) -> Result<Value> {
    match lex(s)?.as_slice() {
        [(_, Tok::Lit(v))] => Ok(v.clone()),
        _ => Err(DbError::BadQuery(format!("not a literal: {s}"))),
    }
}
fn parse_vector(s: &str) -> Result<Vec<f32>> {
    let inner = s
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| DbError::BadQuery("expected [x,y,...]".into()))?;
    inner
        .split(',')
        .map(|x| {
            x.trim()
                .parse()
                .map_err(|_| DbError::BadQuery(format!("bad number '{}'", x.trim())))
        })
        .collect()
}
pub(crate) fn number<T: std::str::FromStr>(s: Option<&&str>, what: &str) -> Result<T> {
    s.and_then(|s| s.parse().ok())
        .ok_or_else(|| DbError::BadQuery(format!("expected {what}")))
}
const CLAUSES: [&str; 6] = ["TOP", "TEXT", "WHERE", "THRESHOLD", "EF", "EXACT"];

fn run_command(db: &Db, line: &str) -> Result<String> {
    let spans = words(line)?;
    let w: Vec<&str> = spans.iter().map(|s| s.1).collect();
    let bad = |m: &str| Err(DbError::BadQuery(m.into()));
    let Some(&cmd) = w.first() else {
        return bad("empty command");
    };
    let arg = |i: usize| {
        w.get(i)
            .copied()
            .ok_or_else(|| DbError::BadQuery(format!("{cmd}: missing argument {i}")))
    };
    // commands with a fixed shape reject extra words instead of ignoring them
    let exactly = |n: usize| {
        if w.len() == n {
            Ok(())
        } else {
            Err(DbError::BadQuery(format!(
                "{cmd} takes {} arguments",
                n - 1
            )))
        }
    };
    let ok = || "+OK".to_string();
    Ok(match cmd {
        "CREATE" => {
            let name = arg(1)?;
            let (mut dim, mut metric, mut fields) = (None, Metric::L2, BTreeMap::new());
            for opt in &w[2..] {
                match opt.split_once('=') {
                    Some(("dim", v)) => dim = v.parse().ok(),
                    Some(("metric", v)) => {
                        metric = [Metric::L2, Metric::Cosine, Metric::Dot]
                            .into_iter()
                            .find(|m| m.name() == v)
                            .ok_or_else(|| DbError::BadQuery("unknown metric".into()))?
                    }
                    Some(("fields", v)) => {
                        for f in v.split(',') {
                            let parsed = f.split_once(':').and_then(|(n, t)| {
                                Some((n, FieldType::ALL.into_iter().find(|x| x.name() == t)?))
                            });
                            let Some((n, t)) = parsed else {
                                return bad("fields are name:type,...");
                            };
                            if fields.insert(n.to_string(), t).is_some() {
                                return bad("duplicate field");
                            }
                        }
                    }
                    _ => return bad("unknown option"),
                }
            }
            let Some(dim) = dim else {
                return bad("dim=N is required");
            };
            db.create_collection(
                name,
                Schema {
                    dim,
                    metric,
                    fields,
                },
            )?;
            ok()
        }
        "INSERT" | "UPSERT" => {
            let (name, id, vector) = (arg(1)?, number(w.get(2), "an id")?, parse_vector(arg(3)?)?);
            let mut meta = Meta::new();
            for pair in &w[4..] {
                let Some((k, v)) = pair.split_once('=') else {
                    return bad("metadata is key=literal");
                };
                if meta.insert(k.to_string(), literal(v)?).is_some() {
                    return bad("duplicate metadata key");
                }
            }
            if cmd == "INSERT" {
                db.insert(name, id, &vector, meta)?
            } else {
                db.upsert(name, id, &vector, meta)?
            }
            ok()
        }
        "GET" => {
            exactly(3)?;
            match db.get(arg(1)?, number(w.get(2), "an id")?)? {
                None => "_".into(),
                Some(r) => {
                    let v: Vec<String> = r.vector.iter().map(|x| format!("{x}")).collect();
                    let m: Vec<String> = r.meta.iter().map(|(k, v)| format!(" {k}={v}")).collect();
                    format!("+[{}]{}", v.join(","), m.concat())
                }
            }
        }
        "DELETE" => {
            exactly(3)?;
            format!(":{}", db.delete(arg(1)?, number(w.get(2), "an id")?)? as u8)
        }
        "SEARCH" => {
            let name = arg(1)?;
            let mut b = Query::builder();
            let mut i = 2;
            if let Some(v) = w.get(i).filter(|v| v.starts_with('[')) {
                b = b.vector(&parse_vector(v)?);
                i += 1;
            }
            let mut seen = BTreeSet::new();
            while i < w.len() {
                let clause = w[i];
                if !seen.insert(clause) {
                    return bad("clause given twice");
                }
                i += 1;
                match clause {
                    "TOP" => b = b.top_k(number(w.get(i), "a count after TOP")?),
                    "TEXT" => match literal(arg(i)?)? {
                        Value::Str(s) => b = b.text(&s),
                        _ => return bad("TEXT needs a quoted string"),
                    },
                    "THRESHOLD" => {
                        b = b.max_distance(number(w.get(i), "a number after THRESHOLD")?)
                    }
                    "EF" => b = b.ef(number(w.get(i), "a count after EF")?),
                    "EXACT" => {
                        b = b.exact(true);
                        continue;
                    }
                    "WHERE" => {
                        // the expression runs to the next clause keyword (upper case) or the end of the line
                        let end = (i..w.len())
                            .find(|&j| CLAUSES.contains(&w[j]))
                            .unwrap_or(w.len());
                        if end == i {
                            return bad("empty WHERE");
                        }
                        let stop = spans.get(end).map_or(line.len(), |s| s.0);
                        b = b.filter_str(line[spans[i].0..stop].trim_end());
                        i = end;
                        continue;
                    }
                    other => return Err(DbError::BadQuery(format!("unknown clause '{other}'"))),
                }
                i += 1;
            }
            let hits = db.search(name, &b.build()?)?;
            let rows: Vec<String> = hits
                .iter()
                .map(|h| format!("\n{} {:.4}", h.id, h.score))
                .collect();
            format!("*{}{}", hits.len(), rows.concat())
        }
        "COUNT" => {
            let filter = match w.get(2) {
                None => None,
                Some(&"WHERE") if w.len() > 3 => Some(Parser::parse(&line[spans[3].0..])?),
                _ => return bad("COUNT name [WHERE expr]"),
            };
            format!(":{}", db.count(arg(1)?, filter.as_ref())?)
        }
        "FLUSH" => {
            exactly(2)?;
            format!(":{}", db.flush(arg(1)?)? as u8)
        }
        "COMPACT" => {
            exactly(2)?;
            format!(":{}", db.compact(arg(1)?, true)? as u8)
        }
        "CHECKPOINT" => {
            exactly(1)?;
            db.checkpoint()?;
            ok()
        }
        "STATS" => {
            exactly(1)?;
            let rows = db.metrics.rows();
            format!(
                "*{}{}",
                rows.len(),
                rows.iter()
                    .map(|(k, v)| format!("\n{k} {v}"))
                    .collect::<String>()
            )
        }
        _ => return bad("unknown command"),
    })
}
/// One request line in, one reply out. Errors become replies: the server never dies because of input.
pub fn execute(db: &Db, line: &str) -> String {
    run_command(db, line).unwrap_or_else(|e| format!("-ERR {e}"))
}
