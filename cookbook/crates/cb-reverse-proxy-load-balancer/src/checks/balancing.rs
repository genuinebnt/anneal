//! Section 6: the strategies, end to end and on their own. Exact distributions, smoothness, traffic flowing around a
//! busy backend, and how few keys move when a consistent-hash backend dies.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::Ordering::SeqCst},
    time::Duration,
};

use super::{Lab, reset_hits, served_by};
use crate::strategy::{ConsistentHash, LeastConn, Strategy, View, Weighted, hash64};
use crate::transcript::Resp;

/// 6. The balancing strategies.
pub(crate) async fn strategies(lab: &mut Lab) {
    let c = lab.c.clone();
    let (c1, c2, c3) = (lab.c1.clone(), lab.c2.clone(), lab.c3.clone());
    let px = lab.px.clone();
    let p = |path: &str| lab.proxy_srv.url(path);
    println!("\n==== 6. strategies ====");
    reset_hits(&[&c1, &c2, &c3]);
    let seq: Vec<String> = {
        let mut v = vec![];
        for _ in 0..30 {
            v.push(served_by(&Resp {
                status: 0,
                headers: c.get(p("/rr")).send().await.unwrap().headers().clone(),
                body: String::new(),
            }));
        }
        v
    };
    println!("   round-robin first 6: {:?}", &seq[..6]);
    assert_eq!(
        (
            c1.hits.load(SeqCst),
            c2.hits.load(SeqCst),
            c3.hits.load(SeqCst)
        ),
        (10, 10, 10)
    );
    assert!(
        seq.chunks(3).all(|w| {
            let mut w = w.to_vec();
            w.sort();
            w == ["b1", "b2", "b3"]
        }),
        "strict rotation"
    );
    // weighted 5:1:1
    *px.strat.lock().unwrap() = Arc::new(Weighted(Mutex::new(vec![])));
    reset_hits(&[&c1, &c2, &c3]);
    let mut seq = vec![];
    for _ in 0..70 {
        seq.push(served_by(&Resp {
            status: 0,
            headers: c.get(p("/w")).send().await.unwrap().headers().clone(),
            body: String::new(),
        }));
    }
    println!("   weighted 5:1:1 first 14: {:?}", &seq[..14]);
    assert_eq!(
        (
            c1.hits.load(SeqCst),
            c2.hits.load(SeqCst),
            c3.hits.load(SeqCst)
        ),
        (50, 10, 10)
    );
    let max_run = seq.chunk_by(|a, b| a == b).map(|r| r.len()).max().unwrap();
    assert!(
        max_run <= 4,
        "smooth: bursts are broken up by the light backends (max run {max_run}; naive weighted RR would give 5)"
    );
    // least connections, end to end: b1 is busy with a slow request
    *px.strat.lock().unwrap() = Arc::new(LeastConn);
    reset_hits(&[&c1, &c2, &c3]);
    c1.delay_ms.store(500, SeqCst);
    let slow = {
        let (c, u) = (c.clone(), p("/slow"));
        tokio::spawn(async move { c.get(u).send().await.unwrap().status().as_u16() })
    };
    while c1.inflight.load(SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for _ in 0..4 {
        assert_eq!(
            served_by(&Resp {
                status: 0,
                headers: c.get(p("/fast")).send().await.unwrap().headers().clone(),
                body: String::new()
            }),
            "b2"
        );
    }
    assert_eq!(
        (
            c1.hits.load(SeqCst),
            c2.hits.load(SeqCst),
            c3.hits.load(SeqCst)
        ),
        (1, 4, 0),
        "traffic flows around the busy backend"
    );
    assert_eq!(slow.await.unwrap(), 200);
    c1.delay_ms.store(0, SeqCst);
    println!(
        "   least-connections: b1 busy => the next 4 requests went to b2 (hits b1/b2/b3 = 1/4/0)"
    );
    // consistent hashing
    let ch = Arc::new(ConsistentHash::new(&["b1", "b2", "b3"], 100));
    *px.strat.lock().unwrap() = ch.clone();
    reset_hits(&[&c1, &c2, &c3]);
    let mut owners = HashMap::new();
    for _ in 0..10 {
        *owners
            .entry(
                c.get(p("/me"))
                    .header("x-user-id", "alice")
                    .send()
                    .await
                    .unwrap()
                    .headers()["x-served-by"]
                    .to_str()
                    .unwrap()
                    .to_string(),
            )
            .or_insert(0) += 1;
    }
    assert_eq!(
        owners.len(),
        1,
        "same user, same backend, every time: {owners:?}"
    );
    let all_ok = |dead: Option<usize>| -> Vec<View> {
        (0..3)
            .map(|i| View {
                idx: i,
                weight: 1,
                active: 0,
                ok: Some(i) != dead,
            })
            .collect()
    };
    let keys: Vec<String> = (0..300).map(|i| format!("user-{i}")).collect();
    let before: Vec<usize> = keys
        .iter()
        .map(|k| ch.pick(k, &all_ok(None)).unwrap())
        .collect();
    let mut dist = [0usize; 3];
    for b in &before {
        dist[*b] += 1;
    }
    println!("   300 users over 3 backends: {dist:?}");
    assert!(
        dist.iter().all(|n| (60..=140).contains(n)),
        "balanced within 20-47%: {dist:?}"
    );
    let after: Vec<usize> = keys
        .iter()
        .map(|k| ch.pick(k, &all_ok(Some(1))).unwrap())
        .collect();
    let moved = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert!(
        before.iter().zip(&after).all(|(a, b)| a == b || *a == 1),
        "only the dead backend's users move"
    );
    assert_eq!(moved, dist[1]);
    assert!(after.iter().all(|a| *a != 1));
    println!(
        "   b2 removed: exactly its {moved} users moved; the other {} stay sticky (naive `hash % n` would reshuffle ~2/3)",
        300 - moved
    );
    let modn_moved = keys
        .iter()
        .filter(|k| (hash64(k) % 3) != (hash64(k) % 2))
        .count();
    assert!(
        modn_moved > moved,
        "modulo hashing moves more keys ({modn_moved})"
    );
}
