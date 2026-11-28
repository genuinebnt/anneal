//! Every section of the demo's checks, one test each. A section panics on its first failed check; the report it
//! writes is kept in a buffer and checked too.

use typeahead_service::{StoreKind, checks};

fn report(buf: Vec<u8>) -> String {
    let text = String::from_utf8(buf).unwrap();
    assert!(!text.contains("[FAIL]"), "{text}");
    text
}

#[test]
fn building_blocks_and_regressions() {
    let mut out = Vec::new();
    checks::building_blocks(&mut out);
    assert_eq!(report(out).matches("[ok]").count(), 8);
}

#[test]
fn the_engine_equals_the_oracle_and_the_cache_is_never_stale() {
    let mut out = Vec::new();
    let mut corpus = checks::oracle_equality(&mut out);
    checks::cache_invalidation(&mut out, &mut corpus);
    let text = report(out);
    assert!(
        text.contains("no stale answer in 1200 post-update queries"),
        "{text}"
    );
}

#[test]
fn both_stores_give_the_same_answers_under_the_same_writes() {
    let mut out = Vec::new();
    let mut corpus = checks::oracle_equality(&mut out);
    checks::choose_store(&mut out, &mut corpus);
    assert!(report(out).contains("both store implementations give identical answers"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_http_transcript_is_the_same_on_either_store() {
    for kind in [StoreKind::RwLock, StoreKind::Snapshot] {
        let mut out = Vec::new();
        checks::http_transcript(&mut out, kind).await;
        assert_eq!(report(out).matches("[ok]").count(), 12, "{kind:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_clients_see_consistent_snapshots_on_either_store() {
    let mut corpus = checks::oracle_equality(&mut Vec::new());
    for kind in [StoreKind::RwLock, StoreKind::Snapshot] {
        let mut out = Vec::new();
        checks::concurrency(&mut out, &mut corpus, kind).await;
        let text = report(out);
        assert!(
            text.contains("every answer equals the oracle at the generation it reports"),
            "{kind:?}: {text}"
        );
    }
}
