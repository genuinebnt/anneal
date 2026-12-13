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
fn fifo() {
    let (mut p, mut c) = channel(4);
    for i in 1..=3 {
        p.push(i).unwrap();
    }
    let got: Vec<_> = (0..4).map(|_| c.pop()).collect();
    check!(
        r#"push 1, 2, 3 then pop three"#,
        got,
        vec![Some(1), Some(2), Some(3), None]
    );
}

#[test]
fn full_gives_the_item_back() {
    let (mut p, _c) = channel(2);
    let (a, b, d) = (p.push(1), p.push(2), p.push(3));
    check!(
        r#"channel(2): three pushes"#,
        (a, b, d),
        (Ok(()), Ok(()), Err(3))
    );
}

#[test]
fn empty_pops_none() {
    let (_p, mut c) = channel(3);
    check!(r#"pop on a new queue"#, c.pop(), None::<u8>);
}

#[test]
fn wraps_around() {
    let (mut p, mut c) = channel(3);
    check!(
        r#"cap 3, 100 push-pop pairs"#,
        (0..100).all(|i| p.push(i).is_ok() && c.pop() == Some(i)),
        true
    );
}

#[test]
fn capacity_one() {
    let (mut p, mut c) = channel(1);
    check!(
        r#"cap 1: push, push, pop, push"#,
        (p.push(1), p.push(2), c.pop(), p.push(3), c.pop()),
        (Ok(()), Err(2), Some(1), Ok(()), Some(3))
    );
}

#[test]
fn a_million_items_between_threads_beat_the_mutex() {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if cores < 2 {
        println!("skipped: one core");
        return;
    }
    fn mutex_run(n: u64) -> u64 {
        let q = Arc::new(Mutex::new(VecDeque::with_capacity(1024)));
        let prod = {
            let q = q.clone();
            std::thread::spawn(move || {
                for i in 0..n {
                    loop {
                        let mut g = q.lock().unwrap();
                        if g.len() < 1024 {
                            g.push_back(i);
                            break;
                        }
                        drop(g);
                        std::hint::spin_loop();
                    }
                }
            })
        };
        let mut sum = 0;
        let mut got = 0;
        while got < n {
            if let Some(x) = q.lock().unwrap().pop_front() {
                sum += x;
                got += 1;
            } else {
                std::hint::spin_loop();
            }
        }
        prod.join().unwrap();
        sum
    }
    fn ring_run(n: u64) -> u64 {
        let (mut p, mut c) = channel(1024);
        let prod = std::thread::spawn(move || {
            for i in 0..n {
                while p.push(i).is_err() {
                    std::hint::spin_loop();
                }
            }
        });
        let mut sum = 0;
        let mut got = 0;
        while got < n {
            if let Some(x) = c.pop() {
                sum += x;
                got += 1;
            } else {
                std::hint::spin_loop();
            }
        }
        prod.join().unwrap();
        sum
    }
    check!("both move the same items", ring_run(1000), mutex_run(1000));
    anneal_prelude::assert_faster(
        "1M items between two threads",
        1.5,
        5,
        || mutex_run(1_000_000),
        || ring_run(1_000_000),
    );
}
