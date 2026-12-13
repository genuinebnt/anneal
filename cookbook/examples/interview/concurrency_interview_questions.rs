//! RECIPE 650 (interview): concurrency interview questions: a bounded blocking queue, a token-bucket rate limiter, and an LRU cache made concurrent (one lock vs sharded).
//! LEVEL: advanced
//! Use in: interview preparation for systems/backend roles, reviewing hand-rolled synchronisation, teaching Mutex+Condvar patterns.   Run: cargo run --release --example concurrency_interview_questions
//! COMMON USES: bounded channels, token buckets in API gateways, sharded caches.
#![allow(dead_code)]
//! Read: https://marabos.nl/atomics/ (Rust Atomics and Locks) and https://doc.rust-lang.org/nomicon/send-and-sync.html and https://doc.rust-lang.org/std/sync/struct.Condvar.html
//! Part 1 of 7 of the concurrency questions. Next: concurrency_interview_questions_locks_and_turns.rs (Q4-Q7).
//!
//! TRY NEXT:
//!   - [S] In Q1 replace the `while` around `Condvar::wait` with an `if`, add a second consumer, and predict which assertion fires; then restore it and explain why Q21's lost-wakeup demo (concurrency_interview_questions_wakeups_and_singleflight.rs) is the same bug.
//!   - [A] PROJECT: combine Q2 (token bucket), Q12 (pool) and Q1 (bounded queue) into an admission-controlled request server; add a deadlock check from Q11 on its lock order and test it with the model checker `model_checker_for_concurrent_code`.
//!
//! QUESTION BANK
//! Q1. Implement a thread-safe bounded blocking queue (Mutex + two Condvars). [Medium] [asked: very common]
//! Q2. Implement a thread-safe token-bucket rate limiter with an injectable clock. [Medium] [asked: very common]
//! Q3. Implement an LRU cache, then make it concurrent (one lock vs sharded). [Medium] [asked: very common]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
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
// Q1. bounded blocking queue
// ---------------------------------------------------------------------------
/// ANSWER: one Mutex guards `VecDeque` + `closed`; `not_full` makes producers wait, `not_empty` makes consumers wait.
/// ALWAYS wait in a `while` loop re-checking the predicate (spurious wakeups, and another thread may take the slot between the
/// notify and your wake-up). Notify AFTER changing state. `close()` lets consumers drain and then stop (no sentinel values needed).
/// Two condvars (not one) avoid waking the wrong kind of waiter; with one condvar you need `notify_all`.
///
/// REALLY TESTING: do you know the predicate loop, and can you shut it down cleanly?
/// WRONG: `if queue.is_empty() { wait }`, sleeping/polling, or holding the lock while doing the consumer's work.
/// FOLLOW-UP: how would you add `push_timeout`? `Condvar::wait_timeout_while`. How does this relate to `sync_channel(cap)`? It IS one.
struct BoundedQueue<T> {
    state: Mutex<(VecDeque<T>, bool)>, // (items, closed)
    not_empty: Condvar,
    not_full: Condvar,
    cap: usize,
    max_len_seen: AtomicUsize,
}
impl<T> BoundedQueue<T> {
    fn new(cap: usize) -> Self {
        assert!(cap > 0, "with no room every push would wait for ever");
        BoundedQueue {
            state: Mutex::new((VecDeque::new(), false)),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
            cap,
            max_len_seen: AtomicUsize::new(0),
        }
    }
    fn push(&self, v: T) -> Result<(), T> {
        let mut g = self.state.lock().unwrap();
        while g.0.len() == self.cap && !g.1 {
            g = self.not_full.wait(g).unwrap();
        }
        if g.1 {
            return Err(v);
        }
        g.0.push_back(v);
        self.max_len_seen.fetch_max(g.0.len(), Relaxed);
        self.not_empty.notify_one();
        Ok(())
    }
    fn pop(&self) -> Option<T> {
        let mut g = self.state.lock().unwrap();
        while g.0.is_empty() && !g.1 {
            g = self.not_empty.wait(g).unwrap();
        }
        let v = g.0.pop_front();
        if v.is_some() {
            self.not_full.notify_one();
        }
        v
    }
    fn close(&self) {
        self.state.lock().unwrap().1 = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }
}
fn q1_bounded_queue() {
    let q = Arc::new(BoundedQueue::new(8));
    let sum = Arc::new(AtomicU64::new(0));
    let producers: Vec<_> = (0..4u64)
        .map(|p| {
            let q = q.clone();
            thread::spawn(move || (0..5000u64).for_each(|i| q.push(p * 10_000 + i).unwrap()))
        })
        .collect();
    let consumers: Vec<_> = (0..4)
        .map(|_| {
            let (q, sum) = (q.clone(), sum.clone());
            thread::spawn(move || {
                let mut n = 0;
                while let Some(v) = q.pop() {
                    sum.fetch_add(v, Relaxed);
                    n += 1;
                }
                n
            })
        })
        .collect();
    producers.into_iter().for_each(|h| h.join().unwrap());
    q.close(); // all items are in; consumers drain then see None
    let popped: usize = consumers.into_iter().map(|h| h.join().unwrap()).sum();
    assert_eq!(popped, 20_000);
    let expect: u64 = (0..4u64)
        .map(|p| (0..5000u64).map(|i| p * 10_000 + i).sum::<u64>())
        .sum();
    assert_eq!(sum.load(Relaxed), expect, "lost or duplicated items");
    assert!(q.max_len_seen.load(Relaxed) <= 8, "capacity exceeded");
    assert_eq!(q.push(1), Err(1), "push after close is rejected");
    assert!(
        panics(|| drop(BoundedQueue::<u8>::new(0))),
        "capacity 0 is refused"
    );
}

