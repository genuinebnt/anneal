use std::time::Instant;
use timeseries_tag_index::Rng;
use timeseries_tag_index::db::{Db, Segment};
use timeseries_tag_index::index::{Index, scan};
use timeseries_tag_index::labels::Labels;
use timeseries_tag_index::matcher::Matcher;
use timeseries_tag_index::postings::{Compressed, intersect};

fn fleet(n: usize, r: &mut Rng) -> Vec<Labels> {
    let jobs = ["api", "db", "cache", "queue", "web", "auth", "search", "billing"];
    let envs = ["prod", "stage", "dev"];
    let codes = ["200", "301", "404", "500", "503"];
    (0..n)
        .map(|i| {
            Labels::new(&[
                ("__name__", ["http_requests_total", "http_request_seconds", "up"][r.below(3)]),
                ("job", jobs[r.below(jobs.len())]),
                ("env", envs[r.below(envs.len())]),
                ("status", codes[r.below(codes.len())]),
                ("instance", &format!("host-{i}")),
            ])
        })
        .collect()
}

fn linear_intersect(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
}

fn main() {
    println!("== 1. The index, built by hand ==");
    let mut ix = Index::new();
    let rows: [&[(&str, &str)]; 6] = [
        &[("job", "api"), ("env", "prod"), ("status", "200")],
        &[("job", "api"), ("env", "prod"), ("status", "500")],
        &[("job", "api"), ("env", "dev"), ("status", "200")],
        &[("job", "db"), ("env", "prod")],
        &[("job", "db"), ("env", "dev"), ("status", "500")],
        &[("env", "prod")],
    ];
    for r in rows {
        let (id, _) = ix.add(&Labels::new(r), 0);
        println!("  series {id}: {}", ix.series[id as usize]);
    }
    println!("  postings: job=api {:?}  job=db {:?}  env=prod {:?}  env=dev {:?}  status=200 {:?}  status=500 {:?}", ix.select(&[Matcher::eq("job", "api")]), ix.select(&[Matcher::eq("job", "db")]), ix.select(&[Matcher::eq("env", "prod")]), ix.select(&[Matcher::eq("env", "dev")]), ix.select(&[Matcher::eq("status", "200")]), ix.select(&[Matcher::eq("status", "500")]));
    let q = |ms: Vec<Matcher>, text: &str| {
        let got = ix.select(&ms);
        assert_eq!(got, scan(&ix.series, &ms));
        println!("  {text:<40} -> {got:?}");
    };
    q(vec![Matcher::eq("job", "api"), Matcher::eq("env", "prod")], "job=\"api\", env=\"prod\"");
    q(vec![Matcher::eq("job", "api"), Matcher::ne("status", "500")], "job=\"api\", status!=\"500\"");
    q(vec![Matcher::eq("env", "prod"), Matcher::ne("status", "500")], "env=\"prod\", status!=\"500\"");
    q(vec![Matcher::eq("env", "prod"), Matcher::ne("status", "")], "env=\"prod\", status!=\"\"");
    q(vec![Matcher::eq("env", "prod"), Matcher::eq("status", "")], "env=\"prod\", status=\"\"");
    q(vec![Matcher::re("job", "api|db"), Matcher::nre("env", "dev")], "job=~\"api|db\", env!~\"dev\"");
    println!("  (series 5 has no job and no status: it is matched by status!=\"500\" and by status=\"\", and never by job=~...)");

    println!("\n== 2. Index against scan ==");
    let mut r = Rng(1);
    let n = 200_000;
    let series = fleet(n, &mut r);
    let t = Instant::now();
    let mut ix = Index::new();
    for s in &series {
        ix.add(s, 0);
    }
    let build = t.elapsed();
    let st = ix.stats();
    println!("{} series, {} label names, {} label pairs, {} postings entries, longest list {}; built in {:.0} ms", st.series, st.label_names, st.label_pairs, st.postings_entries, st.longest_postings, build.as_secs_f64() * 1e3);
    println!("{:<46} {:>8} {:>10} {:>10}", "query", "series", "index us", "scan us");
    let queries: Vec<(&str, Vec<Matcher>)> = vec![
        ("instance=\"host-4242\"", vec![Matcher::eq("instance", "host-4242")]),
        ("job=\"api\", env=\"prod\", status=\"500\"", vec![Matcher::eq("job", "api"), Matcher::eq("env", "prod"), Matcher::eq("status", "500")]),
        ("job=\"api\", status!=\"200\"", vec![Matcher::eq("job", "api"), Matcher::ne("status", "200")]),
        ("job=~\"api|db\", status=~\"5..\"", vec![Matcher::re("job", "api|db"), Matcher::re("status", "5..")]),
        ("instance=~\"host-1234.*\"", vec![Matcher::re("instance", "host-1234.*")]),
        ("status!=\"200\"", vec![Matcher::ne("status", "200")]),
    ];
    for (text, ms) in &queries {
        let reps = 5;
        let t = Instant::now();
        let mut got = Vec::new();
        for _ in 0..reps {
            got = ix.select(ms);
        }
        let via_index = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
        let t = Instant::now();
        let want = scan(&ix.series, ms);
        let via_scan = t.elapsed().as_secs_f64() * 1e6;
        assert_eq!(got, want);
        println!("{text:<46} {:>8} {:>10.0} {:>10.0}", got.len(), via_index, via_scan);
    }
    println!("  (timings vary by machine; the pattern is what matters: lookups on equality cost the size of the lists, scans cost every series)");

    println!("\n== 3. Intersecting a short list with a long one ==");
    let big: Vec<u32> = (0..2_000_000).collect();
    println!("{:<14} {:>14} {:>14}", "short list", "linear merge", "galloping");
    for small_n in [10usize, 1000, 100_000] {
        let small: Vec<u32> = (0..small_n as u32).map(|i| i * (2_000_000 / small_n as u32)).collect();
        let reps = 20;
        let t = Instant::now();
        let mut a = Vec::new();
        for _ in 0..reps {
            a = linear_intersect(&small, &big);
        }
        let lin = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
        let t = Instant::now();
        let mut b = Vec::new();
        for _ in 0..reps {
            b = intersect(&small, &big);
        }
        let gal = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
        assert_eq!(a, b);
        println!("{small_n:<14} {:>11.0} us {:>11.0} us", lin, gal);
    }
    println!("  with 10 against two million ids galloping makes about 10 * log2(200000) probes, not two million steps");

    println!("\n== 4. Compression ==");
    let dense: Vec<u32> = (0..100_000).collect();
    let sparse: Vec<u32> = (0..100_000).map(|i| i * 997).collect();
    let single = vec![123_456u32];
    for (name, ids) in [("dense (job=api: every id)", &dense), ("sparse (gaps of 997)", &sparse), ("singleton (unique instance)", &single)] {
        let c = Compressed::encode(ids);
        assert_eq!(&c.decode(), ids);
        println!("  {name:<30} {:>8} ids  raw {:>8} B  compressed {:>8} B", ids.len(), ids.len() * 4, c.encoded_bytes());
    }
    let seg = Segment::freeze({
        let mut i = Index::new();
        for s in &series {
            i.add(s, 0);
        }
        i
    });
    println!("  the whole 200k-series index: raw {} KB, compressed {} KB", seg.raw_bytes() / 1024, seg.encoded_bytes() / 1024);

    println!("\n== 5. Cardinality ==");
    println!("{:<50} {:>10} {:>12} {:>12}", "labels", "series", "label pairs", "list entries");
    let mut ix = Index::new();
    let count = |ix: &mut Index, label: &str| {
        let s = ix.stats();
        println!("{label:<50} {:>10} {:>12} {:>12}", s.series, s.label_pairs, s.postings_entries);
    };
    for job in 0..5 {
        for env in 0..3 {
            for inst in 0..40 {
                ix.add(&Labels::new(&[("job", &job.to_string()), ("env", &env.to_string()), ("instance", &inst.to_string())]), 0);
            }
        }
    }
    count(&mut ix, "job (5) x env (3) x instance (40)");
    let mut ix2 = Index::new();
    for job in 0..5 {
        for env in 0..3 {
            for inst in 0..40 {
                for status in 0..5 {
                    ix2.add(&Labels::new(&[("job", &job.to_string()), ("env", &env.to_string()), ("instance", &inst.to_string()), ("status", &status.to_string())]), 0);
                }
            }
        }
    }
    count(&mut ix2, "... x status (5)");
    let mut ix3 = Index::new();
    for job in 0..5 {
        for env in 0..3 {
            for inst in 0..40 {
                for user in 0..50 {
                    ix3.add(&Labels::new(&[("job", &job.to_string()), ("env", &env.to_string()), ("instance", &inst.to_string()), ("user_id", &(job * 100_000 + env * 10_000 + inst * 50 + user).to_string())]), 0);
                }
            }
        }
    }
    count(&mut ix3, "... x user_id (50 ids per instance, none shared)");
    println!("  a label's cost is the *product* of its values with the labels already there, and an id-like label makes every series new");

    println!("\n== 6. Churn: few live series, many ever-seen ==");
    let mut db = Db::new();
    let pods = 100;
    let hours = 24;
    for h in 0..hours {
        for p in 0..pods {
            db.write(&Labels::new(&[("job", "api"), ("pod", &format!("api-{h}-{p}"))]), h as i64 * 3600 + p as i64);
        }
        db.cut();
    }
    let live = db.select(&[Matcher::eq("job", "api")], 23 * 3600, 24 * 3600).len();
    let all = db.select(&[Matcher::eq("job", "api")], 0, 24 * 3600).len();
    println!("  {pods} pods alive at any time, replaced every hour for {hours} hours");
    println!("  series alive in the last hour: {live}; series ever seen in the day: {all}; series entries across segments: {}", db.series_entries());
    let before = db.segments.len();
    let dropped = db.drop_before(20 * 3600);
    println!("  retention at hour 20 drops {dropped} of {before} segments; a query for the last hour opens one segment either way");
    assert_eq!(live, 100);
    assert_eq!(all, 2400);

    println!("\n== 7. Regular expressions cost by the number of values ==");
    let mut ix = Index::new();
    let mut r = Rng(3);
    for s in fleet(200_000, &mut r) {
        ix.add(&s, 0);
    }
    for (text, m) in [("job=\"api\" (8 values)", Matcher::eq("job", "api")), ("job=~\"a.*\" (scans 8 values)", Matcher::re("job", "a.*")), ("instance=\"host-77\"", Matcher::eq("instance", "host-77")), ("instance=~\"host-77.*\" (scans 200000 values)", Matcher::re("instance", "host-77.*"))] {
        let t = Instant::now();
        let got = ix.select(std::slice::from_ref(&m));
        println!("  {text:<48} {:>8} series {:>9.0} us", got.len(), t.elapsed().as_secs_f64() * 1e6);
    }

    println!("\nall assertions passed");
}
