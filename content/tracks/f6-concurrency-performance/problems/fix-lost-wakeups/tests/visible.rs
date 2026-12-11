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
fn push_then_pop() {
    let q = Queue::new(4);
    for i in 1..=3 {
        q.push(i).unwrap();
    }
    let got: Vec<_> = (0..3).map(|_| q.pop()).collect();
    check!(
        r#"push 1, 2, 3 then pop three"#,
        got,
        vec![Some(1), Some(2), Some(3)]
    );
}

#[test]
fn closed_and_empty_returns_none() {
    let q: Queue<u32> = Queue::new(2);
    q.close();
    check!(r#"close an empty queue, pop"#, q.pop(), None);
}

#[test]
fn items_survive_close() {
    let q = Queue::new(2);
    q.push(7).unwrap();
    q.close();
    check!(
        r#"push 7, close, pop twice"#,
        (q.pop(), q.pop()),
        (Some(7), None)
    );
}

#[test]
fn push_after_close_fails() {
    let q = Queue::new(2);
    q.close();
    check!(r#"close, push 5"#, q.push(5), Err(5));
}

#[test]
fn a_pop_wakes_a_blocked_producer() {
    let r = within("producer blocked on a full queue", || {
        let q = Arc::new(Queue::new(1));
        q.push(1).unwrap();
        let producer = {
            let q = q.clone();
            std::thread::spawn(move || q.push(2))
        };
        std::thread::sleep(Duration::from_millis(100));
        let first = q.pop();
        producer.join().unwrap().unwrap();
        (first, q.pop())
    });
    check!(
        "cap 1: push 1, a second push blocks, pop frees room",
        r,
        (Some(1), Some(2))
    );
}

#[test]
fn close_wakes_every_blocked_consumer() {
    let all = within("four consumers blocked on an empty queue", || {
        let q: Arc<Queue<u32>> = Arc::new(Queue::new(2));
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let q = q.clone();
                std::thread::spawn(move || q.pop())
            })
            .collect();
        std::thread::sleep(Duration::from_millis(100));
        q.close();
        hs.into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    check!("4 consumers wait, then close()", all, vec![None; 4]);
}
