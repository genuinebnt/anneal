use solution::*;

use std::sync::Arc;
use std::time::Duration;

/// Runs `f` on a thread and fails the test if it has not finished after three seconds, instead of hanging.
#[allow(dead_code)]
fn within<R: Send + 'static>(what: &str, f: impl FnOnce() -> R + Send + 'static) -> R {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(r) => r,
        Err(_) => panic!("{what}: still waiting after 3 seconds (a thread was never woken)"),
    }
}

#[test]
fn close_wakes_blocked_producers_too() {
    let r = within("producers blocked on a full queue", || {
        let q = Arc::new(Queue::new(1));
        q.push(0).unwrap();
        let hs: Vec<_> = (1..=3)
            .map(|i| {
                let q = q.clone();
                std::thread::spawn(move || q.push(i))
            })
            .collect();
        std::thread::sleep(Duration::from_millis(100));
        q.close();
        hs.into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    check!(
        "three pushes wait on a full queue, then close()",
        r,
        vec![Err(1), Err(2), Err(3)]
    );
}

#[test]
fn a_stream_through_a_capacity_one_queue() {
    let sum = within("1000 items through capacity 1", || {
        let q = Arc::new(Queue::new(1));
        let p = {
            let q = q.clone();
            std::thread::spawn(move || {
                for i in 0..1000u64 {
                    q.push(i).unwrap();
                }
                q.close();
            })
        };
        let mut sum = 0;
        while let Some(x) = q.pop() {
            sum += x;
        }
        p.join().unwrap();
        sum
    });
    check!("0..1000 through a queue of capacity 1", sum, 499_500);
}

#[test]
fn two_consumers_share_the_stream() {
    let (n, sum) = within("two consumers", || {
        let q = Arc::new(Queue::new(3));
        let cs: Vec<_> = (0..2)
            .map(|_| {
                let q = q.clone();
                std::thread::spawn(move || {
                    let mut v = Vec::new();
                    while let Some(x) = q.pop() {
                        v.push(x);
                    }
                    v
                })
            })
            .collect();
        for i in 0..500u64 {
            q.push(i).unwrap();
        }
        q.close();
        let all: Vec<u64> = cs.into_iter().flat_map(|c| c.join().unwrap()).collect();
        (all.len(), all.iter().sum::<u64>())
    });
    check!("500 items, two consumers", (n, sum), (500, 124_750));
}

#[test]
fn order_is_fifo() {
    let q = Queue::new(8);
    for i in 10..15 {
        q.push(i).unwrap();
    }
    let got: Vec<_> = (0..5).map(|_| q.pop().unwrap()).collect();
    check!(r#"push 5 items, pop 5"#, got, vec![10, 11, 12, 13, 14]);
}

#[test]
fn capacity_zero_is_one() {
    let q = Queue::new(0);
    check!(
        r#"Queue::new(0): push, pop"#,
        (q.push(1), q.pop()),
        (Ok(()), Some(1))
    );
}

#[test]
fn close_is_idempotent_for_waiters() {
    let q: Queue<u8> = Queue::new(1);
    q.close();
    q.close();
    check!(r#"close twice, pop"#, q.pop(), None);
}

#[test]
fn non_copy_items() {
    let q = Queue::new(2);
    q.push("a".to_string()).unwrap();
    q.push("b".to_string()).unwrap();
    check!(
        r#"String items"#,
        (q.pop(), q.pop()),
        (Some("a".to_string()), Some("b".to_string()))
    );
}

#[test]
fn random_producers_and_consumers_move_every_item_once() {
    let mut rng = anneal_prelude::Rng::new(8404);
    for _ in 0..12 {
        let (cap, producers, consumers, per) = (
            rng.int(1, 5) as usize,
            rng.int(1, 4) as usize,
            rng.int(1, 4) as usize,
            rng.int(0, 300) as u64,
        );
        let total = within("random queue run", move || {
            let q = Arc::new(Queue::new(cap));
            let ps: Vec<_> = (0..producers)
                .map(|p| {
                    let q = q.clone();
                    std::thread::spawn(move || {
                        (0..per).for_each(|i| {
                            q.push(p as u64 * 1000 + i).unwrap();
                        })
                    })
                })
                .collect();
            let cs: Vec<_> = (0..consumers)
                .map(|_| {
                    let q = q.clone();
                    std::thread::spawn(move || {
                        let mut sum = 0u64;
                        let mut n = 0u64;
                        while let Some(x) = q.pop() {
                            sum += x;
                            n += 1;
                        }
                        (sum, n)
                    })
                })
                .collect();
            for p in ps {
                p.join().unwrap();
            }
            q.close();
            cs.into_iter()
                .map(|c| c.join().unwrap())
                .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
        });
        let want: u64 = (0..producers as u64)
            .map(|p| (0..per).map(|i| p * 1000 + i).sum::<u64>())
            .sum();
        check!(
            format!(
                "capacity {cap}, {producers} producers, {consumers} consumers, {per} items each"
            ),
            total,
            (want, producers as u64 * per)
        );
    }
}
