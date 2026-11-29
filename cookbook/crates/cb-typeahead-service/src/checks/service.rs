//! Section 5, the HTTP service on a curated dictionary: a transcript of requests and answers, popularity changes
//! with targeted cache invalidation, a live add, `/metrics`, and the request limits.

use std::io::Write;
use std::sync::Arc;

use crate::checks::generate::{check, curated};
use crate::clock::ManualClock;
use crate::engine::{Engine, StoreKind};
use crate::http::{client, serve};
use crate::{MAX_BATCH, MAX_TEXT_CHARS};

use serde_json::{Value, json};

pub(crate) async fn show(
    out: &mut dyn Write,
    c: &reqwest::Client,
    base: &str,
    q: &str,
    limit: usize,
) -> Value {
    let resp = c
        .get(format!("{base}/suggest"))
        .query(&[("q", q), ("limit", &limit.to_string())])
        .send()
        .await
        .expect("request");
    let status = resp.status();
    let v: Value = resp.json().await.expect("json");
    say!(
        out,
        "  > GET /suggest?q={q}&limit={limit}   -> {status}  epoch={} cached={} normalized={:?}",
        v["epoch"],
        v["cached"],
        v["normalized"].as_str().unwrap_or("")
    );
    for (i, s) in v["suggestions"].as_array().unwrap().iter().enumerate() {
        say!(
            out,
            "      {}. {:<14} {:<7} dist={} score={}",
            i + 1,
            s["term"].as_str().unwrap(),
            s["kind"].as_str().unwrap(),
            s["dist"],
            s["score"]
        );
    }
    v
}

pub(crate) fn names(v: &Value) -> Vec<String> {
    v["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["term"].as_str().unwrap().to_string())
        .collect()
}

/// Section 5: the HTTP transcript, on a server using the `chosen` store.
pub async fn http_transcript(out: &mut dyn Write, chosen: StoreKind) {
    // ---- 5. the HTTP service: transcript
    say!(
        out,
        "\n[5] HTTP transcript on a curated dictionary (store = {chosen:?}, manual clock)"
    );
    let clock = Arc::new(ManualClock::new(0));
    let svc = Arc::new(Engine::new(chosen, clock.clone(), 256, curated()));
    let http = serve(svc.clone()).await;
    let base = format!("http://{}", http.addr);
    let c = client();
    let v = show(out, &c, &base, "ru", 5).await;
    check(
        out,
        "q=ru -> rust, ruby, rustup, rustc, runtime (prefix, by popularity)",
        names(&v) == ["rust", "ruby", "rustup", "rustc", "runtime"]
            && v["suggestions"][0]["kind"] == "prefix",
    );
    let v = show(out, &c, &base, "rsut", 5).await;
    check(
        out,
        "q=rsut (transposed typo) -> rust",
        names(&v).first().map(String::as_str) == Some("rust")
            && v["suggestions"][0]["kind"] == "typo"
            && v["suggestions"][0]["dist"] == 1,
    );
    let v = show(out, &c, &base, "script", 5).await;
    check(
        out,
        "q=script (infix) -> javascript, typescript",
        names(&v) == ["javascript", "typescript"] && v["suggestions"][0]["kind"] == "infix",
    );
    let v = show(out, &c, &base, "CAFÉ", 5).await;
    check(
        out,
        "q=CAFÉ (accent + case folded) -> café, cafeteria",
        names(&v) == ["café", "cafeteria"],
    );
    let v = show(out, &c, &base, "pyton", 5).await;
    check(
        out,
        "q=pyton (typo) -> python before pytorch",
        names(&v)[..2] == ["python", "pytorch"],
    );

    say!(
        out,
        "  -- popularity changes: 40 selections of ruby; the cached 'ru' answer must be invalidated"
    );
    show(out, &c, &base, "ru", 3).await; // primes the cache entry for (ru, 3)
    let v = show(out, &c, &base, "ru", 3).await;
    check(
        out,
        "second identical request is served from the cache",
        v["cached"] == true,
    );
    let unrelated = show(out, &c, &base, "py", 3).await; // prime another entry
    for _ in 0..40 {
        let r = c
            .post(format!("{base}/events"))
            .json(&json!({"term": "Ruby"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
    }
    let v = show(out, &c, &base, "ru", 3).await;
    check(
        out,
        "after 40 events ruby overtakes rust and the answer is fresh",
        names(&v)[..2] == ["ruby", "rust"] && v["cached"] == false,
    );
    let v2 = show(out, &c, &base, "py", 3).await;
    check(
        out,
        "an unrelated cached prefix survives the invalidation",
        v2["cached"] == true && names(&v2) == names(&unrelated) && v2["epoch"] == v["epoch"],
    );
    let r = c
        .post(format!("{base}/events"))
        .json(&json!({"term": "no such term"}))
        .send()
        .await
        .unwrap();
    check(out, "event for an unknown term is a 404", r.status() == 404);
    let r: Value = c
        .post(format!("{base}/index"))
        .json(
            &json!({"terms": [{"term": "Rustacean", "count": 200}, {"term": "rust", "count": 1}]}),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    say!(out, "  > POST /index [Rustacean x200, rust x1] -> {r}");
    let v = show(out, &c, &base, "rus", 3).await;
    check(
        out,
        "a newly indexed term is visible immediately (cache invalidated by the add)",
        names(&v)[0] == "Rustacean" && r["added"] == 1 && r["existing"] == 1,
    );
    let m = c
        .get(format!("{base}/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    say!(
        out,
        "  > GET /metrics\n{}",
        m.lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| format!("      {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    check(
        out,
        "metrics expose counters and latency quantiles",
        m.contains("typeahead_cache_hits_total")
            && m.contains("typeahead_suggest_latency_us{quantile=\"0.99\"}"),
    );
    let long = "r".repeat(MAX_TEXT_CHARS + 1);
    let many: Vec<Value> = (0..=MAX_BATCH)
        .map(|i| json!({"term": format!("t{i}")}))
        .collect();
    let before = svc.term_count();
    let refused = [
        c.get(format!("{base}/suggest"))
            .query(&[("q", long.as_str())])
            .send()
            .await
            .unwrap()
            .status(),
        c.post(format!("{base}/events"))
            .json(&json!({"term": long}))
            .send()
            .await
            .unwrap()
            .status(),
        c.post(format!("{base}/index"))
            .json(&json!({"terms": [{"term": "fine"}, {"term": long}]}))
            .send()
            .await
            .unwrap()
            .status(),
        c.post(format!("{base}/index"))
            .json(&json!({"terms": many}))
            .send()
            .await
            .unwrap()
            .status(),
    ];
    check(
        out,
        "over-long text and over-large batches are refused with 400 and index nothing",
        refused.iter().all(|s| *s == 400) && svc.term_count() == before,
    );
    drop(c);
    http.stop().await;
}