// ---------------------------------------------------------------------------
// Q2. token bucket
// ---------------------------------------------------------------------------
/// ANSWER: state = (tokens, last_refill_time). On each call: refill `elapsed * rate` capped at `burst`, then take `n` if available.
/// The whole read-refill-take sequence must be ONE critical section (or one CAS loop on a packed word), otherwise two threads both
/// see "1 token left". Inject the clock (`now_ns` parameter) so tests are deterministic. Integer milli-tokens avoid float drift,
/// but each division leaves a remainder: carry it into the next refill, or frequent callers get less than the configured rate.
/// Variants: leaky bucket (queue + fixed drain), sliding window log/counter, GCRA (one timestamp per client, see the rate-limit track in the roadmap).
///
/// REALLY TESTING: atomicity of check-then-act and testability (time injection).
/// WRONG: `if tokens > 0 { tokens -= 1 }` on separate atomics; calling `Instant::now()` inside (untestable).
/// FOLLOW-UP: per-user limiters? A sharded map of buckets with eviction. Distributed? Redis Lua / GCRA.
struct TokenBucket {
    state: Mutex<(u64, u64, u64)>, // (milli-tokens, last refill ns, remainder in billionths of a milli-token)
    burst_milli: u64,
    rate_milli_per_s: u64,
}
impl TokenBucket {
    fn new(burst: u64, rate_per_s: u64) -> Self {
        TokenBucket {
            state: Mutex::new((burst.saturating_mul(1000), 0, 0)),
            burst_milli: burst.saturating_mul(1000),
            rate_milli_per_s: rate_per_s.saturating_mul(1000),
        }
    }
    fn try_acquire(&self, now_ns: u64, n: u64) -> bool {
        let mut g = self.state.lock().unwrap();
        let elapsed = now_ns.saturating_sub(g.1);
        let earned = elapsed as u128 * self.rate_milli_per_s as u128 + g.2 as u128;
        let total = g.0 as u128 + earned / 1_000_000_000;
        if total >= self.burst_milli as u128 {
            (g.0, g.2) = (self.burst_milli, 0); // a full bucket saves nothing, not even a fraction
        } else {
            (g.0, g.2) = (total as u64, (earned % 1_000_000_000) as u64);
        }
        g.1 = g.1.max(now_ns); // never back: an earlier time must not be credited again
        // `n` may come from a request: a cost too large to express is refused, not wrapped round to a small one
        match n.checked_mul(1000) {
            Some(cost) if g.0 >= cost => {
                g.0 -= cost;
                true
            }
            _ => false,
        }
    }
}
fn q2_token_bucket() {
    let b = TokenBucket::new(10, 100); // burst 10, 100 tokens/s
    assert_eq!(
        (0..11).filter(|_| b.try_acquire(0, 1)).count(),
        10,
        "burst then deny"
    );
    assert_eq!(
        (0..9).filter(|_| b.try_acquire(50_000_000, 1)).count(),
        5,
        "50 ms at 100/s refills 5"
    );
    assert!(!b.try_acquire(50_000_000, 1));
    assert_eq!(
        (0..99).filter(|_| b.try_acquire(10_000_000_000, 1)).count(),
        10,
        "refill is capped at the burst"
    );
    // Polling every 19,999 ns earns 1.9999 milli-tokens a time. After exactly 10 s at 100/s, 1000 tokens are due.
    let b = TokenBucket::new(1000, 100);
    assert!(b.try_acquire(0, 1000));
    let end = 10_000_000_000u64;
    for t in (19_999..end).step_by(19_999).chain([end]) {
        assert!(b.try_acquire(t, 0)); // takes nothing: only refills
    }
    assert!(
        b.try_acquire(end, 999) && b.try_acquire(end, 1) && !b.try_acquire(end, 1),
        "refill remainders were lost"
    );
    // time spent full earns nothing, and a clock that goes back earns nothing twice (100/s: one token per 10 ms)
    let b = TokenBucket::new(1, 100);
    assert!(b.try_acquire(1_000_000_000, 1));
    assert!(!b.try_acquire(5_000_000, 1));
    assert!(!b.try_acquire(1_009_999_999, 1));
    assert!(b.try_acquire(1_010_000_000, 1));
    // a cost whose milli-token count overflows u64 (this one would wrap to 384) is refused and takes nothing
    let b = TokenBucket::new(10, 1);
    assert!(!b.try_acquire(0, u64::MAX / 1000 + 1) && !b.try_acquire(0, u64::MAX));
    assert!(b.try_acquire(0, 10));
    // 8 threads at the same instant: exactly `burst` admissions, never more
    let b = Arc::new(TokenBucket::new(25, 10));
    let admitted = Arc::new(AtomicUsize::new(0));
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let (b, a) = (b.clone(), admitted.clone());
            thread::spawn(move || {
                for _ in 0..100 {
                    if b.try_acquire(1_000, 1) {
                        a.fetch_add(1, Relaxed);
                    }
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(admitted.load(Relaxed), 25);
}

// ---------------------------------------------------------------------------
// Q3. LRU cache and its concurrent versions
// ---------------------------------------------------------------------------
/// ANSWER: LRU needs O(1) lookup AND O(1) "move to most recent / evict oldest". Classic: HashMap + doubly linked list. In Rust, intrusive
/// pointers fight the borrow checker, so use an index-linked list in a Vec, or (as here) a monotonically increasing TICK per entry plus a
/// `BTreeMap<tick, key>` (O(log n)). Concurrency: `get` MUTATES (recency), so even reads need `&mut`/a Mutex; a RwLock does not help.
/// The fix is SHARDING: N independent LRUs chosen by key hash, each with its own lock (capacity per shard, so global LRU order is approximate).
///
/// REALLY TESTING: can you see that a read path mutates, and do you reach for sharding instead of a global lock or lock-free heroics?
/// WRONG: RwLock<HashMap> with `get` updating a shared linked list without a write lock; evicting while iterating.
/// FOLLOW-UP: TinyLFU/W-TinyLFU admission (see the cookbook `caching` recipes), TTL, `moka`/`quick_cache` as production choices.
struct Lru<K, V> {
    cap: usize,
    tick: u64,
    map: HashMap<K, (V, u64)>,
    order: BTreeMap<u64, K>,
}
impl<K: Hash + Eq + Clone, V: Clone> Lru<K, V> {
    fn new(cap: usize) -> Self {
        Lru {
            cap,
            tick: 0,
            map: HashMap::new(),
            order: BTreeMap::new(),
        }
    }
    fn touch(&mut self, k: &K) {
        self.tick += 1;
        if let Some((_, t)) = self.map.get_mut(k) {
            self.order.remove(t);
            *t = self.tick;
            self.order.insert(self.tick, k.clone());
        }
    }
    fn get(&mut self, k: &K) -> Option<V> {
        let v = self.map.get(k)?.0.clone();
        self.touch(k);
        Some(v)
    }
    fn put(&mut self, k: K, v: V) {
        if self.map.contains_key(&k) {
            self.map.get_mut(&k).unwrap().0 = v;
            self.touch(&k);
            return;
        }
        if self.cap == 0 {
            return; // holds nothing: there is no entry to evict
        }
        if self.map.len() == self.cap {
            let (&oldest, _) = self.order.iter().next().unwrap();
            let victim = self.order.remove(&oldest).unwrap();
            self.map.remove(&victim);
        }
        self.tick += 1;
        self.order.insert(self.tick, k.clone());
        self.map.insert(k, (v, self.tick));
    }
    fn len(&self) -> usize {
        self.map.len()
    }
}
struct ShardedLru<V> {
    shards: Vec<Mutex<Lru<u64, V>>>,
}
impl<V: Clone> ShardedLru<V> {
    fn new(shards: usize, cap_each: usize) -> Self {
        ShardedLru {
            shards: (0..shards)
                .map(|_| Mutex::new(Lru::new(cap_each)))
                .collect(),
        }
    }
    fn shard(&self, k: u64) -> MutexGuard<'_, Lru<u64, V>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        k.hash(&mut h);
        self.shards[h.finish() as usize % self.shards.len()]
            .lock()
            .unwrap()
    }
}
fn q3_lru() {
    // differential test against an obviously-correct O(n) model
    let mut lru = Lru::new(5);
    let mut model: Vec<(u64, u64)> = Vec::new(); // front = least recent
    let mut r = Rng(7);
    for _ in 0..20_000 {
        let k = r.below(9);
        if r.below(2) == 0 {
            let v = r.next();
            lru.put(k, v);
            model.retain(|e| e.0 != k);
            model.push((k, v));
            if model.len() > 5 {
                model.remove(0);
            }
        } else {
            let want = model.iter().position(|e| e.0 == k).map(|i| {
                let e = model.remove(i);
                model.push(e);
                e.1
            });
            assert_eq!(lru.get(&k), want);
        }
        assert_eq!(lru.len(), model.len());
    }
    let mut empty = Lru::new(0);
    empty.put(1u64, 1u64);
    assert_eq!(
        (empty.get(&1), empty.len()),
        (None, 0),
        "capacity 0 holds nothing"
    );
    let sh = Arc::new(ShardedLru::new(8, 64));
    let hs: Vec<_> = (0..8u64)
        .map(|t| {
            let sh = sh.clone();
            thread::spawn(move || {
                let mut r = Rng(t + 1);
                for _ in 0..20_000 {
                    let k = r.below(2000);
                    if r.below(3) == 0 {
                        sh.shard(k).put(k, k * 2);
                    } else if let Some(v) = sh.shard(k).get(&k) {
                        assert_eq!(v, k * 2, "value does not belong to its key");
                    }
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert!(
        sh.shards.iter().all(|s| s.lock().unwrap().len() <= 64),
        "a shard exceeded its capacity"
    );
}

fn main() {
    let questions: [(&str, fn()); 3] = [
        ("Q1  bounded blocking queue", q1_bounded_queue),
        ("Q2  token bucket", q2_token_bucket),
        ("Q3  LRU + sharded", q3_lru),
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
    fn close_lets_consumers_drain_then_stop() {
        let q = BoundedQueue::new(2);
        assert_eq!((q.push(1), q.push(2)), (Ok(()), Ok(())));
        q.close();
        assert_eq!(q.push(3), Err(3), "a closed queue hands the item back");
        assert_eq!((q.pop(), q.pop(), q.pop()), (Some(1), Some(2), None));
    }

    #[test]
    fn token_bucket_spends_the_burst_then_refills_at_the_rate() {
        let b = TokenBucket::new(2, 1); // 2 tokens, 1 more per second
        assert!(b.try_acquire(0, 1) && b.try_acquire(0, 1));
        assert!(!b.try_acquire(0, 1));
        assert!(!b.try_acquire(999_999_999, 1), "not a whole token yet");
        assert!(
            b.try_acquire(1_000_000_000, 1),
            "the carried remainder completes it"
        );
        assert!(
            !b.try_acquire(60_000_000_000, u64::MAX),
            "a cost that overflows is refused"
        );
    }

    #[test]
    fn lru_evicts_the_least_recently_used_key() {
        let mut l = Lru::new(2);
        l.put("a", 1);
        l.put("b", 2);
        assert_eq!(l.get(&"a"), Some(1)); // "a" is now the most recent
        l.put("c", 3);
        assert_eq!((l.get(&"b"), l.get(&"a"), l.len()), (None, Some(1), 2));
    }
}
