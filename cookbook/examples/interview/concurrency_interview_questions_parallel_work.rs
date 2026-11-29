//! RECIPE 5262 (interview): concurrency interview questions: a thread pool with graceful shutdown, a parallel merge sort with scoped threads, and a concurrent word count.
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions_parallel_work
//! COMMON USES: thread pools, fork-join over slices, map-reduce style counting.
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Part 4 of 7 of the concurrency questions. Before: concurrency_interview_questions_building_primitives.rs (Q8-Q11). Next: concurrency_interview_questions_atomics.rs (Q15-Q17).
//!
//! TRY NEXT:
//!   - [M] Extend Q12's pool with a bounded queue (`sync_channel`) and a `try_execute` that returns `Err(Rejected)` when full; assert that the rejected count plus executed count equals submitted under 8 submitters.
//!
//! QUESTION BANK
//! Q12. Build a thread pool with graceful shutdown (and panicking jobs). [Medium] [asked: very common]
//! Q13. Parallel merge sort with scoped threads. [Medium] [asked: common]
//! Q14. Concurrent word count: shared map vs per-thread merge vs sharded. [Medium] [asked: common]

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
/// True if `f` panics (its message is not printed).
fn panics(f: impl FnOnce()) -> bool {
    quiet(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err())
}
fn quiet<R>(f: impl FnOnce() -> R) -> R {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = f();
    std::panic::set_hook(old);
    r
}

// ---------------------------------------------------------------------------
// Q12. thread pool with graceful shutdown
// ---------------------------------------------------------------------------
/// ANSWER: N workers share a `Receiver` behind `Arc<Mutex<_>>` (std mpsc is single-consumer). `execute` sends a boxed `FnOnce + Send`. GRACEFUL
/// shutdown = drop the Sender (workers see `Err` from `recv` once the queue is DRAINED) then join every worker; jobs already queued still run.
/// Wrap each job in `catch_unwind` so one panic does not kill a worker (or the pool silently loses capacity). Taking `self` by value in
/// `shutdown` makes "execute after shutdown" a compile error.
///
/// REALLY TESTING: shutdown protocol, panic isolation, why the receiver is shared, and not holding the receiver lock while running the job.
/// WRONG: `loop { if let Ok(job) = rx.lock().unwrap().recv() { job() } }` (the temporary guard lives through `job()` and serialises all workers).
/// FOLLOW-UP: bounded queue and rejection policy, work stealing (see `thread_pool_work_stealing`), `rayon::ThreadPool`.
type Job = Box<dyn FnOnce() + Send + 'static>;
struct Pool {
    tx: Option<mpsc::Sender<Job>>,
    workers: Vec<thread::JoinHandle<()>>,
}
impl Pool {
    fn new(n: usize) -> Self {
        assert!(n > 0, "a pool without workers would run nothing");
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let workers = (0..n)
            .map(|_| {
                let rx = rx.clone();
                thread::spawn(move || {
                    loop {
                        let job = rx.lock().unwrap().recv(); // guard dropped at the end of this statement
                        match job {
                            Ok(job) => {
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                            }
                            Err(_) => break, // sender dropped AND queue empty
                        }
                    }
                })
            })
            .collect();
        Pool {
            tx: Some(tx),
            workers,
        }
    }
    fn execute(&self, f: impl FnOnce() + Send + 'static) {
        self.tx.as_ref().unwrap().send(Box::new(f)).unwrap();
    }
    fn shutdown(mut self) {
        drop(self.tx.take());
        for w in self.workers.drain(..) {
            w.join().unwrap();
        }
    }
}
fn q12_pool() {
    let done = Arc::new(AtomicUsize::new(0));
    let pool = Pool::new(4);
    quiet(|| {
        for i in 0..1000 {
            let done = done.clone();
            pool.execute(move || {
                if i % 100 == 7 {
                    panic!("job {i} fails on purpose");
                }
                done.fetch_add(1, Relaxed);
            });
        }
        pool.shutdown(); // returns only after ALL queued jobs ran
    });
    assert_eq!(
        done.load(Relaxed),
        1000 - 10,
        "every non-panicking job ran before shutdown returned"
    );
    assert!(panics(|| drop(Pool::new(0))), "0 workers is refused");
}

// ---------------------------------------------------------------------------
// Q13. parallel merge sort
// ---------------------------------------------------------------------------
/// ANSWER: split in halves, sort each in its own scoped thread (`split_at_mut` gives two disjoint `&mut` borrows, no unsafe), merge through a
/// temp buffer. Stop spawning below a THRESHOLD or past depth log2(cores): thread creation costs ~10-50 us, more than sorting 1000 items.
/// The merge is sequential (O(n)) so speed-up is bounded (Amdahl); a parallel merge splits by binary search. Rayon's `par_sort` is the real answer.
///
/// REALLY TESTING: scoped threads and disjoint borrows (the Rust-specific part), granularity control.
/// WRONG: spawning a thread per element/recursion level without a cutoff; `Arc<Mutex<Vec>>` around the whole slice.
/// FOLLOW-UP: stable? yes if the merge takes from the left run on ties. Memory: one temp buffer per merge vs one shared.
fn psort(v: &mut [i64], depth: u32) {
    if v.len() <= 1024 || depth == 0 {
        v.sort();
        return;
    }
    let mid = v.len() / 2;
    {
        let (l, r) = v.split_at_mut(mid);
        thread::scope(|s| {
            s.spawn(|| psort(l, depth - 1));
            psort(r, depth - 1);
        });
    }
    let mut tmp = Vec::with_capacity(v.len());
    let (mut i, mut j) = (0, mid);
    while i < mid && j < v.len() {
        if v[j] < v[i] {
            tmp.push(v[j]);
            j += 1;
        } else {
            tmp.push(v[i]); // ties from the left run first => stable
            i += 1;
        }
    }
    tmp.extend_from_slice(&v[i..mid]);
    tmp.extend_from_slice(&v[j..]);
    v.copy_from_slice(&tmp);
}
fn q13_merge_sort() {
    let mut r = Rng(5);
    for n in [0usize, 1, 2, 3, 1023, 1025, 5000, 300_000] {
        let mut a: Vec<i64> = (0..n).map(|_| (r.next() % 1000) as i64 - 500).collect(); // many duplicates
        let mut want = a.clone();
        want.sort();
        psort(&mut a, 3);
        assert_eq!(a, want, "n={n}");
    }
    let mut sorted: Vec<i64> = (0..10_000).collect();
    psort(&mut sorted, 3);
    assert!(sorted.windows(2).all(|w| w[0] <= w[1]));
    let mut rev: Vec<i64> = (0..10_000).rev().collect();
    psort(&mut rev, 3);
    assert!(rev.windows(2).all(|w| w[0] <= w[1]));
}

