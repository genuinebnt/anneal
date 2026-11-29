//! Engine 3c, Rust source text: the same walk emits what a native compiler would receive. It is printed and checked
//! for structure (balanced scopes, every register declared in an enclosing scope before use, hash tables built before
//! they are probed, one loop per scan and per probe). It is NOT compiled by this program.

use std::collections::BTreeMap;

use crate::plan::{BinOp, Db, Expr, Plan, Query, count_ops, split, width};

type SrcConsumer<'a> = Box<dyn FnOnce(&mut SrcGen, &[String]) + 'a>;
#[derive(Default)]
struct SrcGen {
    lines: Vec<String>,
    depth: usize,
    vars: usize,
    hts: usize,
    pipelines: usize,
}
impl SrcGen {
    fn line(&mut self, s: impl AsRef<str>) {
        self.lines
            .push(format!("{}{}", "    ".repeat(self.depth), s.as_ref()));
    }
    fn open(&mut self, s: impl AsRef<str>) {
        self.line(s);
        self.depth += 1;
    }
    fn close(&mut self) {
        self.depth -= 1;
        self.line("}");
    }
    fn var(&mut self) -> String {
        self.vars += 1;
        format!("v{}", self.vars - 1)
    }
}
fn src_expr(e: &Expr, map: &[String]) -> String {
    match e {
        Expr::Col(i) => map[*i].clone(),
        Expr::Lit(None) => "None".into(),
        Expr::Lit(Some(x)) => format!("Some({x}i64)"),
        Expr::Not(a) => format!("not3({})", src_expr(a, map)),
        Expr::IsNull(a) => format!("is_null({})", src_expr(a, map)),
        Expr::Bin(op, a, b) => {
            let (x, y) = (src_expr(a, map), src_expr(b, map));
            match op {
                // the right side is a closure so that it is only evaluated when needed; rustc inlines it away
                BinOp::And => format!("and_then3({x}, || {y})"),
                BinOp::Or => format!("or_else3({x}, || {y})"),
                _ => format!(
                    "{}({x}, {y})",
                    format!("{op:?}").to_lowercase().replace("mod", "rem")
                ),
            }
        }
    }
}
fn src_produce<'a>(p: &'a Plan, db: &'a Db, g: &mut SrcGen, consume: SrcConsumer<'a>) {
    match p {
        Plan::Scan(t) => {
            let n = g.pipelines;
            g.pipelines += 1;
            g.line(format!("// pipeline {n}: scan of table {t}"));
            g.open(format!("for i{n} in 0..db[{t}].rows {{"));
            let vars: Vec<String> = (0..db[*t].cols.len()).map(|_| g.var()).collect();
            for (c, v) in vars.iter().enumerate() {
                g.line(format!("let {v} = db[{t}].cols[{c}][i{n}];"));
            }
            consume(g, &vars);
            g.close();
        }
        Plan::Filter(child, e) => src_produce(
            child,
            db,
            g,
            Box::new(move |g, vars| {
                for c in split(e) {
                    g.line(format!(
                        "if {} != Some(1i64) {{ continue; }}",
                        src_expr(&c, vars)
                    ));
                }
                consume(g, vars);
            }),
        ),
        Plan::Project(child, es) => src_produce(
            child,
            db,
            g,
            Box::new(move |g, vars| {
                let out: Vec<String> = es
                    .iter()
                    .map(|e| {
                        let rhs = src_expr(e, vars);
                        let v = g.var();
                        // the type is spelled out because `let v = None;` alone does not type-check
                        g.line(format!("let {v}: V = {rhs};"));
                        v
                    })
                    .collect();
                consume(g, &out);
            }),
        ),
        Plan::Join {
            build,
            probe,
            build_key,
            probe_key,
        } => {
            let ht = g.hts;
            g.hts += 1;
            let bw = width(build, db);
            let (bk, pk) = (*build_key, *probe_key);
            g.line(format!(
                "let mut ht{ht}: HashMap<i64, Vec<[V; {bw}]>> = HashMap::new();"
            ));
            src_produce(
                build,
                db,
                g,
                Box::new(move |g, vars| {
                    g.line(format!(
                        "if let Some(k) = {} {{ ht{ht}.entry(k).or_default().push([{}]); }}",
                        vars[bk],
                        vars.join(", ")
                    ))
                }),
            );
            src_produce(
                probe,
                db,
                g,
                Box::new(move |g, probe_vars| {
                    g.open(format!(
                        "for m{ht} in {}.and_then(|k| ht{ht}.get(&k)).into_iter().flatten() {{",
                        probe_vars[pk]
                    ));
                    let mut all = probe_vars.to_vec();
                    for c in 0..bw {
                        let v = g.var();
                        g.line(format!("let {v} = m{ht}[{c}];"));
                        all.push(v);
                    }
                    consume(g, &all);
                    g.close();
                }),
            );
        }
    }
}
pub(crate) fn codegen_rust(q: &Query, db: &Db) -> String {
    let mut g = SrcGen::default();
    g.open("fn query(db: &[Table], agg: &mut AggState, out: &mut Vec<Vec<V>>) {");
    src_produce(
        &q.plan,
        db,
        &mut g,
        Box::new(move |g, vars| match &q.agg {
            Some(a) => {
                let keys: Vec<String> = a.group.iter().map(|&k| vars[k].clone()).collect();
                let args: Vec<String> = a.aggs.iter().map(|(_, e)| src_expr(e, vars)).collect();
                g.line(format!(
                    "agg.update(&[{}], &[{}]);",
                    keys.join(", "),
                    args.join(", ")
                ));
            }
            None => g.line(format!("out.push(vec![{}]);", vars.join(", "))),
        }),
    );
    g.close();
    g.lines.join("\n") + "\n"
}
/// Register names (`v` followed by digits) that appear in a line of generated code.
fn idents(line: &str, prefix: &str) -> Vec<String> {
    line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| {
            w.strip_prefix(prefix)
                .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_string)
        .collect()
}
/// Structural check of the generated text with a real scope stack. Not a type check and not a substitute for rustc.
pub(crate) fn check_source(src: &str, q: &Query) -> Result<(), String> {
    let (scans, joins) = count_ops(&q.plan);
    let mut scopes: Vec<Vec<String>> = vec![vec![]];
    let (mut scan_loops, mut probe_loops, mut sinks) = (0, 0, 0);
    let mut filled: BTreeMap<String, bool> = BTreeMap::new();
    for (n, line) in src.lines().enumerate() {
        let t = line.trim();
        if t.starts_with("//") {
            continue;
        }
        let declared = t
            .strip_prefix("let ")
            .and_then(|r| r.split([' ', ':']).next())
            .map(|w| if w == "mut" { "" } else { w });
        for v in idents(t, "v") {
            if declared == Some(v.as_str())
                && (t.starts_with(&format!("let {v} ")) || t.starts_with(&format!("let {v}:")))
            {
                continue;
            }
            if !scopes.iter().any(|s| s.contains(&v)) {
                return Err(format!(
                    "line {n}: {v} used outside the scope that declares it"
                ));
            }
        }
        for h in idents(t, "ht") {
            if t.starts_with("let mut ") {
                filled.insert(h, false);
            } else if t.contains(".entry(") {
                *filled.get_mut(&h).ok_or("insert into undeclared table")? = true;
            } else if filled.get(&h) != Some(&true) {
                return Err(format!("line {n}: {h} probed before its build pipeline"));
            }
        }
        if let Some(v) = declared.filter(|v| v.starts_with('v')) {
            scopes.last_mut().unwrap().push(v.to_string());
        }
        scan_loops += t.starts_with("for i") as usize;
        probe_loops += t.starts_with("for m") as usize;
        sinks += (t.starts_with("agg.update") || t.starts_with("out.push")) as usize;
        for c in t.chars() {
            if c == '{' {
                scopes.push(vec![]);
            }
            if c == '}' {
                if scopes.len() == 1 {
                    return Err(format!("line {n}: unbalanced braces"));
                }
                scopes.pop();
            }
        }
    }
    let pipelines = src.matches("// pipeline ").count();
    if scopes.len() != 1 {
        return Err("unclosed scope".into());
    }
    if (scan_loops, probe_loops, pipelines, sinks) != (scans, joins, scans, 1) {
        return Err(format!(
            "shape: {scan_loops} scan loops, {probe_loops} probe loops, {pipelines} pipelines, {sinks} sinks; plan has {scans} scans, {joins} joins"
        ));
    }
    if src.contains("dyn ") || src.contains(".next()") {
        return Err(
            "generated code must not contain dynamic dispatch or iterator pulls between operators"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::{gen_case, join_query};

    #[test]
    fn generated_source_passes_the_structural_check_and_a_cut_one_fails() {
        for seed in 1..=60 {
            let (db, q) = gen_case(seed);
            let src = codegen_rust(&q, &db);
            check_source(&src, &q).unwrap_or_else(|e| panic!("seed {seed}: {e}\n{src}"));
        }
        let (db, q) = join_query(100);
        let src = codegen_rust(&q, &db);
        let cut: Vec<&str> = src.lines().collect();
        let cut = cut[..cut.len() - 1].join("\n");
        assert!(
            check_source(&cut, &q).is_err(),
            "a missing closing brace is caught"
        );
    }

    #[test]
    fn a_hash_join_builds_before_it_probes() {
        let (db, q) = join_query(100);
        let src = codegen_rust(&q, &db);
        let build = src.find(".entry(").expect("the build side inserts");
        let probe = src.find(".get(").expect("the probe side looks up");
        assert!(build < probe);
        assert_eq!(src.matches("for i").count(), 2, "one loop per scan");
    }
}
