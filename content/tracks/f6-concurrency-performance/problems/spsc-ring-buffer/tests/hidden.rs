use solution::*;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

/// Counts how many of its kind are alive, so a leak or a double drop shows.
#[derive(Debug)]
struct Live(u32, Arc<AtomicUsize>);
impl Live {
    fn new(n: u32, c: &Arc<AtomicUsize>) -> Live {
        c.fetch_add(1, SeqCst);
        Live(n, c.clone())
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        self.1.fetch_sub(1, SeqCst);
    }
}

#[test]
fn items_left_in_the_queue_are_dropped_once() {
    let live = Arc::new(AtomicUsize::new(0));
    {
        let (mut p, mut c) = channel(8);
        for i in 0..5 {
            p.push(Live::new(i, &live)).unwrap();
        }
        drop(c.pop());
        drop(c.pop());
    }
    check!(
        r#"5 pushed, 2 popped and dropped, then both ends dropped"#,
        live.load(SeqCst),
        0
    );
}

#[test]
fn a_rejected_item_is_not_leaked() {
    let live = Arc::new(AtomicUsize::new(0));
    {
        let (mut p, _c) = channel(1);
        p.push(Live::new(1, &live)).unwrap();
        let back = p.push(Live::new(2, &live));
        assert!(back.is_err());
    }
    check!(
        r#"push into a full queue, drop the returned item"#,
        live.load(SeqCst),
        0
    );
}

#[test]
fn wrapped_items_are_dropped_once() {
    let live = Arc::new(AtomicUsize::new(0));
    {
        let (mut p, mut c) = channel(3);
        for i in 0..7 {
            p.push(Live::new(i, &live)).unwrap();
            if i >= 1 {
                drop(c.pop());
            }
        }
    }
    check!(
        r#"cap 3 wrapped around, 2 left inside"#,
        live.load(SeqCst),
        0
    );
}

#[test]
fn an_empty_queue_drops_nothing() {
    let live = Arc::new(AtomicUsize::new(0));
    {
        let _q = channel::<Live>(4);
    }
    check!(r#"a new queue dropped"#, live.load(SeqCst), 0);
}

#[test]
fn items_keep_their_values() {
    let live = Arc::new(AtomicUsize::new(0));
    let (mut p, mut c) = channel(4);
    for i in 10..13 {
        p.push(Live::new(i, &live)).unwrap();
    }
    let got: Vec<u32> = (0..3).map(|_| c.pop().unwrap().0).collect();
    check!(r#"Live values survive the trip"#, got, vec![10, 11, 12]);
}

#[test]
fn zero_sized_items() {
    let (mut p, mut c) = channel(2);
    check!(
        r#"channel::<()>(2)"#,
        (
            p.push(()),
            p.push(()),
            p.push(()),
            c.pop(),
            c.pop(),
            c.pop()
        ),
        (Ok(()), Ok(()), Err(()), Some(()), Some(()), None)
    );
}

#[test]
fn the_ends_move_to_other_threads() {
    let (mut p, mut c) = channel(2);
    std::thread::spawn(move || {
        p.push(1).unwrap();
        p.push(2).unwrap();
    })
    .join()
    .unwrap();
    let got = std::thread::spawn(move || vec![c.pop().unwrap(), c.pop().unwrap()])
        .join()
        .unwrap();
    check!(r#"send both ends away and back"#, got, vec![1, 2]);
}

#[test]
fn two_million_items_arrive_in_order_across_threads() {
    let (mut p, mut c) = channel(64);
    let prod = std::thread::spawn(move || {
        for i in 0..2_000_000u64 {
            while p.push(i).is_err() {
                std::hint::spin_loop();
            }
        }
    });
    let mut next = 0u64;
    while next < 2_000_000 {
        if let Some(x) = c.pop() {
            assert_eq!(x, next, "items must arrive in order");
            next += 1;
        } else {
            std::hint::spin_loop();
        }
    }
    prod.join().unwrap();
    check!("2M items through a ring of 64, in order", next, 2_000_000);
}

#[test]
fn random_operations_match_a_vecdeque() {
    let mut rng = anneal_prelude::Rng::new(8505);
    for _ in 0..300 {
        let cap = rng.int(1, 8) as usize;
        let (mut p, mut c) = channel::<u32>(cap);
        let mut model: VecDeque<u32> = VecDeque::new();
        let mut log = Vec::new();
        for step in 0..rng.int(0, 60) as u32 {
            if rng.bool() {
                log.push(format!("push({step})"));
                let want = if model.len() == cap {
                    Err(step)
                } else {
                    model.push_back(step);
                    Ok(())
                };
                check!(format!("cap {cap}: {}", log.join(", ")), p.push(step), want);
            } else {
                log.push("pop".to_string());
                check!(
                    format!("cap {cap}: {}", log.join(", ")),
                    c.pop(),
                    model.pop_front()
                );
            }
        }
    }
}