// ---------------------------------------------------------------------------
// Q14. concurrent word count
// ---------------------------------------------------------------------------
/// ANSWER: three designs. (1) one `Mutex<HashMap>` updated per word: correct, serialises everything. (2) MAP-REDUCE: each thread counts its own chunk
/// into a private map (no sharing), then merge the maps: usually fastest. (3) sharded locks by word hash: a middle path when results must be
/// visible while counting. Chunk boundaries must fall on word boundaries (split on whitespace, never mid-word).
///
/// REALLY TESTING: do you minimise shared mutable state before reaching for a clever concurrent map?
/// WRONG: `Arc<Mutex<HashMap>>` locked for the entire chunk; splitting the text at arbitrary byte offsets.
/// FOLLOW-UP: skewed words (hot key) in design 3; Unicode word boundaries; streaming input; rayon `fold`/`reduce`.
fn count_seq(words: &[&str]) -> HashMap<String, u64> {
    let mut m = HashMap::new();
    for w in words {
        *m.entry(w.to_string()).or_insert(0) += 1;
    }
    m
}
fn q14_word_count() {
    let vocab = [
        "the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "rust", "thread", "lock",
        "queue",
    ];
    let mut r = Rng(3);
    let text: String = (0..60_000)
        .map(|_| vocab[(r.below(12) * r.below(12) / 11) as usize])
        .collect::<Vec<_>>()
        .join(" ");
    let words: Vec<&str> = text.split_whitespace().collect();
    let want = count_seq(&words);
    let chunks: Vec<&[&str]> = words.chunks(words.len() / 8 + 1).collect();
    // (1) global mutex
    let global = Mutex::new(HashMap::<String, u64>::new());
    thread::scope(|s| {
        for c in &chunks {
            let global = &global;
            s.spawn(move || {
                for w in *c {
                    *global.lock().unwrap().entry(w.to_string()).or_insert(0) += 1;
                }
            });
        }
    });
    assert_eq!(global.into_inner().unwrap(), want);
    // (2) per-thread maps merged
    let parts: Vec<HashMap<String, u64>> = thread::scope(|s| {
        let hs: Vec<_> = chunks
            .iter()
            .map(|c| s.spawn(move || count_seq(c)))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut merged: HashMap<String, u64> = HashMap::new();
    for p in parts {
        for (k, v) in p {
            *merged.entry(k).or_insert(0) += v;
        }
    }
    assert_eq!(merged, want);
    // (3) sharded by word hash
    let shards: Vec<Mutex<HashMap<String, u64>>> =
        (0..8).map(|_| Mutex::new(HashMap::new())).collect();
    thread::scope(|s| {
        for c in &chunks {
            let shards = &shards;
            s.spawn(move || {
                for w in *c {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    w.hash(&mut h);
                    *shards[h.finish() as usize % 8]
                        .lock()
                        .unwrap()
                        .entry(w.to_string())
                        .or_insert(0) += 1;
                }
            });
        }
    });
    let mut sharded = HashMap::new();
    for s in shards {
        sharded.extend(s.into_inner().unwrap());
    }
    assert_eq!(sharded, want);
    assert_eq!(want.values().sum::<u64>(), words.len() as u64);
}

fn main() {
    let questions: [(&str, fn()); 3] = [
        ("Q12 thread pool + shutdown", q12_pool),
        ("Q13 parallel merge sort", q13_merge_sort),
        ("Q14 word count", q14_word_count),
    ];
    for (name, f) in questions {
        f();
        println!("{name}: ok");
    }
    println!("all {} concurrency questions verified", questions.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_runs_every_queued_job_even_after_a_panic() {
        let done = Arc::new(AtomicUsize::new(0));
        quiet(|| {
            let pool = Pool::new(2);
            pool.execute(|| panic!("one bad job"));
            for _ in 0..20 {
                let done = done.clone();
                pool.execute(move || {
                    done.fetch_add(1, Relaxed);
                });
            }
            pool.shutdown(); // drains the queue, then joins
        });
        assert_eq!(done.load(Relaxed), 20);
    }

    #[test]
    fn parallel_sort_matches_the_std_sort() {
        let mut r = Rng(0xFEED);
        let mut v: Vec<i64> = (0..5000).map(|_| r.below(1000) as i64 - 500).collect();
        let mut want = v.clone();
        want.sort();
        psort(&mut v, 3);
        assert_eq!(v, want);
        let counts = count_seq(&["a", "b", "a"]);
        assert_eq!((counts["a"], counts["b"]), (2, 1));
    }
}
