//! Section 6, concurrency: 8 HTTP clients query while 300 writes land. Each answer is replayed against the oracle
//! at the generation it reports, so every answer must be a consistent snapshot. After every 50th write the writer
//! asks one query itself, so six known generations are always among the replayed answers.

use std::collections::HashSet;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;

use crate::checks::generate::{SYL, check, gen_query};
use crate::checks::oracle::Corpus;
use crate::checks::service::names;
use crate::clock::ManualClock;
use crate::engine::{Engine, StoreKind};
use crate::http::{client, serve};
use crate::index::oracle;
use crate::terms::Op;

use serde_json::{Value, json};

/// Section 6: 8 clients x 250 queries against 300 writes, every answer replayed against the oracle at its generation.
pub async fn concurrency(out: &mut dyn Write, corpus: &mut Corpus, chosen: StoreKind) {
    let Corpus { rng, seed, .. } = corpus;
    // ---- 6. concurrency: 8 clients query while a writer mutates; every answer must be a valid snapshot
    say!(
        out,
        "\n[6] concurrency: 8 HTTP clients x 250 queries while 300 writes land; each answer is replayed against the oracle at its generation"
    );
    let clock = Arc::new(ManualClock::new(10_000));
    let eng = Arc::new(Engine::new(chosen, clock.clone(), 128, seed.clone()));
    let base_gen = eng.epoch();
    let base_terms = eng.terms_clone();
    let mut ops: Vec<(Op, u64)> = Vec::new();
    let mut t = 10_000u64;
    for k in 0..300usize {
        t += 1 + rng.below(300) as u64;
        ops.push(if k % 3 == 0 {
            (
                Op::Add(vec![(
                    format!("zq{}{}", k, SYL[k % SYL.len()]),
                    1 + (k % 9) as u32,
                )]),
                t,
            )
        } else {
            (Op::Event(seed[rng.below(seed.len())].0.clone()), t)
        });
    }
    let http = serve(eng.clone()).await;
    let base = format!("http://{}", http.addr);
    let client_queries: Vec<Vec<String>> = (0..8)
        .map(|i| {
            (0..250)
                .map(|j| {
                    if (i + j) % 9 == 0 {
                        ["zq", "zq1", "zqra", "zq2s"][j % 4].to_string()
                    } else {
                        gen_query(rng, &base_terms)
                    }
                })
                .collect()
        })
        .collect();
    let wc = client();
    let wbase = base.clone();
    let wclock = clock.clone();
    let wops = ops.clone();
    // The writer also reads: after every 50th write it asks one fixed query. Nothing else writes, so each of these six
    // probes sees exactly the generation of the write before it, and the run is sure to cover six snapshots.
    let writer = tokio::spawn(async move {
        let mut probes: Vec<(String, usize, u64, Vec<String>)> = Vec::new();
        for (k, (op, when)) in wops.into_iter().enumerate() {
            wclock.set(when);
            let r = match op {
                Op::Event(t) => wc.post(format!("{wbase}/events")).json(&json!({"term": t})).send().await,
                Op::Add(l) => wc.post(format!("{wbase}/index")).json(&json!({"terms": l.iter().map(|(t, c)| json!({"term": t, "count": c})).collect::<Vec<_>>()})).send().await,
            };
            assert_eq!(r.expect("write").status(), 200);
            if k % 50 == 49 {
                let (q, limit) = ("zq", 5);
                let v: Value = wc
                    .get(format!("{wbase}/suggest"))
                    .query(&[("q", q), ("limit", &limit.to_string())])
                    .send()
                    .await
                    .expect("probe request")
                    .json()
                    .await
                    .expect("json");
                probes.push((
                    q.to_string(),
                    limit,
                    v["epoch"].as_u64().unwrap(),
                    names(&v),
                ));
            }
            tokio::task::yield_now().await;
        }
        probes
    });
    let started = Instant::now();
    let readers: Vec<_> = client_queries
        .into_iter()
        .map(|qs| {
            let (c, base) = (client(), base.clone());
            tokio::spawn(async move {
                let mut rec: Vec<(String, usize, u64, Vec<String>)> = Vec::new();
                let mut lat: Vec<u64> = Vec::new();
                for (j, q) in qs.iter().enumerate() {
                    let limit = 1 + j % 10;
                    let t0 = Instant::now();
                    let r = c
                        .get(format!("{base}/suggest"))
                        .query(&[("q", q.as_str()), ("limit", &limit.to_string())])
                        .send()
                        .await
                        .expect("suggest request");
                    assert_eq!(r.status(), 200);
                    let v: Value = r.json().await.expect("json");
                    lat.push(t0.elapsed().as_micros() as u64);
                    rec.push((q.clone(), limit, v["epoch"].as_u64().unwrap(), names(&v)));
                }
                (rec, lat)
            })
        })
        .collect();
    let mut recs = Vec::new();
    let mut lats = Vec::new();
    for r in readers {
        let (a, b) = r.await.expect("reader task panicked");
        recs.extend(a);
        lats.extend(b);
    }
    let probes = writer.await.expect("writer task panicked");
    let wall = started.elapsed();
    http.stop().await;
    check(
        out,
        "all 2000 reads and 300 writes succeeded without a panic",
        recs.len() == 2000 && eng.epoch() == base_gen + 300,
    );
    lats.sort_unstable();
    let pct = |p: f64| lats[((lats.len() as f64 * p).ceil() as usize).clamp(1, lats.len()) - 1];
    say!(
        out,
        "  client-side round trip (reqwest+axum, loopback): p50={} us  p90={} us  p99={} us  max={} us; wall {:?}",
        pct(0.5),
        pct(0.9),
        pct(0.99),
        lats[lats.len() - 1],
        wall
    );
    say!(
        out,
        "  server-side handler latency (histogram at /metrics): p50={} us  p99={} us",
        eng.stats.latency.quantile(0.5),
        eng.stats.latency.quantile(0.99)
    );
    // the readers' own spread of generations depends on timing, so it is reported, not asserted
    let reader_gens: HashSet<u64> = recs.iter().map(|r| r.2).collect();
    let probe_gens: Vec<u64> = probes.iter().map(|r| r.2).collect();
    let want_gens: Vec<u64> = (1..=6).map(|i| base_gen + 50 * i).collect();
    recs.extend(probes);
    recs.sort_by_key(|r| r.2);
    let (mut terms_at, mut applied) = (base_terms, 0usize);
    for (q, limit, epoch, got) in &recs {
        let k = (epoch - base_gen) as usize;
        assert!(
            k <= ops.len(),
            "response claims a generation from the future: {epoch}"
        );
        while applied < k {
            let changed = terms_at.apply(&ops[applied].0, ops[applied].1, |_, _, _| {});
            assert!(changed, "replayed op changes the index");
            applied += 1;
        }
        let want: Vec<String> = oracle(&terms_at, q, *limit)
            .iter()
            .map(|h| terms_at.list[h.0 as usize].text.clone())
            .collect();
        assert_eq!(
            got, &want,
            "answer for {q:?} limit {limit} at generation {epoch} is not the oracle's answer for that snapshot"
        );
    }
    check(
        out,
        &format!(
            "every answer equals the oracle at the generation it reports ({} distinct snapshots observed)",
            reader_gens.len()
        ),
        probe_gens == want_gens,
    );
    let (h, mi) = (eng.stats.hits.load(SeqCst), eng.stats.misses.load(SeqCst));
    say!(
        out,
        "  cache during the run: {h} hits / {mi} misses, {} entries invalidated by the writer",
        eng.stats.invalidated.load(SeqCst)
    );
}
