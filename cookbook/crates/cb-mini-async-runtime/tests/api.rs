//! The public API as a reader would use it: the same moves as tokio, on this crate's runtimes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

use mini_async_runtime::{
    Clock, Either, Elapsed, JoinError, LocalRuntime, Runtime, Semaphore, TcpListener, TcpStream,
    interval, join2, mpsc_channel, oneshot, select2, sleep, spawn, timeout,
};

/// Counts its drops, so a test can see that a cancelled future ran its destructors.
struct Guard(Arc<AtomicUsize>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_add(1, SeqCst);
    }
}

#[test]
fn spawn_and_join_on_worker_threads() {
    let rt = Runtime::new(2);
    let sum = rt.block_on(async {
        let handles: Vec<_> = (1..=10u64).map(|i| spawn(async move { i * i })).collect();
        let mut sum = 0;
        for h in handles {
            sum += h.await.unwrap();
        }
        sum
    });
    assert_eq!(sum, 385);
}

#[test]
fn a_timeout_drops_the_slow_future_and_runs_its_destructors() {
    let rt = Runtime::new(2);
    let drops = Arc::new(AtomicUsize::new(0));
    let d = drops.clone();
    let r = rt.block_on(async move {
        timeout(Duration::from_millis(20), async move {
            let _g = Guard(d);
            sleep(Duration::from_secs(30)).await;
            1
        })
        .await
    });
    assert_eq!(r, Err(Elapsed));
    assert_eq!(drops.load(SeqCst), 1);
}

#[test]
fn a_panic_and_an_abort_say_how_the_task_ended() {
    let rt = Runtime::new(1);
    let (_tx, rx) = oneshot::<()>();
    let waiting = rt.spawn(async move {
        let _ = rx.await;
    });
    waiting.abort();
    assert_eq!(rt.block_on(waiting), Err(JoinError::Cancelled));
    // the message starts with "boom", like the checks' deliberate panics
    let panicked = rt.spawn(async {
        if true {
            panic!("boom here");
        }
    });
    assert_eq!(
        rt.block_on(panicked),
        Err(JoinError::Panic("boom here".into()))
    );
}

#[test]
fn a_manual_clock_moves_only_when_the_test_moves_it() {
    let rt = LocalRuntime::new(Clock::manual());
    let ticks = Arc::new(AtomicUsize::new(0));
    let t = ticks.clone();
    let ticker = rt.spawn(async move {
        let mut every = interval(Duration::from_millis(10));
        loop {
            every.tick().await;
            t.fetch_add(1, SeqCst);
        }
    });
    rt.run_until_stalled();
    assert_eq!(ticks.load(SeqCst), 1, "the first tick is immediate");
    rt.advance(Duration::from_millis(25));
    rt.run_until_stalled();
    assert_eq!(ticks.load(SeqCst), 3, "ticks at 0, 10 and 20 ms");
    ticker.abort();
    rt.run_until_stalled();
    assert!(ticker.is_finished());
}

#[test]
fn channels_and_a_semaphore_between_tasks() {
    let rt = Runtime::new(2);
    let (tx, mut rx) = mpsc_channel::<u32>(2);
    let sem = Semaphore::new(1);
    let producers: Vec<_> = (0..3u32)
        .map(|p| {
            let (tx, sem) = (tx.clone(), sem.clone());
            rt.spawn(async move {
                let _permit = sem.acquire().await;
                for i in 0..10 {
                    tx.send(p * 100 + i).await.unwrap();
                }
            })
        })
        .collect();
    drop(tx);
    let total = rt.block_on(async move {
        let mut total = 0;
        while let Some(v) = rx.recv().await {
            total += v;
        }
        total
    });
    assert_eq!(total, (0..3).map(|p| p * 1000 + 45).sum::<u32>());
    for p in producers {
        assert_eq!(rt.block_on(p), Ok(()));
    }
}

#[test]
fn select2_and_join2_run_futures_on_one_task() {
    let rt = Runtime::new(1);
    // `sleep` finds the timer through the current runtime, so the sleeps are made inside `block_on`
    let winner = rt.block_on(async {
        select2(
            sleep(Duration::from_millis(1)),
            sleep(Duration::from_secs(30)),
        )
        .await
    });
    assert_eq!(winner, Either::Left(()));
    let both = rt.block_on(join2(async { 1 }, async { "two" }));
    assert_eq!(both, (1, "two"));
}

#[test]
fn a_tcp_echo_through_the_reactor() {
    let rt = Runtime::new(2);
    let echoed = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 5];
            s.read_exact(&mut buf).await.unwrap();
            s.write_all(&buf).await.unwrap();
        });
        let client = TcpStream::connect(addr).await.unwrap();
        client.write_all(b"hello").await.unwrap();
        let mut back = [0u8; 5];
        client.read_exact(&mut back).await.unwrap();
        server.await.unwrap();
        back
    });
    assert_eq!(&echoed, b"hello");
}
