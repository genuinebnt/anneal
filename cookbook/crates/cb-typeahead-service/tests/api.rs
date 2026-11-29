//! The public API, used the way a reader would use it: an engine in process, then the same engine behind HTTP on a
//! loopback port (`127.0.0.1:0`, so tests never fight over a port).

use std::sync::Arc;

use serde_json::Value;
use typeahead_service::{Engine, K, Kind, ManualClock, Op, StoreKind, normalize, serve};

fn engine() -> Arc<Engine> {
    let seed = [
        ("rust", 90),
        ("ruby", 60),
        ("javascript", 150),
        ("Crème Brûlée", 4),
    ];
    let seed = seed.iter().map(|(t, c)| (t.to_string(), *c)).collect();
    Arc::new(Engine::new(
        StoreKind::RwLock,
        Arc::new(ManualClock::new(0)),
        64,
        seed,
    ))
}

#[test]
fn suggest_finds_prefixes_typos_and_infixes() {
    let e = engine();
    let hits = &e.suggest("ru", 5).hits;
    assert_eq!(
        hits.iter().map(|h| h.term.as_str()).collect::<Vec<_>>(),
        ["rust", "ruby"]
    );
    let typo = &e.suggest("rsut", 5).hits[0];
    assert_eq!(
        (typo.term.as_str(), typo.kind, typo.dist),
        ("rust", Kind::Typo, 1)
    );
    assert_eq!(e.suggest("script", 5).hits[0].kind, Kind::Infix);
    assert_eq!(
        e.suggest("CREME", 5).hits[0].term,
        "Crème Brûlée",
        "display text is kept as entered"
    );
    assert_eq!(normalize("Crème Brûlée"), "creme brulee");
}

#[test]
fn events_reorder_and_the_cache_follows() {
    let e = engine();
    assert!(!e.suggest("ru", 2).cached);
    assert!(e.suggest("ru", 2).cached);
    for _ in 0..40 {
        assert!(e.apply(Op::Event("ruby".into())).changed);
    }
    let a = e.suggest("ru", 2);
    assert!(!a.cached, "the change invalidated the entry");
    assert_eq!(a.hits[0].term, "ruby");
    assert!(!e.apply(Op::Event("unknown".into())).changed);
    assert!(
        e.suggest("r", 1000).hits.len() <= K,
        "a limit is capped at K"
    );
}

#[tokio::test]
async fn the_service_answers_over_http() {
    let http = serve(engine()).await;
    let base = format!("http://{}", http.addr);
    let c = reqwest::Client::new();
    let v: Value = c
        .get(format!("{base}/suggest?q=jav&limit=3"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["suggestions"][0]["term"], "javascript");
    let r = c
        .post(format!("{base}/index"))
        .json(&serde_json::json!({"terms": [{"term": "java", "count": 500}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let m = c
        .get(format!("{base}/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(m.contains("typeahead_indexed_terms 5"), "{m}");
    http.stop().await;
}
