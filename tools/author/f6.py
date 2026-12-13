from author import T, allow, write_track

P = []

# Section F grading (CURRICULUM §6.1): layout first, then relative timing, and timing only for big wins. These problems
# time threads, so a timing check is skipped on a machine with one core, where contention cannot happen. The false-sharing
# timing check also runs on x86-64 only: Apple's cache line is 128 bytes, so 64-byte padding is not enough there.

# ---------------------------------------------------------------- contention (medium)

HAMMER = """
#[allow(dead_code)]
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Runs `work` on `threads` threads at once and waits for all of them.
#[allow(dead_code)]
fn hammer(threads: usize, work: impl Fn() + Sync) {
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(&work);
        }
    });
}
"""

COUNTER_HEAD = """
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
"""

COUNTER_STARTER = COUNTER_HEAD + """
/// A counter that many threads add to and one thread reads from time to time.
pub struct Counter {
    total: AtomicU64,
}

impl Counter {
    /// A counter spread over `shards` slots (at least one).
    pub fn new(_shards: usize) -> Counter {
        Counter { total: AtomicU64::new(0) }
    }

    /// Adds `n`. Callable from any number of threads through a shared reference.
    pub fn add(&self, n: u64) {
        self.total.fetch_add(n, Relaxed);
    }

    /// The sum of everything added so far. Totals fit in a u64.
    pub fn get(&self) -> u64 {
        self.total.load(Relaxed)
    }
}
"""


def counter_solution(pad="#[repr(align(64))]\n", get="self.shards.iter().map(|s| s.0.load(Relaxed)).sum()", shard="MY_SHARD.with(|s| *s) % self.shards.len()"):
    return COUNTER_HEAD + """
/// One slot of the counter. `align(64)` gives each slot a cache line of its own, so one thread's adds do not invalidate
/// the line another thread is adding to.
""" + pad + """struct Shard(AtomicU64);

static NEXT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    // Threads take shard numbers in turn, the first time they add. With at least as many shards as threads, no two share one.
    static MY_SHARD: usize = NEXT.fetch_add(1, Relaxed);
}

/// A counter that many threads add to and one thread reads from time to time.
pub struct Counter {
    shards: Vec<Shard>,
}

impl Counter {
    /// A counter spread over `shards` slots (at least one).
    pub fn new(shards: usize) -> Counter {
        Counter { shards: (0..shards.max(1)).map(|_| Shard(AtomicU64::new(0))).collect() }
    }

    /// Adds `n`. Callable from any number of threads through a shared reference.
    pub fn add(&self, n: u64) {
        let i = """ + shard + """;
        self.shards[i].0.fetch_add(n, Relaxed);
    }

    /// The sum of everything added so far. Totals fit in a u64.
    pub fn get(&self) -> u64 {
        """ + get + """
    }
}
"""


COUNTER_SOLUTION = counter_solution()

COUNTER_TEST_HEAD = HAMMER + """
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// What the starter does: every thread adds to one atomic.
#[allow(dead_code)]
struct Naive(AtomicU64);

impl Naive {
    #[allow(dead_code)]
    fn add(&self, n: u64) {
        self.0.fetch_add(n, Relaxed);
    }
}
"""

COUNTER_RANDOM = """
#[test]
fn random_shard_and_thread_counts_add_up() {
    let mut rng = anneal_prelude::Rng::new(8101);
    for _ in 0..40 {
        let shards = rng.int(0, 12) as usize;
        let threads = rng.int(1, 6) as usize;
        let per_thread = rng.int(0, 2000) as u64;
        let step = rng.int(0, 5) as u64;
        let c = Counter::new(shards);
        hammer(threads, || {
            for _ in 0..per_thread {
                c.add(step);
            }
        });
        check!(format!("{shards} shards, {threads} threads, {per_thread} adds of {step}"), c.get(), threads as u64 * per_thread * step);
    }
}
"""

P.append(dict(
    slug="sharded-counter", title="A counter that scales with threads", mode="write", level="medium", stage="contention",
    tags=["false sharing", "cache line", "sharding", "AtomicU64", "thread_local", "repr(align)"],
    teaches=["Threads adding to one atomic take turns: the cache line holding it moves between cores on every add, so four threads are slower than one.",
             "Sharding gives each thread its own counter, and the read adds them up. Writes stop contending, and the read costs one load per shard.",
             "Shards that sit in the same cache line still contend. `#[repr(align(64))]` puts each in a line of its own.",
             "`Relaxed` is enough for a counter that is only read as a total: no other memory depends on the order of the adds."],
    statement="""
        Four threads add to one `AtomicU64`. Each add needs the cache line that holds it, so the line travels from core
        to core, and four threads end up slower than one. Fix that, keeping the same API.

        `Counter::new(shards)` makes a counter with `shards` slots (at least one: `new(0)` makes one). `add(n)` adds
        to the calling thread's slot, and `get()` returns the sum of all slots. Threads take slots in turn, the first
        time they add, so with at least as many slots as threads no two share one.

        `add` takes `&self` and is called from many threads at once. The tests run four threads against your counter
        and against the starter's single atomic, and need yours to be at least 2.5 times faster.
    """,
    examples=[("Counter::new(8), then 4 threads each add 1000 times", "get() == 4000"), ("Counter::new(0).get()", "0")],
    constraints=["std only", "get is called after the writers are done, or from one thread while they run", "totals fit in a u64"],
    starter=COUNTER_STARTER,
    solution=COUNTER_SOLUTION,
    visible=[
        COUNTER_TEST_HEAD + """""",
        T("a_new_counter_reads_zero", "Counter::new(4).get()", "Counter::new(4).get()", "0"),
        T("adds_accumulate", "add 5, add 7, add 0", "c.get()", "12", setup="let c = Counter::new(4);\nc.add(5);\nc.add(7);\nc.add(0);"),
        T("zero_shards_still_works", "Counter::new(0), add 9", "c.get()", "9", setup="let c = Counter::new(0);\nc.add(9);"),
        T("many_threads_add_up", "8 threads, 100000 adds of 1, 16 shards", "c.get()", "800_000",
          setup="let c = Counter::new(16);\nhammer(8, || {\n    for _ in 0..100_000 {\n        c.add(1);\n    }\n});"),
        T("more_threads_than_shards", "6 threads, 2 shards", "c.get()", "6 * 10_000 * 3",
          setup="let c = Counter::new(2);\nhammer(6, || {\n    for _ in 0..10_000 {\n        c.add(3);\n    }\n});"),
        """
        #[test]
        fn four_threads_beat_one_atomic() {
            if cores() < 2 {
                println!("skipped: one core, so there is nothing to contend for");
                return;
            }
            let (naive, yours) = (Naive(AtomicU64::new(0)), Counter::new(16));
            anneal_prelude::assert_faster(
                "4 threads x 1M adds",
                2.5,
                5,
                || hammer(4, || (0..1_000_000).for_each(|_| naive.add(1))),
                || hammer(4, || (0..1_000_000).for_each(|_| yours.add(1))),
            );
            check!("the adds were all counted", yours.get() % 4_000_000, 0);
        }
        """,
    ],
    hidden=[
        COUNTER_TEST_HEAD,
        T("one_shard_is_a_plain_counter", "Counter::new(1), 4 threads of 50000 adds", "c.get()", "200_000",
          setup="let c = Counter::new(1);\nhammer(4, || {\n    for _ in 0..50_000 {\n        c.add(1);\n    }\n});"),
        T("big_shard_count", "Counter::new(1000), 4 threads", "c.get()", "40_000",
          setup="let c = Counter::new(1000);\nhammer(4, || {\n    for _ in 0..10_000 {\n        c.add(1);\n    }\n});"),
        T("large_increments", "add u32::MAX three times", "c.get()", "3 * u32::MAX as u64", setup="let c = Counter::new(4);\nfor _ in 0..3 {\n    c.add(u32::MAX as u64);\n}"),
        T("reads_while_writers_run_never_exceed_the_final_total", "a reader polls while 4 threads add", "(ok, c.get())", "(true, 400_000)",
          setup="let c = Counter::new(8);\nlet mut ok = true;\nstd::thread::scope(|s| {\n    for _ in 0..4 {\n        s.spawn(|| {\n            for _ in 0..100_000 {\n                c.add(1);\n            }\n        });\n    }\n    let mut last = 0;\n    for _ in 0..200 {\n        let now = c.get();\n        ok &= now >= last && now <= 400_000;\n        last = now;\n    }\n});"),
        """
        #[test]
        fn the_counter_can_be_shared() {
            fn assert_sync<T: Sync + Send>() {}
            assert_sync::<Counter>();
        }
        """,
        T("a_shared_counter_across_scopes", "the same counter used by two rounds of threads", "c.get()", "2 * 4 * 5000",
          setup="let c = Counter::new(8);\nfor _ in 0..2 {\n    hammer(4, || {\n        for _ in 0..5000 {\n            c.add(1);\n        }\n    });\n}"),
        T("two_counters_are_independent", "adds to a do not show in b", "(a.get(), b.get())", "(10, 3)",
          setup="let (a, b) = (Counter::new(4), Counter::new(4));\na.add(10);\nb.add(3);"),
        T("a_single_thread_sees_its_own_adds", "1000 adds of 2 from one thread over 8 shards", "c.get()", "2000",
          setup="let c = Counter::new(8);\nfor _ in 0..1000 {\n    c.add(2);\n}"),
        COUNTER_RANDOM,
        """
        #[test]
        fn eight_threads_on_sixteen_shards_beat_one_atomic_by_more_than_two() {
            if cores() < 4 {
                println!("skipped: fewer than four cores");
                return;
            }
            let (naive, yours) = (Naive(AtomicU64::new(0)), Counter::new(16));
            anneal_prelude::assert_faster(
                "8 threads x 500k adds",
                2.0,
                5,
                || hammer(8, || (0..500_000).for_each(|_| naive.add(1))),
                || hammer(8, || (0..500_000).for_each(|_| yours.add(1))),
            );
        }
        """,
    ],
    hints=[("approach", "One atomic is one cache line, and every add moves it to the adding core. Give each thread its own counter and add them up when asked."),
           ("rust", "`Vec` of a `#[repr(align(64))] struct Shard(AtomicU64)`. Pick the shard from a `thread_local!` number handed out by a global `AtomicUsize`, modulo the shard count."),
           ("edge case", "Without the alignment, eight `AtomicU64`s share one 64-byte line and the shards contend as before. `Relaxed` is enough for both the add and the load.")],
    notes=("""A cache line is the unit the cores trade. An `AtomicU64` add needs the line in exclusive state, so with one hot counter the line bounces between cores on every add, at roughly the cost of a cache miss. Sharding turns one hot line into one line per thread, and the add becomes a local read-modify-write.

Sharding moves the cost to the read, which now loads every shard. That is the right trade for a metrics counter that is added to a million times for every time it is read. `crossbeam-utils`' `CachePadded` does the alignment, with 128 bytes on aarch64 and recent x86-64 for the same reason.""", "O(1) per add, O(shards) per get", "O(shards) cache lines"),
    follow_up="A thread that exits and a new one that starts take the next shard number. What happens over a long-running server that spawns a thread per request, and what would you do?",
    source="crossbeam CachePadded, Linux per-CPU counters, Prometheus client libraries",
    related=["C3", "F2"],
    perf=dict(release=True),
    wrong=dict(
        shards_share_cache_lines=counter_solution(pad=""),
        get_reads_one_shard=counter_solution(get="self.shards[0].0.load(Relaxed)"),
        everyone_uses_shard_zero=counter_solution(shard="0"),
    ),
))

# ---------------------------------------------------------------- fix: false sharing

SLOTS_HEAD = """
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
"""


def slots_source(attr, body_extra=""):
    return SLOTS_HEAD + """
/// One worker's counter. Worker `i` only ever touches slot `i`.
""" + attr + """pub struct Slot(pub AtomicU64);

/// The per-worker counters of a thread pool.
pub struct Slots {
    slots: Vec<Slot>,
}

impl Slots {
    pub fn new(workers: usize) -> Slots {
        Slots { slots: (0..workers).map(|_| Slot(AtomicU64::new(0))).collect() }
    }

    /// Worker `i` counts `times` events.
    pub fn bump(&self, i: usize, times: u64) {
        for _ in 0..times {
            self.slots[i].0.fetch_add(1, Relaxed);
        }
    }

    /// The events counted by all workers.
    pub fn total(&self) -> u64 {
        self.slots.iter().map(|s| s.0.load(Relaxed)).sum()
    }

    /// The address of slot `i`, for the layout tests.
    pub fn address(&self, i: usize) -> usize {
        &self.slots[i] as *const Slot as usize
    }
}
"""


SLOTS_STARTER = slots_source("")
SLOTS_SOLUTION = slots_source("#[repr(align(64))]\n")

SLOTS_TEST_HEAD = HAMMER + """
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::mem::{align_of, size_of};

/// The layout of the starter, kept here so the test can time against it.
#[allow(dead_code)]
struct Bare(AtomicU64);
"""

SLOTS_RANDOM = """
#[test]
fn random_worker_counts_and_bumps_add_up() {
    let mut rng = anneal_prelude::Rng::new(8202);
    for _ in 0..40 {
        let workers = rng.int(1, 9) as usize;
        let bumps: Vec<u64> = (0..workers).map(|_| rng.int(0, 3000) as u64).collect();
        let s = Slots::new(workers);
        std::thread::scope(|sc| {
            for (i, &n) in bumps.iter().enumerate() {
                let s = &s;
                sc.spawn(move || s.bump(i, n));
            }
        });
        check!(format!("{workers} workers bumping {bumps:?}"), s.total(), bumps.iter().sum::<u64>());
    }
}
"""

P.append(dict(
    slug="fix-false-sharing", title="Fix: eight workers, no faster than one", mode="fix", level="medium", stage="contention",
    tags=["false sharing", "repr(align)", "cache line", "size_of", "align_of"],
    teaches=["Two values in one cache line contend even when different threads touch different values: the line moves, not the variable.",
             "`#[repr(align(64))]` raises a type's alignment, and so its size, to a whole number of cache lines.",
             "The layout is checkable: `size_of` and `align_of` say whether slots can share a line, and the timing confirms it."],
    statement="""
        A thread pool keeps one counter per worker. Worker `i` only touches slot `i`, so nothing is shared, and yet
        eight workers bumping their slots run no faster than one. A `Slot` is 8 bytes, so eight slots share one
        64-byte cache line, and every bump pulls that line away from the other cores.

        Change `Slot` so that each slot has a cache line of its own. Do not change anything else.

        Slots must be at least 64 bytes and 64-byte aligned, so that the vector's elements start on line boundaries.
        On x86-64 the tests also time four workers against the unpadded layout and need 3 times.
    """,
    examples=[("size_of::<Slot>(), align_of::<Slot>()", "64, 64"), ("address(1) - address(0)", "at least 64")],
    constraints=["std only", "the public API stays as it is", "x86-64 and aarch64 both run the layout tests"],
    starter=SLOTS_STARTER,
    solution=SLOTS_SOLUTION,
    rules=dict(lines=3),
    visible=[
        SLOTS_TEST_HEAD,
        T("a_slot_fills_a_cache_line", "size_of::<Slot>(), align_of::<Slot>()", "(size_of::<Slot>() >= 64, align_of::<Slot>() >= 64)", "(true, true)"),
        T("consecutive_slots_are_a_line_apart", "address(1) - address(0)", "s.address(1) - s.address(0) >= 64", "true", setup="let s = Slots::new(4);"),
        T("slots_start_on_line_boundaries", "address(0) % 64", "(0..4).all(|i| s.address(i) % 64 == 0)", "true", setup="let s = Slots::new(4);"),
        T("bumps_add_up", "worker 0 bumps 3, worker 1 bumps 4", "s.total()", "7", setup="let s = Slots::new(2);\ns.bump(0, 3);\ns.bump(1, 4);"),
        T("workers_in_parallel", "8 workers, 10000 bumps each", "s.total()", "80_000",
          setup="let s = Slots::new(8);\nstd::thread::scope(|sc| {\n    for i in 0..8 {\n        let s = &s;\n        sc.spawn(move || s.bump(i, 10_000));\n    }\n});"),
        """
        #[test]
        fn four_padded_workers_beat_four_bare_ones() {
            if cores() < 4 || !cfg!(target_arch = "x86_64") {
                println!("skipped: needs four cores and x86-64's 64-byte lines");
                return;
            }
            let bare: Vec<Bare> = (0..4).map(|_| Bare(AtomicU64::new(0))).collect();
            let yours = Slots::new(4);
            anneal_prelude::assert_faster(
                "4 workers x 2M bumps",
                3.0,
                5,
                || std::thread::scope(|s| {
                    for slot in &bare {
                        s.spawn(move || (0..2_000_000).for_each(|_| { slot.0.fetch_add(1, Relaxed); }));
                    }
                }),
                || std::thread::scope(|s| {
                    for i in 0..4 {
                        let yours = &yours;
                        s.spawn(move || yours.bump(i, 2_000_000));
                    }
                }),
            );
        }
        """,
    ],
    hidden=[
        SLOTS_TEST_HEAD,
        T("the_size_is_a_multiple_of_the_alignment", "size_of::<Slot>() % align_of::<Slot>()", "size_of::<Slot>() % align_of::<Slot>()", "0"),
        T("alignment_is_a_power_of_two_at_least_64", "align_of::<Slot>()", "align_of::<Slot>().is_power_of_two() && align_of::<Slot>() >= 64", "true"),
        T("no_two_slots_share_a_line", "slot i and i+1 for 16 slots", "(0..15).all(|i| s.address(i) / 64 != s.address(i + 1) / 64)", "true", setup="let s = Slots::new(16);"),
        T("the_counter_is_still_eight_bytes_of_state", "the AtomicU64 field is public and readable", "s.total()", "11",
          setup="let s = Slots::new(2);\ns.bump(1, 11);"),
        T("empty_pool", "Slots::new(0).total()", "Slots::new(0).total()", "0"),
        T("zero_bumps", "bump(0, 0)", "s.total()", "0", setup="let s = Slots::new(1);\ns.bump(0, 0);"),
        T("one_worker", "Slots::new(1), bump 5", "s.total()", "5", setup="let s = Slots::new(1);\ns.bump(0, 5);"),
        """
        #[test]
        #[should_panic]
        fn a_missing_worker_panics() {
            Slots::new(2).bump(2, 1);
        }
        """,
        SLOTS_RANDOM,
    ],
    hints=[("approach", "The slots are 8 bytes each, so eight share a line. The type's alignment decides where an array of them can put each one."),
           ("rust", "`#[repr(align(64))]` on `Slot`. A type's size is rounded up to its alignment, so the slot becomes 64 bytes by itself."),
           ("edge case", "Padding with a `[u8; 56]` field gives the right size and the wrong alignment: the `Vec` may start anywhere, and slots then straddle two lines. The alignment is the fix.")],
    notes=("""False sharing is contention on a line, not on a variable. The hardware moves whole 64-byte lines between cores, so two threads writing two different `u64`s in one line fight as if they wrote the same one. The fix is layout: `#[repr(align(64))]` raises both the alignment and the size of `Slot` to 64, and `Vec<Slot>` then puts each slot in its own line.

On Apple silicon the line is 128 bytes, which is why `crossbeam`'s `CachePadded` uses 128 there and on recent x86-64 (the adjacent-line prefetcher pairs lines). The layout tests here ask for at least 64 and pass for 128. The timing check runs on x86-64 only.""", "O(1)", "one cache line per worker"),
    follow_up="A struct holds a read-mostly config next to a hot counter that is written by one thread. Is padding between them false-sharing protection or waste, and how would you check?",
    source="crossbeam CachePadded, the Linux kernel's ____cacheline_aligned",
    related=["F2", "C3"],
    perf=dict(release=True),
    wrong=dict(
        padded_but_not_aligned=slots_source("#[repr(C)]\n").replace("pub struct Slot(pub AtomicU64);", "pub struct Slot(pub AtomicU64, [u8; 56]);").replace("Slot(AtomicU64::new(0))", "Slot(AtomicU64::new(0), [0; 56])"),
        aligned_to_eight=slots_source("#[repr(align(8))]\n"),
        aligned_to_thirty_two=slots_source("#[repr(align(32))]\n"),
    ),
))

# ---------------------------------------------------------------- sharded map

MAP_HEAD = """
use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};
use std::sync::{Mutex, RwLock};
"""

MAP_STARTER = MAP_HEAD + """
/// A map shared by many threads. All methods take `&self`.
pub struct ShardedMap<K, V> {
    inner: Mutex<HashMap<K, V>>,
}

impl<K: Hash + Eq, V: Clone> ShardedMap<K, V> {
    /// A map split into `shards` independently locked parts (at least one).
    pub fn new(_shards: usize) -> Self {
        ShardedMap { inner: Mutex::new(HashMap::new()) }
    }

    /// Stores `value` under `key` and returns the value it replaced.
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.inner.lock().unwrap().insert(key, value)
    }

    /// A copy of the value under `key`.
    pub fn get(&self, key: &K) -> Option<V> {
        self.inner.lock().unwrap().get(key).cloned()
    }

    /// Removes `key` and returns its value.
    pub fn remove(&self, key: &K) -> Option<V> {
        self.inner.lock().unwrap().remove(key)
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
"""


def map_solution(shard_of="self.hasher.hash_one(key) as usize % self.shards.len()", get_lock="read", n_expr="shards.max(1)", len_body="self.shards.iter().map(|s| s.read().unwrap().len()).sum()"):
    return MAP_HEAD.replace("use std::sync::{Mutex, RwLock};", "use std::sync::RwLock;") + """
/// A map shared by many threads. All methods take `&self`.
pub struct ShardedMap<K, V> {
    hasher: RandomState,
    shards: Vec<RwLock<HashMap<K, V>>>,
}

impl<K: Hash + Eq, V: Clone> ShardedMap<K, V> {
    /// A map split into `shards` independently locked parts (at least one).
    pub fn new(shards: usize) -> Self {
        let n = """ + n_expr + """;
        ShardedMap { hasher: RandomState::new(), shards: (0..n).map(|_| RwLock::new(HashMap::new())).collect() }
    }

    fn shard(&self, key: &K) -> &RwLock<HashMap<K, V>> {
        &self.shards[""" + shard_of.replace("key)", "key)") + """]
    }

    /// Stores `value` under `key` and returns the value it replaced.
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.shard(&key).write().unwrap().insert(key, value)
    }

    /// A copy of the value under `key`.
    pub fn get(&self, key: &K) -> Option<V> {
        self.shard(key).""" + get_lock + """().unwrap().get(key).cloned()
    }

    /// Removes `key` and returns its value.
    pub fn remove(&self, key: &K) -> Option<V> {
        self.shard(key).write().unwrap().remove(key)
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        """ + len_body + """
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
"""


MAP_SOLUTION = map_solution()

MAP_TEST_HEAD = HAMMER + """
use std::collections::HashMap;
use std::sync::Mutex;

/// The starter's layout, kept here so the test can time against it.
#[allow(dead_code)]
struct Single(Mutex<HashMap<u64, u64>>);

#[allow(dead_code)]
fn next(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}
"""

MAP_RANDOM = """
#[test]
fn random_operations_match_a_hashmap() {
    let mut rng = anneal_prelude::Rng::new(8303);
    for _ in 0..200 {
        let shards = rng.int(0, 9) as usize;
        let m: ShardedMap<u32, u32> = ShardedMap::new(shards);
        let mut model: HashMap<u32, u32> = HashMap::new();
        let mut log = Vec::new();
        for _ in 0..rng.int(0, 40) {
            let (k, v) = (rng.int(0, 12) as u32, rng.int(0, 99) as u32);
            match rng.below(3) {
                0 => {
                    log.push(format!("insert({k}, {v})"));
                    check!(format!("{shards} shards: {}", log.join(", ")), m.insert(k, v), model.insert(k, v));
                }
                1 => {
                    log.push(format!("remove({k})"));
                    check!(format!("{shards} shards: {}", log.join(", ")), m.remove(&k), model.remove(&k));
                }
                _ => {
                    log.push(format!("get({k})"));
                    check!(format!("{shards} shards: {}", log.join(", ")), m.get(&k), model.get(&k).copied());
                }
            }
            check!(format!("{shards} shards: len after {}", log.join(", ")), m.len(), model.len());
        }
    }
}
"""

P.append(dict(
    slug="sharded-map", title="A map that scales with readers", mode="write", level="medium", stage="contention",
    tags=["sharding", "RwLock", "Mutex", "lock contention", "HashMap", "hash_one"],
    teaches=["One lock over a whole map serialises every operation, reads included, so more threads add waiting and not speed.",
             "Sharding splits the keys over several locks by hash: two operations on different shards never meet.",
             "A `RwLock` lets readers on one shard run together, which a `Mutex` does not.",
             "The shard must be a pure function of the key, the same for every operation on that key."],
    statement="""
        A cache is shared by many threads and read much more often than it is written. The starter keeps one
        `HashMap` behind one `Mutex`, so every operation waits for every other.

        Make `ShardedMap` split its keys over `shards` independently locked maps, chosen by the key's hash. `new(0)`
        makes one shard. `insert`, `get`, `remove` and `len` behave exactly as on a `HashMap`. `len` is the sum of the
        shards and need not be a snapshot while writers run.

        The tests run four threads of mostly reads against your map and against the starter's single mutex, and
        need yours to be at least 2 times faster.
    """,
    examples=[("m.insert(1, \"a\"), m.insert(1, \"b\")", "None, then Some(\"a\")"), ("m.get(&2)", "None")],
    constraints=["std only", "V: Clone, and get returns a copy", "the shard count is fixed at new"],
    starter=MAP_STARTER,
    solution=MAP_SOLUTION,
    visible=[
        MAP_TEST_HEAD,
        T("insert_returns_the_old_value", "insert(1, 10) then insert(1, 11)", "(a, b)", "(None, Some(10))", setup="let m = ShardedMap::new(4);\nlet a = m.insert(1u32, 10u32);\nlet b = m.insert(1, 11);"),
        T("get_and_remove", "insert 1 and 2, get 1, remove 1, get 1", "(g, r, after, m.len())", "(Some(\"a\"), Some(\"a\"), None, 1)",
          setup="let m = ShardedMap::new(4);\nm.insert(1u32, \"a\");\nm.insert(2, \"b\");\nlet g = m.get(&1);\nlet r = m.remove(&1);\nlet after = m.get(&1);"),
        T("missing_keys", "get and remove on an empty map", "(m.get(&5), m.remove(&5), m.len(), m.is_empty())", "(None, None, 0, true)", setup="let m: ShardedMap<u32, u32> = ShardedMap::new(4);"),
        T("zero_shards_still_works", "ShardedMap::new(0), insert 3", "m.get(&3)", "Some(9)", setup="let m = ShardedMap::new(0);\nm.insert(3u32, 9u32);"),
        T("a_thousand_keys_over_eight_shards", "insert 1000 keys, read them all back", "(m.len(), (0..1000u32).all(|k| m.get(&k) == Some(k * 2)))", "(1000, true)",
          setup="let m = ShardedMap::new(8);\nfor k in 0..1000u32 {\n    m.insert(k, k * 2);\n}"),
        """
        #[test]
        fn four_threads_of_mostly_reads_beat_one_mutex() {
            if cores() < 2 {
                println!("skipped: one core, so there is nothing to contend for");
                return;
            }
            let single = Single(Mutex::new((0..10_000u64).map(|k| (k, k)).collect()));
            let yours = ShardedMap::new(16);
            for k in 0..10_000u64 {
                yours.insert(k, k);
            }
            let ops = 200_000;
            anneal_prelude::assert_faster(
                "4 threads x 200k operations, 90% reads",
                2.0,
                5,
                || hammer(4, || {
                    let mut s = 0x9E37_79B9_7F4A_7C15u64;
                    for _ in 0..ops {
                        let (r, k) = (next(&mut s), next(&mut s) % 10_000);
                        if r % 10 == 0 {
                            single.0.lock().unwrap().insert(k, r);
                        } else {
                            std::hint::black_box(single.0.lock().unwrap().get(&k).copied());
                        }
                    }
                }),
                || hammer(4, || {
                    let mut s = 0x9E37_79B9_7F4A_7C15u64;
                    for _ in 0..ops {
                        let (r, k) = (next(&mut s), next(&mut s) % 10_000);
                        if r % 10 == 0 {
                            yours.insert(k, r);
                        } else {
                            std::hint::black_box(yours.get(&k));
                        }
                    }
                }),
            );
        }
        """,
    ],
    hidden=[
        MAP_TEST_HEAD,
        T("one_shard", "ShardedMap::new(1) holds 100 keys", "(m.len(), m.get(&99))", "(100, Some(99))", setup="let m = ShardedMap::new(1);\nfor k in 0..100u32 {\n    m.insert(k, k);\n}"),
        T("sixty_four_shards", "ShardedMap::new(64) holds 1000 keys", "(m.len(), m.get(&999))", "(1000, Some(999))", setup="let m = ShardedMap::new(64);\nfor k in 0..1000u32 {\n    m.insert(k, k);\n}"),
        T("string_keys", "String keys and values", "(m.get(&\"b\".to_string()), m.len())", "(Some(\"y\".to_string()), 2)",
          setup="let m = ShardedMap::new(4);\nm.insert(\"a\".to_string(), \"x\".to_string());\nm.insert(\"b\".to_string(), \"y\".to_string());"),
        T("get_returns_a_copy", "change the map after get", "(before, m.get(&1))", "(Some(10), Some(20))", setup="let m = ShardedMap::new(4);\nm.insert(1u32, 10u32);\nlet before = m.get(&1);\nm.insert(1, 20);"),
        T("remove_then_insert_again", "remove, then insert the same key", "(m.remove(&1), m.insert(1, 5), m.get(&1))", "(Some(1), None, Some(5))", setup="let m = ShardedMap::new(4);\nm.insert(1u32, 1u32);"),
        T("concurrent_disjoint_inserts", "8 threads insert 5000 keys each", "(m.len(), (0..40_000u64).all(|k| m.get(&k) == Some(k)))", "(40_000, true)",
          setup="let m = ShardedMap::new(16);\nstd::thread::scope(|s| {\n    for t in 0..8u64 {\n        let m = &m;\n        s.spawn(move || {\n            for k in t * 5000..(t + 1) * 5000 {\n                m.insert(k, k);\n            }\n        });\n    }\n});"),
        T("concurrent_insert_and_remove", "4 threads insert 4000 keys, remove the odd ones", "(m.len(), (0..16_000u64).all(|k| m.get(&k).is_some() == (k % 2 == 0)))", "(8000, true)",
          setup="let m = ShardedMap::new(8);\nstd::thread::scope(|s| {\n    for t in 0..4u64 {\n        let m = &m;\n        s.spawn(move || {\n            for k in t * 4000..(t + 1) * 4000 {\n                m.insert(k, k);\n            }\n            for k in (t * 4000..(t + 1) * 4000).filter(|k| k % 2 == 1) {\n                m.remove(&k);\n            }\n        });\n    }\n});"),
        T("readers_see_a_value_or_nothing", "readers poll while a writer inserts", "ok", "true",
          setup="let m = ShardedMap::new(4);\nlet mut ok = true;\nstd::thread::scope(|s| {\n    s.spawn(|| {\n        for k in 0..5000u64 {\n            m.insert(k, k + 1);\n        }\n    });\n    for k in 0..5000u64 {\n        let v = m.get(&k);\n        ok &= v.is_none() || v == Some(k + 1);\n    }\n});"),
        """
        #[test]
        fn the_map_can_be_shared() {
            fn assert_sync<T: Sync + Send>() {}
            assert_sync::<ShardedMap<u64, String>>();
        }
        """,
        """
        #[test]
        fn two_readers_of_one_shard_run_at_the_same_time() {
            use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
            use std::sync::Arc;
            use std::time::{Duration, Instant};
            // A value whose clone waits (up to 300 ms) for another clone to be running, and records the most it saw at once.
            struct Meet {
                active: Arc<AtomicUsize>,
                most: Arc<AtomicUsize>,
            }
            impl Clone for Meet {
                fn clone(&self) -> Meet {
                    let now = self.active.fetch_add(1, SeqCst) + 1;
                    self.most.fetch_max(now, SeqCst);
                    let start = Instant::now();
                    while self.active.load(SeqCst) < 2 && start.elapsed() < Duration::from_millis(300) {
                        std::hint::spin_loop();
                    }
                    self.most.fetch_max(self.active.load(SeqCst), SeqCst);
                    self.active.fetch_sub(1, SeqCst);
                    Meet { active: self.active.clone(), most: self.most.clone() }
                }
            }
            let (active, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let m = ShardedMap::new(1);
            m.insert(1u32, Meet { active: active.clone(), most: most.clone() });
            std::thread::scope(|s| {
                for _ in 0..2 {
                    s.spawn(|| m.get(&1).is_some());
                }
            });
            check!("two get calls on one shard, each clone waits for the other", most.load(SeqCst), 2);
        }
        """,
        MAP_RANDOM,
    ],
    hints=[("approach", "A hash decides the shard, and each shard is a small map behind its own lock. Threads touching different shards never wait for each other."),
           ("rust", "`std::hash::RandomState::hash_one(&key)` gives a `u64` for any `Hash` key. `Vec<RwLock<HashMap<K, V>>>` indexed by `hash % shards.len()`. Reads take `read()` and writes take `write()`."),
           ("edge case", "Use the same shard function in every method: `insert` and `get` that disagree lose entries. `RandomState` must be created once, in `new`, not per call. `shards.max(1)` for `new(0)`.")],
    notes=("""A single lock makes the map as fast as one thread, plus the cost of waiting. Splitting the keys over N locks lets N operations on different shards run at once, and a `RwLock` lets any number of readers share a shard. With 16 shards and mostly reads, four threads rarely meet.

The shard function has to be stable: the same key always maps to the same shard for the life of the map. `RandomState` is created once and kept in the map. `dashmap` works this way, with its shard count tied to the number of cores, and `hashbrown`-based concurrent maps follow the same idea.""", "O(1) expected per operation", "O(n + shards)"),
    follow_up="`len` takes every read lock in turn. What does it return while writers run, and what would you change if `len` were called on every request?",
    source="dashmap, Java's ConcurrentHashMap (lock striping), Linux hashed locks",
    related=["C1", "S4"],
    perf=dict(release=True),
    wrong=dict(
        one_lock_underneath=map_solution(n_expr="1"),
        len_reads_one_shard=map_solution(len_body="self.shards[0].read().unwrap().len()"),
        get_takes_the_write_lock=map_solution(get_lock="write"),
        shard_by_a_different_hash_on_get=map_solution().replace("self.shard(key).read().unwrap().get(key).cloned()", "self.shards[(self.hasher.hash_one(key) as usize + 1) % self.shards.len()].read().unwrap().get(key).cloned()"),
    ),
))


# ---------------------------------------------------------------- waiting: lost wake-ups

QUEUE_HEAD = """
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
"""


def queue_source(pop_notify="self.not_full.notify_one();", close_notify="self.not_empty.notify_all();\n        self.not_full.notify_all();"):
    return QUEUE_HEAD + """
struct State<T> {
    items: VecDeque<T>,
    closed: bool,
}

/// A bounded queue between producer and consumer threads.
pub struct Queue<T> {
    cap: usize,
    state: Mutex<State<T>>,
    not_empty: Condvar,
    not_full: Condvar,
}

impl<T> Queue<T> {
    pub fn new(cap: usize) -> Queue<T> {
        Queue { cap: cap.max(1), state: Mutex::new(State { items: VecDeque::new(), closed: false }), not_empty: Condvar::new(), not_full: Condvar::new() }
    }

    /// Waits for room, then adds `x`. Returns `Err(x)` if the queue is closed (before or while waiting).
    pub fn push(&self, x: T) -> Result<(), T> {
        let mut st = self.state.lock().unwrap();
        while st.items.len() == self.cap && !st.closed {
            st = self.not_full.wait(st).unwrap();
        }
        if st.closed {
            return Err(x);
        }
        st.items.push_back(x);
        self.not_empty.notify_one();
        Ok(())
    }

    /// Waits for an item. Returns `None` once the queue is closed and empty.
    pub fn pop(&self) -> Option<T> {
        let mut st = self.state.lock().unwrap();
        while st.items.is_empty() && !st.closed {
            st = self.not_empty.wait(st).unwrap();
        }
        let x = st.items.pop_front();
        """ + pop_notify + """
        x
    }

    /// No more pushes succeed. Items already in the queue can still be popped.
    pub fn close(&self) {
        self.state.lock().unwrap().closed = true;
        """ + close_notify + """
    }
}
"""


QUEUE_STARTER = queue_source(pop_notify="", close_notify="self.not_empty.notify_one();")
QUEUE_SOLUTION = queue_source()
QUEUE_TEST_HEAD = """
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
"""

QUEUE_RANDOM = """
#[test]
fn random_producers_and_consumers_move_every_item_once() {
    let mut rng = anneal_prelude::Rng::new(8404);
    for _ in 0..12 {
        let (cap, producers, consumers, per) = (rng.int(1, 5) as usize, rng.int(1, 4) as usize, rng.int(1, 4) as usize, rng.int(0, 300) as u64);
        let total = within("random queue run", move || {
            let q = Arc::new(Queue::new(cap));
            let ps: Vec<_> = (0..producers).map(|p| { let q = q.clone(); std::thread::spawn(move || (0..per).for_each(|i| { q.push(p as u64 * 1000 + i).unwrap(); })) }).collect();
            let cs: Vec<_> = (0..consumers).map(|_| { let q = q.clone(); std::thread::spawn(move || { let mut sum = 0u64; let mut n = 0u64; while let Some(x) = q.pop() { sum += x; n += 1; } (sum, n) }) }).collect();
            for p in ps { p.join().unwrap(); }
            q.close();
            cs.into_iter().map(|c| c.join().unwrap()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
        });
        let want: u64 = (0..producers as u64).map(|p| (0..per).map(|i| p * 1000 + i).sum::<u64>()).sum();
        check!(format!("capacity {cap}, {producers} producers, {consumers} consumers, {per} items each"), total, (want, producers as u64 * per));
    }
}
"""

P2 = []
P2.append(dict(
    slug="fix-lost-wakeups", title="Fix: a queue that sometimes hangs", mode="fix", level="medium", stage="waiting",
    tags=["Condvar", "lost wake-up", "notify_one", "notify_all", "bounded queue", "deadlock"],
    teaches=["Every state change that can let a waiting thread proceed needs a notify: popping frees room, so it must wake a blocked producer.",
             "`notify_one` wakes one waiter. A change that every waiter must see, such as `close`, needs `notify_all`.",
             "A hang is not a wrong answer, so tests must wait with a timeout to turn it into a failure."],
    statement="""
        `Queue` is a bounded queue between producer and consumer threads. `push` waits for room, `pop` waits for an
        item, and `close` ends it: pushes fail, and pops return `None` once the queue is empty.

        The code compiles and the happy path works, but under load some threads sleep forever. Find the two places that
        fail to wake a waiting thread and fix them.

        Each test runs under a three-second limit and fails with a message if a thread is still waiting.
    """,
    examples=[("cap 1: push(1), a second push blocks, pop() == Some(1)", "the second push completes"), ("4 threads blocked in pop, then close()", "all four return None")],
    constraints=["std only", "keep one Mutex and two Condvars", "the queue is closed at most once"],
    starter=QUEUE_STARTER,
    solution=QUEUE_SOLUTION,
    rules=dict(lines=6),
    visible=[
        QUEUE_TEST_HEAD,
        T("push_then_pop", "push 1, 2, 3 then pop three", "got", "vec![Some(1), Some(2), Some(3)]", setup="let q = Queue::new(4);\nfor i in 1..=3 {\n    q.push(i).unwrap();\n}\nlet got: Vec<_> = (0..3).map(|_| q.pop()).collect();"),
        T("closed_and_empty_returns_none", "close an empty queue, pop", "q.pop()", "None", setup="let q: Queue<u32> = Queue::new(2);\nq.close();"),
        T("items_survive_close", "push 7, close, pop twice", "(q.pop(), q.pop())", "(Some(7), None)", setup="let q = Queue::new(2);\nq.push(7).unwrap();\nq.close();"),
        T("push_after_close_fails", "close, push 5", "q.push(5)", "Err(5)", setup="let q = Queue::new(2);\nq.close();"),
        """
        #[test]
        fn a_pop_wakes_a_blocked_producer() {
            let r = within("producer blocked on a full queue", || {
                let q = Arc::new(Queue::new(1));
                q.push(1).unwrap();
                let producer = { let q = q.clone(); std::thread::spawn(move || q.push(2)) };
                std::thread::sleep(Duration::from_millis(100));
                let first = q.pop();
                producer.join().unwrap().unwrap();
                (first, q.pop())
            });
            check!("cap 1: push 1, a second push blocks, pop frees room", r, (Some(1), Some(2)));
        }
        """,
        """
        #[test]
        fn close_wakes_every_blocked_consumer() {
            let all = within("four consumers blocked on an empty queue", || {
                let q: Arc<Queue<u32>> = Arc::new(Queue::new(2));
                let hs: Vec<_> = (0..4).map(|_| { let q = q.clone(); std::thread::spawn(move || q.pop()) }).collect();
                std::thread::sleep(Duration::from_millis(100));
                q.close();
                hs.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>()
            });
            check!("4 consumers wait, then close()", all, vec![None; 4]);
        }
        """,
    ],
    hidden=[
        QUEUE_TEST_HEAD,
        """
        #[test]
        fn close_wakes_blocked_producers_too() {
            let r = within("producers blocked on a full queue", || {
                let q = Arc::new(Queue::new(1));
                q.push(0).unwrap();
                let hs: Vec<_> = (1..=3).map(|i| { let q = q.clone(); std::thread::spawn(move || q.push(i)) }).collect();
                std::thread::sleep(Duration::from_millis(100));
                q.close();
                hs.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>()
            });
            check!("three pushes wait on a full queue, then close()", r, vec![Err(1), Err(2), Err(3)]);
        }
        """,
        """
        #[test]
        fn a_stream_through_a_capacity_one_queue() {
            let sum = within("1000 items through capacity 1", || {
                let q = Arc::new(Queue::new(1));
                let p = { let q = q.clone(); std::thread::spawn(move || { for i in 0..1000u64 { q.push(i).unwrap(); } q.close(); }) };
                let mut sum = 0;
                while let Some(x) = q.pop() { sum += x; }
                p.join().unwrap();
                sum
            });
            check!("0..1000 through a queue of capacity 1", sum, 499_500);
        }
        """,
        """
        #[test]
        fn two_consumers_share_the_stream() {
            let (n, sum) = within("two consumers", || {
                let q = Arc::new(Queue::new(3));
                let cs: Vec<_> = (0..2).map(|_| { let q = q.clone(); std::thread::spawn(move || { let mut v = Vec::new(); while let Some(x) = q.pop() { v.push(x); } v }) }).collect();
                for i in 0..500u64 { q.push(i).unwrap(); }
                q.close();
                let all: Vec<u64> = cs.into_iter().flat_map(|c| c.join().unwrap()).collect();
                (all.len(), all.iter().sum::<u64>())
            });
            check!("500 items, two consumers", (n, sum), (500, 124_750));
        }
        """,
        T("order_is_fifo", "push 5 items, pop 5", "got", "vec![10, 11, 12, 13, 14]", setup="let q = Queue::new(8);\nfor i in 10..15 {\n    q.push(i).unwrap();\n}\nlet got: Vec<_> = (0..5).map(|_| q.pop().unwrap()).collect();"),
        T("capacity_zero_is_one", "Queue::new(0): push, pop", "(q.push(1), q.pop())", "(Ok(()), Some(1))", setup="let q = Queue::new(0);"),
        T("close_is_idempotent_for_waiters", "close twice, pop", "q.pop()", "None", setup="let q: Queue<u8> = Queue::new(1);\nq.close();\nq.close();"),
        T("non_copy_items", "String items", "(q.pop(), q.pop())", "(Some(\"a\".to_string()), Some(\"b\".to_string()))", setup="let q = Queue::new(2);\nq.push(\"a\".to_string()).unwrap();\nq.push(\"b\".to_string()).unwrap();"),
        QUEUE_RANDOM,
    ],
    hints=[("approach", "List every thread that can be waiting and what lets it go. A producer waits for room: what makes room? A consumer waits for an item or for close: what ends the wait?"),
           ("rust", "`pop` takes an item out, which makes room, so it must call `not_full.notify_one()`. `close` changes a fact that all waiters test, so it must call `notify_all` on both condvars."),
           ("edge case", "`notify_one` is right for push and pop: one item or one slot serves one thread. It is wrong for close. Notifying while holding the lock is fine.")],
    notes=("""A condition variable only wakes threads that are already waiting, and only when someone calls it. Each place that makes a waiter's condition true needs a notify: push makes an item (wake a consumer), pop makes room (wake a producer), close makes both conditions moot (wake everyone). The loop around `wait` re-checks the condition, so extra wake-ups are harmless and missing ones are hangs.

The starter's two bugs are the common pair: a notify that was forgotten, and a `notify_one` where the state change matters to every waiter. Both pass any single-threaded test and most races.""", "O(1) per operation", "O(cap)"),
    follow_up="With `notify_one` in push and many consumers, is a wake-up ever lost? What would change if two condvars were one?",
    source="Java BlockingQueue, crossbeam-channel, parking_lot's Condvar docs",
    related=["C1", "C2"],
    wrong=dict(
        only_the_pop_notify=queue_source(close_notify="self.not_empty.notify_one();"),
        only_the_close_notify=queue_source(pop_notify=""),
        close_wakes_only_consumers=queue_source(close_notify="self.not_empty.notify_all();"),
    ),
))

# ---------------------------------------------------------------- lock-free: SPSC ring

SPSC_HEAD = """
use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::Arc;
"""

SPSC_STARTER = """
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The sending end. Exactly one thread owns it.
pub struct Producer<T> {
    inner: Arc<(usize, Mutex<VecDeque<T>>)>,
}

/// The receiving end. Exactly one thread owns it.
pub struct Consumer<T> {
    inner: Arc<(usize, Mutex<VecDeque<T>>)>,
}

/// A queue holding at most `cap` items, with one sending end and one receiving end.
pub fn channel<T: Send>(cap: usize) -> (Producer<T>, Consumer<T>) {
    assert!(cap > 0, "capacity must be at least 1");
    let inner = Arc::new((cap, Mutex::new(VecDeque::with_capacity(cap))));
    (Producer { inner: inner.clone() }, Consumer { inner })
}

impl<T: Send> Producer<T> {
    /// Adds `x`, or gives it back if the queue is full. Never blocks.
    pub fn push(&mut self, x: T) -> Result<(), T> {
        let mut q = self.inner.1.lock().unwrap();
        if q.len() == self.inner.0 {
            return Err(x);
        }
        q.push_back(x);
        Ok(())
    }
}

impl<T: Send> Consumer<T> {
    /// Takes the oldest item, or `None` if the queue is empty. Never blocks.
    pub fn pop(&mut self) -> Option<T> {
        self.inner.1.lock().unwrap().pop_front()
    }
}
"""


def spsc_solution(full_at="cap", drop_range="head..tail", read_ord="Acquire"):
    return SPSC_HEAD + """
/// A cache line to itself, so the producer's counter and the consumer's do not share one.
#[repr(align(64))]
struct Padded<T>(T);

struct Inner<T> {
    buf: Box<[UnsafeCell<MaybeUninit<T>>]>,
    /// Items taken so far. Written only by the consumer.
    head: Padded<AtomicUsize>,
    /// Items added so far. Written only by the producer.
    tail: Padded<AtomicUsize>,
}

// SAFETY: a slot is written by the producer before it publishes `tail` with Release, and read by the consumer after it
// loads `tail` with Acquire; the producer reuses a slot only after the consumer published `head` the same way.
unsafe impl<T: Send> Sync for Inner<T> {}

impl<T> Drop for Inner<T> {
    fn drop(&mut self) {
        let (head, tail) = (*self.head.0.get_mut(), *self.tail.0.get_mut());
        let cap = self.buf.len();
        for i in """ + drop_range + """ {
            // SAFETY: slots head..tail hold initialised items that nobody has taken.
            unsafe { self.buf[i % cap].get_mut().assume_init_drop() };
        }
    }
}

/// The sending end. Exactly one thread owns it.
pub struct Producer<T> {
    inner: Arc<Inner<T>>,
}

/// The receiving end. Exactly one thread owns it.
pub struct Consumer<T> {
    inner: Arc<Inner<T>>,
}

/// A queue holding at most `cap` items, with one sending end and one receiving end.
pub fn channel<T: Send>(cap: usize) -> (Producer<T>, Consumer<T>) {
    assert!(cap > 0, "capacity must be at least 1");
    let buf = (0..cap).map(|_| UnsafeCell::new(MaybeUninit::uninit())).collect();
    let inner = Arc::new(Inner { buf, head: Padded(AtomicUsize::new(0)), tail: Padded(AtomicUsize::new(0)) });
    (Producer { inner: inner.clone() }, Consumer { inner })
}

impl<T: Send> Producer<T> {
    /// Adds `x`, or gives it back if the queue is full. Never blocks.
    pub fn push(&mut self, x: T) -> Result<(), T> {
        let inner = &*self.inner;
        let cap = inner.buf.len();
        let tail = inner.tail.0.load(Relaxed);
        let head = inner.head.0.load(Acquire);
        if tail - head == """ + full_at + """ {
            return Err(x);
        }
        // SAFETY: the slot at `tail` is free (the consumer has moved past it) and only this thread writes slots.
        unsafe { (*inner.buf[tail % cap].get()).write(x) };
        inner.tail.0.store(tail + 1, Release);
        Ok(())
    }
}

impl<T: Send> Consumer<T> {
    /// Takes the oldest item, or `None` if the queue is empty. Never blocks.
    pub fn pop(&mut self) -> Option<T> {
        let inner = &*self.inner;
        let cap = inner.buf.len();
        let head = inner.head.0.load(Relaxed);
        let tail = inner.tail.0.load(""" + read_ord + """);
        if head == tail {
            return None;
        }
        // SAFETY: the slot at `head` was written before the producer published `tail`, and only this thread takes items.
        let x = unsafe { (*inner.buf[head % cap].get()).assume_init_read() };
        inner.head.0.store(head + 1, Release);
        Some(x)
    }
}
"""


SPSC_SOLUTION = spsc_solution()

SPSC_TEST_HEAD = """
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::collections::VecDeque;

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
"""

SPSC_RANDOM = """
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
                let want = if model.len() == cap { Err(step) } else { model.push_back(step); Ok(()) };
                check!(format!("cap {cap}: {}", log.join(", ")), p.push(step), want);
            } else {
                log.push("pop".to_string());
                check!(format!("cap {cap}: {}", log.join(", ")), c.pop(), model.pop_front());
            }
        }
    }
}
"""

P2.append(dict(
    slug="spsc-ring-buffer", title="A lock-free ring between two threads", mode="write", level="hard", stage="lock-free",
    tags=["SPSC", "ring buffer", "Acquire", "Release", "MaybeUninit", "UnsafeCell", "false sharing"],
    teaches=["With one writer per counter, no compare-and-swap is needed: the producer owns `tail`, the consumer owns `head`, and each only reads the other's.",
             "`Release` on the store that publishes a slot and `Acquire` on the load that sees it are what make the item's bytes visible.",
             "Slots are `MaybeUninit`: only `head..tail` hold values, and `Drop` must drop exactly those.",
             "Padding `head` and `tail` to separate cache lines keeps the two threads from fighting over one."],
    statement="""
        Write a single-producer, single-consumer ring buffer. `channel(cap)` returns a `Producer` and a `Consumer`,
        each owned by one thread. The queue holds at most `cap` items.

        - `push(x)` stores `x` or returns `Err(x)` if the queue is full. It never blocks.
        - `pop()` takes the oldest item or returns `None` if the queue is empty. It never blocks.
        - Items come out in the order they went in. Items still in the queue when both ends are gone are dropped,
          once each.

        The starter is a `Mutex<VecDeque>`. It is correct and the tests time it: moving a million items between two
        threads must be at least 1.5 times faster with your ring.
    """,
    examples=[("channel(2): push(1), push(2), push(3)", "Ok, Ok, Err(3)"), ("then pop(), pop(), pop()", "Some(1), Some(2), None")],
    constraints=["std only", "the ends are Send but not Clone", "T: Send, no other bounds"],
    starter=SPSC_STARTER,
    solution=SPSC_SOLUTION,
    visible=[
        SPSC_TEST_HEAD,
        T("fifo", "push 1, 2, 3 then pop three", "got", "vec![Some(1), Some(2), Some(3), None]", setup="let (mut p, mut c) = channel(4);\nfor i in 1..=3 {\n    p.push(i).unwrap();\n}\nlet got: Vec<_> = (0..4).map(|_| c.pop()).collect();"),
        T("full_gives_the_item_back", "channel(2): three pushes", "(a, b, d)", "(Ok(()), Ok(()), Err(3))", setup="let (mut p, _c) = channel(2);\nlet (a, b, d) = (p.push(1), p.push(2), p.push(3));"),
        T("empty_pops_none", "pop on a new queue", "c.pop()", "None::<u8>", setup="let (_p, mut c) = channel(3);"),
        T("wraps_around", "cap 3, 100 push-pop pairs", "(0..100).all(|i| p.push(i).is_ok() && c.pop() == Some(i))", "true", setup="let (mut p, mut c) = channel(3);"),
        T("capacity_one", "cap 1: push, push, pop, push", "(p.push(1), p.push(2), c.pop(), p.push(3), c.pop())", "(Ok(()), Err(2), Some(1), Ok(()), Some(3))", setup="let (mut p, mut c) = channel(1);"),
        """
        #[test]
        fn a_million_items_between_threads_beat_the_mutex() {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            if cores < 2 {
                println!("skipped: one core");
                return;
            }
            fn mutex_run(n: u64) -> u64 {
                let q = Arc::new(Mutex::new(VecDeque::with_capacity(1024)));
                let prod = { let q = q.clone(); std::thread::spawn(move || { for i in 0..n { loop { let mut g = q.lock().unwrap(); if g.len() < 1024 { g.push_back(i); break; } drop(g); std::hint::spin_loop(); } } }) };
                let mut sum = 0;
                let mut got = 0;
                while got < n { if let Some(x) = q.lock().unwrap().pop_front() { sum += x; got += 1; } else { std::hint::spin_loop(); } }
                prod.join().unwrap();
                sum
            }
            fn ring_run(n: u64) -> u64 {
                let (mut p, mut c) = channel(1024);
                let prod = std::thread::spawn(move || { for i in 0..n { while p.push(i).is_err() { std::hint::spin_loop(); } } });
                let mut sum = 0;
                let mut got = 0;
                while got < n { if let Some(x) = c.pop() { sum += x; got += 1; } else { std::hint::spin_loop(); } }
                prod.join().unwrap();
                sum
            }
            check!("both move the same items", ring_run(1000), mutex_run(1000));
            anneal_prelude::assert_faster("1M items between two threads", 1.5, 5, || mutex_run(1_000_000), || ring_run(1_000_000));
        }
        """,
    ],
    hidden=[
        SPSC_TEST_HEAD,
        T("items_left_in_the_queue_are_dropped_once", "5 pushed, 2 popped and dropped, then both ends dropped", "live.load(SeqCst)", "0",
          setup="let live = Arc::new(AtomicUsize::new(0));\n{\n    let (mut p, mut c) = channel(8);\n    for i in 0..5 {\n        p.push(Live::new(i, &live)).unwrap();\n    }\n    drop(c.pop());\n    drop(c.pop());\n}"),
        T("a_rejected_item_is_not_leaked", "push into a full queue, drop the returned item", "live.load(SeqCst)", "0",
          setup="let live = Arc::new(AtomicUsize::new(0));\n{\n    let (mut p, _c) = channel(1);\n    p.push(Live::new(1, &live)).unwrap();\n    let back = p.push(Live::new(2, &live));\n    assert!(back.is_err());\n}"),
        T("wrapped_items_are_dropped_once", "cap 3 wrapped around, 2 left inside", "live.load(SeqCst)", "0",
          setup="let live = Arc::new(AtomicUsize::new(0));\n{\n    let (mut p, mut c) = channel(3);\n    for i in 0..7 {\n        p.push(Live::new(i, &live)).unwrap();\n        if i >= 1 {\n            drop(c.pop());\n        }\n    }\n}"),
        T("an_empty_queue_drops_nothing", "a new queue dropped", "live.load(SeqCst)", "0", setup="let live = Arc::new(AtomicUsize::new(0));\n{\n    let _q = channel::<Live>(4);\n}"),
        T("items_keep_their_values", "Live values survive the trip", "got", "vec![10, 11, 12]",
          setup="let live = Arc::new(AtomicUsize::new(0));\nlet (mut p, mut c) = channel(4);\nfor i in 10..13 {\n    p.push(Live::new(i, &live)).unwrap();\n}\nlet got: Vec<u32> = (0..3).map(|_| c.pop().unwrap().0).collect();"),
        T("zero_sized_items", "channel::<()>(2)", "(p.push(()), p.push(()), p.push(()), c.pop(), c.pop(), c.pop())", "(Ok(()), Ok(()), Err(()), Some(()), Some(()), None)", setup="let (mut p, mut c) = channel(2);"),
        T("the_ends_move_to_other_threads", "send both ends away and back", "got", "vec![1, 2]",
          setup="let (mut p, mut c) = channel(2);\nstd::thread::spawn(move || {\n    p.push(1).unwrap();\n    p.push(2).unwrap();\n})\n.join()\n.unwrap();\nlet got = std::thread::spawn(move || vec![c.pop().unwrap(), c.pop().unwrap()]).join().unwrap();"),
        """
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
        """,
        SPSC_RANDOM,
    ],
    hints=[("approach", "Two counters that only ever grow: `tail` counts pushes and `head` counts pops. The queue is full when `tail - head == cap`, empty when they are equal, and a slot's index is its count modulo `cap`."),
           ("rust", "`Box<[UnsafeCell<MaybeUninit<T>>]>` for the slots. The producer loads its own `tail` with `Relaxed`, the consumer's `head` with `Acquire`, writes the slot, then stores `tail + 1` with `Release`. The consumer mirrors it. `unsafe impl Sync for Inner<T>`, and `Drop` drops `head..tail`."),
           ("edge case", "`Drop for Inner` runs when the last end goes, and the queue may be wrapped: slot `i % cap` for `i` in `head..tail`. Dropping every slot drops uninitialised memory. Put `head` and `tail` on separate cache lines.")],
    notes=("""A ring with one writer per counter needs no atomic read-modify-write. The producer is the only thread that stores `tail`, the consumer the only one that stores `head`, and each reads the other's counter to know how much room or work there is. The `Release` store of `tail` publishes the item written just before it, and the consumer's `Acquire` load of `tail` makes that write visible. The same pair, in the other direction, hands a freed slot back.

This is the shape of an `io_uring` submission queue and of `crossbeam`'s and `rtrb`'s SPSC queues. The usual refinements are caching the other side's counter to avoid reading its cache line on every call, and rounding the capacity to a power of two so that the modulo is a mask. Miri checks the ordering; a native test cannot see a missing `Acquire` on x86-64.""", "O(1) per operation", "O(cap)"),
    follow_up="Each `push` loads `head`, a line the consumer writes. How would you avoid that load on most calls, and when is the cached value stale?",
    source="io_uring SQ/CQ rings, rtrb, crossbeam's ArrayQueue, Linux kfifo",
    related=["C3", "F2"],
    perf=dict(release=True),
    wrong=dict(
        usable_capacity_is_one_less=spsc_solution(full_at="cap - 1"),
        drops_every_slot=spsc_solution(drop_range="0..cap"),
        forgets_to_drop_the_rest=spsc_solution(drop_range="0..head.min(0)"),
    ),
))

# ---------------------------------------------------------------- lock-free: seqlock

SEQ_STARTER = """
use std::sync::Mutex;

/// A value that one thread updates and many threads read, as a whole, never half-written.
pub struct SeqLock<T: Copy> {
    value: Mutex<T>,
}

impl<T: Copy> SeqLock<T> {
    pub fn new(value: T) -> SeqLock<T> {
        SeqLock { value: Mutex::new(value) }
    }

    /// Replaces the value. At most one thread calls `write` at a time.
    pub fn write(&self, value: T) {
        *self.value.lock().unwrap() = value;
    }

    /// A copy of the value as of some complete `write`. Never blocks a writer for long, never returns a mix of two writes.
    pub fn read(&self) -> T {
        *self.value.lock().unwrap()
    }
}
"""


def seq_solution(open_write="seq.store(s + 1, Relaxed);\n        fence(Release);", odd_check="if s1 & 1 == 1 {\n                std::hint::spin_loop();\n                continue;\n            }", validate="fence(Acquire);\n            let s2 = self.seq.load(Relaxed);\n            if s1 == s2 {\n                return v;\n            }"):
    return """
use std::cell::UnsafeCell;
use std::sync::atomic::{fence, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

/// A value that one thread updates and many threads read, as a whole, never half-written.
pub struct SeqLock<T: Copy> {
    /// Even: stable. Odd: a write is in progress. Goes up by two per write.
    seq: AtomicUsize,
    data: UnsafeCell<T>,
}

// SAFETY: readers copy the data with a volatile read and use the copy only if the sequence number did not move, so a copy
// taken during a write is thrown away. Writes are one at a time by contract.
unsafe impl<T: Copy + Send> Sync for SeqLock<T> {}

impl<T: Copy> SeqLock<T> {
    pub fn new(value: T) -> SeqLock<T> {
        SeqLock { seq: AtomicUsize::new(0), data: UnsafeCell::new(value) }
    }

    /// Replaces the value. At most one thread calls `write` at a time.
    pub fn write(&self, value: T) {
        let seq = &self.seq;
        let s = seq.load(Relaxed);
        """ + open_write + """
        // SAFETY: one writer at a time, so nobody else writes; readers may read concurrently and will discard what they see.
        unsafe { self.data.get().write_volatile(value) };
        seq.store(s + 2, Release);
    }

    /// A copy of the value as of some complete `write`. Never blocks a writer for long, never returns a mix of two writes.
    pub fn read(&self) -> T {
        loop {
            let s1 = self.seq.load(Acquire);
            """ + odd_check + """
            // SAFETY: the copy may be torn by a concurrent write; it is returned only if the sequence number shows none.
            let v = unsafe { self.data.get().read_volatile() };
            """ + validate + """
        }
    }
}
"""


SEQ_SOLUTION = seq_solution()

SEQ_TEST_HEAD = """
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

type Block = [u64; 8];

/// What the starter does: a mutex around the value.
#[allow(dead_code)]
struct Locked(Mutex<Block>);

/// Runs a writer that stores `[i; 8]` for i = 1, 2, ... until the readers finish, and `readers` threads that each call
/// `read` `n` times. Returns how many reads were torn (not all eight words equal) or went backwards.
#[allow(dead_code)]
fn hammer<R: Fn() -> Block + Sync>(write: impl Fn(Block) + Sync, read: R, readers: usize, n: usize, gap: usize) -> usize {
    let stop = AtomicBool::new(false);
    let bad = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut i = 1u64;
            while !stop.load(Relaxed) {
                write([i; 8]);
                i += 1;
                for _ in 0..gap {
                    std::hint::spin_loop();
                }
            }
        });
        let hs: Vec<_> = (0..readers)
            .map(|_| {
                s.spawn(|| {
                    let mut last = 0;
                    for _ in 0..n {
                        let v = read();
                        if v.iter().any(|&x| x != v[0]) || v[0] < last {
                            bad.fetch_add(1, Relaxed);
                        }
                        last = v[0];
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        stop.store(true, Relaxed);
    });
    bad.load(Relaxed)
}
"""

SEQ_RANDOM = """
#[test]
fn random_writes_read_back_the_last_one() {
    let mut rng = anneal_prelude::Rng::new(8606);
    for _ in 0..100 {
        let lock = SeqLock::new((0u32, 0u64));
        let mut last = (0, 0);
        for _ in 0..rng.int(0, 20) {
            last = (rng.int(0, 1000) as u32, rng.int(0, 1_000_000) as u64);
            lock.write(last);
            check!(format!("after write {last:?}"), lock.read(), last);
        }
    }
}
"""

P2.append(dict(
    slug="seqlock", title="A seqlock for a value that is read far more than written", mode="write", level="hard", stage="lock-free",
    tags=["seqlock", "sequence counter", "fence", "read_volatile", "Acquire", "Release", "torn read"],
    teaches=["A seqlock lets readers run without writing anything: the writer makes a counter odd, writes, makes it even; a reader keeps its copy only if the counter was even and unchanged.",
             "A reader may copy while a write is happening, so it uses `read_volatile` and throws the copy away if the counter moved.",
             "The orderings matter: the writer's first counter store must be ordered before the data write, and the reader must re-read the counter after the copy. Fences do both.",
             "Readers never block a writer, which is why kernels use seqlocks for the clock."],
    statement="""
        A `SeqLock<T>` holds a value that one thread updates and many threads read. The starter uses a `Mutex`: every
        read takes the lock, so readers wait for each other and for the writer.

        Make readers lock-free. `write(v)` is called by one thread at a time; `read()` may be called by any number of
        threads at the same moment as a write, and must return a value from one complete `write`, never a mix of two
        (a torn read).

        - Keep a sequence number. Even means stable, odd means a write is in progress.
        - `write`: make the number odd, write the data, make the number even.
        - `read`: read the number, copy the data, read the number again. Use the copy only if both readings are the
          same even number. Otherwise try again.

        The tests write `[i; 8]` while three threads read, and every read must have all eight words equal and never go
        backwards. They also time three readers against the starter's mutex, with the writer pausing briefly between writes, and need 2 times.
    """,
    examples=[("write([5; 8]); read()", "[5; 8]"), ("a write that stores [i; 8] during a read", "the read sees all i, or all i - 1, never a mix")],
    constraints=["std only", "T: Copy", "one writer at a time; any number of readers"],
    starter=SEQ_STARTER,
    solution=SEQ_SOLUTION,
    visible=[
        SEQ_TEST_HEAD,
        T("starts_with_the_initial_value", "SeqLock::new([3; 8]).read()", "SeqLock::new([3u64; 8]).read()", "[3; 8]"),
        T("write_then_read", "write [9; 8], read", "l.read()", "[9; 8]", setup="let l = SeqLock::new([0u64; 8]);\nl.write([9; 8]);"),
        T("the_last_write_wins", "writes 1, 2, 3", "l.read()", "[3; 8]", setup="let l = SeqLock::new([0u64; 8]);\nfor i in 1..=3 {\n    l.write([i; 8]);\n}"),
        T("other_types_work", "a (u8, f32) pair", "l.read()", "(7, 1.5)", setup="let l = SeqLock::new((0u8, 0.0f32));\nl.write((7, 1.5));"),
        T("many_reads_are_stable", "10,000 reads with no writer", "(0..10_000).all(|_| l.read() == [4; 8])", "true", setup="let l = SeqLock::new([4u64; 8]);"),
        """
        #[test]
        fn no_torn_reads_under_a_hot_writer() {
            let l = SeqLock::new([1u64; 8]);
            let bad = hammer(|v| l.write(v), || l.read(), 3, 300_000, 0);
            check!("3 readers x 300k reads against a writer that never stops: torn or backwards reads", bad, 0);
        }
        """,
    ],
    hidden=[
        SEQ_TEST_HEAD,
        T("zero_sized_value", "SeqLock<()>", "l.read()", "()", setup="let l = SeqLock::new(());\nl.write(());"),
        T("a_large_value", "a [u8; 1000] array", "l.read() == [2u8; 1000]", "true", setup="let l = SeqLock::new([0u8; 1000]);\nl.write([2; 1000]);"),
        T("reads_do_not_change_the_value", "read twice", "(l.read(), l.read())", "([6; 8], [6; 8])", setup="let l = SeqLock::new([6u64; 8]);"),
        T("the_lock_is_shareable", "SeqLock<[u64; 8]> is Sync and Send", "ok", "true",
          setup="fn is_sync<T: Sync + Send>() -> bool {\n    true\n}\nlet ok = is_sync::<SeqLock<[u64; 8]>>();"),
        """
        #[test]
        fn readers_see_every_write_in_order() {
            let l = SeqLock::new([0u64; 8]);
            let bad = hammer(|v| l.write(v), || l.read(), 1, 500_000, 0);
            check!("one reader, 500k reads: torn or backwards reads", bad, 0);
        }
        """,
        """
        #[test]
        fn many_readers_no_torn_reads() {
            let l = SeqLock::new([0u64; 8]);
            let bad = hammer(|v| l.write(v), || l.read(), 6, 150_000, 0);
            check!("6 readers x 150k reads: torn or backwards reads", bad, 0);
        }
        """,
        """
        #[test]
        fn the_value_is_final_after_the_writer_stops() {
            let l = SeqLock::new([0u64; 8]);
            std::thread::scope(|s| {
                s.spawn(|| {
                    for i in 1..=100_000u64 {
                        l.write([i; 8]);
                    }
                });
            });
            check!("after 100k writes", l.read(), [100_000u64; 8]);
        }
        """,
        SEQ_RANDOM,
        """
        #[test]
        fn three_readers_beat_a_mutex() {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            if cores < 4 {
                println!("skipped: fewer than four cores");
                return;
            }
            let locked = Locked(Mutex::new([1; 8]));
            let yours = SeqLock::new([1u64; 8]);
            anneal_prelude::assert_faster(
                "3 readers x 400k reads against a writer",
                2.0,
                5,
                || hammer(|v| *locked.0.lock().unwrap() = v, || *locked.0.lock().unwrap(), 3, 400_000, 300),
                || hammer(|v| yours.write(v), || yours.read(), 3, 400_000, 300),
            );
        }
        """,
    ],
    hints=[("approach", "A reader writes nothing, so readers do not slow each other down. Only the writer changes the counter. A reader that sees the same even number before and after its copy knows no write overlapped the copy."),
           ("rust", "`AtomicUsize` for the counter and `UnsafeCell<T>` for the data. The data is copied with `read_volatile` and written with `write_volatile`. A `fence(Release)` after the odd store and a `fence(Acquire)` before the second counter read order the data accesses against the counter. `unsafe impl Sync`."),
           ("edge case", "If the reader skips the odd check it can accept a copy taken during a write that started before its first read. If the writer sets the counter only once, a reader cannot tell a write is in progress. Both give torn reads, but only under a hot writer.")],
    notes=("""A seqlock turns a lock into a version check. The writer bumps the counter to odd, writes, bumps it to even. A reader samples the counter, copies the data, samples again: if the two samples are equal and even, no write overlapped the copy. Readers never write shared memory, so a thousand of them cost the writer nothing and each other nothing. The price is that a reader may retry, and that the protected value must be plain `Copy` data: the copy can be torn, so it cannot contain anything a torn read could make dangerous (a pointer, a length).

The Linux kernel uses seqlocks for the system time. The ordering is the part that is hard to see from a test on x86-64, where every load is already Acquire; Miri (or a run on an Arm machine) checks that the fences are enough.""", "O(1) per operation, plus retries", "O(size_of T)"),
    follow_up="A writer is descheduled halfway through a write. What do readers do, and why is that a reason not to use a seqlock where the writer may be preempted?",
    source="Linux seqlock_t and the kernel's clock, Hans Boehm, 'Can seqlocks get along with programming language memory models?'",
    related=["C3", "F6"],
    perf=dict(release=True),
    wrong=dict(
        no_validation=seq_solution(validate="return v;"),
        ignores_the_odd_number=seq_solution(odd_check=""),
        writer_never_goes_odd=seq_solution(open_write=""),
    ),
))

# ---------------------------------------------------------------- lock-free: a latency histogram

HIST_COMMON = """
/// Buckets: values below 64 each have their own; above that, 32 buckets per power of two. A value is at most
/// 1/32 below the top of its bucket.
pub const BUCKETS: usize = 64 + 58 * 32;

/// The bucket a value falls in.
pub fn bucket_of(v: u64) -> usize {
    if v < 64 {
        v as usize
    } else {
        let e = 63 - v.leading_zeros() as usize;
        let sub = (v >> (e - 5)) as usize - 32;
        64 + (e - 6) * 32 + sub
    }
}

/// The largest value that falls in bucket `idx`.
pub fn upper_bound(idx: usize) -> u64 {
    if idx < 64 {
        idx as u64
    } else {
        let k = idx - 64;
        let (e, sub) = (k / 32 + 6, (k % 32) as u64);
        ((32 + sub) << (e - 5)) + (1u64 << (e - 5)) - 1
    }
}
"""

HIST_STARTER = """
use std::sync::Mutex;
""" + HIST_COMMON + """
/// A latency histogram that many threads record into and one thread reads from time to time.
pub struct Histogram {
    counts: Mutex<Vec<u64>>,
}

impl Histogram {
    pub fn new() -> Histogram {
        Histogram { counts: Mutex::new(vec![0; BUCKETS]) }
    }

    /// Counts one value.
    pub fn record(&self, v: u64) {
        self.counts.lock().unwrap()[bucket_of(v)] += 1;
    }

    /// How many values have been recorded.
    pub fn count(&self) -> u64 {
        self.counts.lock().unwrap().iter().sum()
    }

    /// The upper bound of the bucket holding the value of rank `ceil(q * count)` (at least 1) when the values are
    /// sorted. `q` is clamped to 0..=1. An empty histogram returns 0.
    pub fn quantile(&self, q: f64) -> u64 {
        let counts = self.counts.lock().unwrap();
        let total: u64 = counts.iter().sum();
        if total == 0 {
            return 0;
        }
        let rank = ((q.clamp(0.0, 1.0) * total as f64).ceil() as u64).max(1);
        let mut seen = 0;
        for (i, &c) in counts.iter().enumerate() {
            seen += c;
            if seen >= rank {
                return upper_bound(i);
            }
        }
        upper_bound(BUCKETS - 1)
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}
"""


def hist_solution(record="self.counts[bucket_of(v)].fetch_add(1, Relaxed);", quantile_ret="return upper_bound(i);", rank_expr="((q.clamp(0.0, 1.0) * total as f64).ceil() as u64).max(1)"):
    return """
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
""" + HIST_COMMON + """
/// A latency histogram that many threads record into and one thread reads from time to time.
pub struct Histogram {
    counts: Vec<AtomicU64>,
}

impl Histogram {
    pub fn new() -> Histogram {
        Histogram { counts: (0..BUCKETS).map(|_| AtomicU64::new(0)).collect() }
    }

    /// Counts one value.
    pub fn record(&self, v: u64) {
        """ + record + """
    }

    /// How many values have been recorded.
    pub fn count(&self) -> u64 {
        self.counts.iter().map(|c| c.load(Relaxed)).sum()
    }

    /// The upper bound of the bucket holding the value of rank `ceil(q * count)` (at least 1) when the values are
    /// sorted. `q` is clamped to 0..=1. An empty histogram returns 0.
    pub fn quantile(&self, q: f64) -> u64 {
        let total = self.count();
        if total == 0 {
            return 0;
        }
        let rank = """ + rank_expr + """;
        let mut seen = 0;
        for (i, c) in self.counts.iter().enumerate() {
            seen += c.load(Relaxed);
            if seen >= rank {
                """ + quantile_ret + """
            }
        }
        upper_bound(BUCKETS - 1)
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}
"""


HIST_SOLUTION = hist_solution()

HIST_TEST_HEAD = """
use std::sync::Mutex;

/// What the starter does: one mutex around the counts.
#[allow(dead_code)]
struct Locked(Mutex<Vec<u64>>);

#[allow(dead_code)]
fn next(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// The answer computed the slow way: sort the values and take the bucket top of the one at rank ceil(q * n).
#[allow(dead_code)]
fn reference(values: &[u64], q: f64) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut v = values.to_vec();
    v.sort();
    let rank = ((q.clamp(0.0, 1.0) * v.len() as f64).ceil() as usize).max(1);
    upper_bound(bucket_of(v[rank - 1]))
}
"""

HIST_RANDOM = """
#[test]
fn random_values_give_the_reference_quantiles() {
    let mut rng = anneal_prelude::Rng::new(8707);
    for _ in 0..200 {
        let n = rng.int(0, 200) as usize;
        let scale = *rng.pick(&[10u64, 100, 10_000, 1_000_000, 1 << 40]);
        let values: Vec<u64> = (0..n).map(|_| rng.int(0, scale as i64) as u64).collect();
        let h = Histogram::new();
        values.iter().for_each(|&v| h.record(v));
        for q in [0.0, 0.01, 0.5, 0.9, 0.99, 1.0] {
            check!(format!("{n} values up to {scale}, quantile {q}"), h.quantile(q), reference(&values, q));
        }
    }
}
"""

P2.append(dict(
    slug="atomic-histogram", title="A latency histogram with no lock", mode="write", level="hard", stage="lock-free",
    tags=["histogram", "HdrHistogram", "AtomicU64", "fetch_add", "quantile", "log-linear buckets"],
    teaches=["A histogram is an array of counters, and `fetch_add` on each counter needs no lock: two threads in the same bucket still add up correctly.",
             "A load followed by a store is not an atomic add: two threads can both read 5 and both write 6.",
             "A quantile reads the counters while writers run. It sees some consistent past, not an instant, and that is enough for a metric.",
             "Log-linear buckets keep the relative error at 1/32 over the whole range of a u64, in 1,900 counters."],
    statement="""
        Latency metrics are recorded by every request thread and read by one reporter. The starter keeps the bucket
        counts behind a `Mutex`, so every request waits for the lock.

        `bucket_of` and `upper_bound` are given: values below 64 have a bucket each, and above that there are 32
        buckets per power of two. Write the `Histogram` without a lock:

        - `record(v)` adds one to `v`'s bucket and can be called from any number of threads at once.
        - `count()` is the number of recorded values.
        - `quantile(q)` returns `upper_bound` of the bucket that holds the value of rank `ceil(q * count)` (at
          least 1) in sorted order. `q` is clamped to 0 to 1. With nothing recorded it returns 0.

        The tests record from eight threads and compare against sorting the values, and time four threads against
        the starter's mutex (3 times faster needed).
    """,
    examples=[("record 1, 2, 3, 100; quantile(0.5)", "2"), ("record 1000; quantile(1.0)", "upper_bound(bucket_of(1000)) = 1007")],
    constraints=["std only", "values are any u64", "the reader may run while writers record"],
    starter=HIST_STARTER,
    solution=HIST_SOLUTION,
    visible=[
        HIST_TEST_HEAD,
        T("empty_histogram", "no values", "(h.count(), h.quantile(0.5), h.quantile(1.0))", "(0, 0, 0)", setup="let h = Histogram::new();"),
        T("small_values_are_exact", "record 1, 2, 3, 100: quantile(0.5)", "(h.quantile(0.5), h.quantile(0.25), h.quantile(0.75))", "(2, 1, 3)", setup="let h = Histogram::new();\nfor v in [1, 2, 3, 100] {\n    h.record(v);\n}"),
        T("a_big_value_reads_as_its_bucket_top", "record 1000", "(h.quantile(1.0), h.quantile(0.0))", "(1007, 1007)", setup="let h = Histogram::new();\nh.record(1000);"),
        T("count_counts", "5 records", "h.count()", "5", setup="let h = Histogram::new();\nfor v in [5, 5, 5, 9, 1_000_000] {\n    h.record(v);\n}"),
        T("extremes_do_not_panic", "0 and u64::MAX", "(h.count(), h.quantile(0.0), h.quantile(1.0))", "(2, 0, u64::MAX)", setup="let h = Histogram::new();\nh.record(0);\nh.record(u64::MAX);"),
        """
        #[test]
        fn four_threads_beat_a_mutex_by_three() {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            if cores < 4 {
                println!("skipped: fewer than four cores");
                return;
            }
            let locked = Locked(Mutex::new(vec![0; BUCKETS]));
            let yours = Histogram::new();
            let work = |record: &(dyn Fn(u64) + Sync)| {
                std::thread::scope(|s| {
                    for t in 0..4u64 {
                        s.spawn(move || {
                            let mut x = 0x9E37_79B9_7F4A_7C15u64 ^ t;
                            for _ in 0..500_000 {
                                record(next(&mut x) % 200_000);
                            }
                        });
                    }
                });
            };
            anneal_prelude::assert_faster(
                "4 threads x 500k records",
                3.0,
                5,
                || work(&|v| locked.0.lock().unwrap()[bucket_of(v)] += 1),
                || work(&|v| yours.record(v)),
            );
            check!("every record was counted", yours.count() % 2_000_000, 0);
        }
        """,
    ],
    hidden=[
        HIST_TEST_HEAD,
        T("bucket_tops_are_consistent", "upper_bound(bucket_of(v)) >= v and within 1/32", "ok", "true",
          setup="let ok = [0u64, 1, 63, 64, 65, 127, 128, 1000, 123_456_789, 1 << 40, u64::MAX].iter().all(|&v| {\n    let top = upper_bound(bucket_of(v));\n    top >= v && (top - v) as f64 <= v as f64 / 32.0 + 1.0\n});"),
        T("eight_threads_lose_nothing", "8 threads x 100,000 records of the same value", "(h.count(), h.quantile(0.5))", "(800_000, 1007)",
          setup="let h = Histogram::new();\nstd::thread::scope(|s| {\n    for _ in 0..8 {\n        s.spawn(|| {\n            for _ in 0..100_000 {\n                h.record(1000);\n            }\n        });\n    }\n});"),
        T("eight_threads_in_different_buckets", "thread t records value t * 10, 50,000 times", "(h.count(), (0..8).map(|t| h.quantile((t + 1) as f64 / 8.0)).collect::<Vec<_>>())", "(400_000, vec![0, 10, 20, 30, 40, 50, 60, 71])",
          setup="let h = Histogram::new();\nstd::thread::scope(|s| {\n    for t in 0..8u64 {\n        let h = &h;\n        s.spawn(move || {\n            for _ in 0..50_000 {\n                h.record(t * 10);\n            }\n        });\n    }\n});"),
        T("a_reader_during_writes_sees_a_growing_count", "polls count while 4 threads record", "(ok, h.count())", "(true, 400_000)",
          setup="let h = Histogram::new();\nlet mut ok = true;\nstd::thread::scope(|s| {\n    for _ in 0..4 {\n        s.spawn(|| (0..100_000).for_each(|i| h.record(i)));\n    }\n    let mut last = 0;\n    for _ in 0..200 {\n        let now = h.count();\n        ok &= now >= last && now <= 400_000;\n        last = now;\n    }\n});"),
        T("quantile_above_one_is_the_maximum", "q = 2.0 and q = -1.0", "(h.quantile(2.0), h.quantile(-1.0))", "(30, 10)", setup="let h = Histogram::new();\nfor v in [10, 20, 30] {\n    h.record(v);\n}"),
        T("the_median_of_two_is_the_lower", "record 10 and 20: quantile(0.5)", "h.quantile(0.5)", "10", setup="let h = Histogram::new();\nh.record(10);\nh.record(20);"),
        T("the_histogram_is_shareable", "Histogram is Sync and Send", "ok", "true", setup="fn both<T: Sync + Send>() -> bool {\n    true\n}\nlet ok = both::<Histogram>();"),
        HIST_RANDOM,
    ],
    hints=[("approach", "One `AtomicU64` per bucket. `record` is a single `fetch_add` on the right one; the buckets never need to agree with each other."),
           ("rust", "`Vec<AtomicU64>` built with `(0..BUCKETS).map(|_| AtomicU64::new(0)).collect()`. `Relaxed` is enough: each counter is independent. `quantile` sums with `load(Relaxed)` and walks the buckets in order until the running total reaches the rank."),
           ("edge case", "`counts[i].store(counts[i].load() + 1)` is two operations, and two threads can both read the same number. The rank is `ceil(q * total)`, at least 1, so `quantile(0.0)` is the smallest value's bucket and not zero.")],
    notes=("""This is HdrHistogram's shape: counters in log-linear buckets, so that the error is a fixed fraction of the value at any scale. Recording is one `fetch_add`: a bucket is a counter and counters are independent, so no lock is needed, and two threads hitting the same bucket still add up. Reading is not a snapshot (a record may land while the reader walks the buckets), which a metric tolerates.

The cost that remains is cache-line contention when threads hit the same hot bucket, the problem the sharded counter solves. Production histograms keep a copy per thread and merge on read, or pad the hot buckets.""", "O(1) record, O(buckets) quantile", "O(buckets)"),
    follow_up="Latency values cluster in a few buckets, so threads contend on the same cache lines. What would you do to keep recording cheap, and what would the reader have to do?",
    source="HdrHistogram, hdrhistogram-rust, Prometheus client histograms",
    related=["F6", "F1"],
    perf=dict(release=True),
    wrong=dict(
        load_then_store=hist_solution(record="let c = &self.counts[bucket_of(v)];\n        c.store(c.load(Relaxed) + 1, Relaxed);"),
        quantile_returns_the_bucket_floor=hist_solution(quantile_ret="return if i < 64 { i as u64 } else { upper_bound(i - 1) + 1 };"),
        rank_rounds_down=hist_solution(rank_expr="((q.clamp(0.0, 1.0) * total as f64).floor() as u64).max(1)"),
    ),
))

# ---------------------------------------------------------------- lock-free: read-copy-update

RCU_STARTER = """
use std::sync::{Arc, Mutex};

/// A value that is read often and replaced rarely. Readers hold a snapshot; an update never changes a snapshot that a
/// reader already has.
pub struct Rcu<T> {
    current: Mutex<Arc<T>>,
}

impl<T> Rcu<T> {
    pub fn new(value: T) -> Rcu<T> {
        Rcu { current: Mutex::new(Arc::new(value)) }
    }

    /// The current version. Later updates do not change what this returns.
    pub fn read(&self) -> Arc<T> {
        Arc::clone(&self.current.lock().unwrap())
    }

    /// Replaces the value with `f(&current)`. Updates take turns: `f` sees the result of every update before it, and runs
    /// once. `f` may be slow, and readers must not wait for it, nor for the old version to be freed.
    pub fn update(&self, f: impl FnOnce(&T) -> T) {
        let mut current = self.current.lock().unwrap();
        let next = Arc::new(f(&current));
        *current = next;
    }
}
"""


def rcu_solution(
    turn="let _turn = self.writers.lock().unwrap_or_else(|e| e.into_inner());",
    body="""let old = self.read();
        let next = Arc::new(f(&old));
        // The old version is dropped after the lock is released, so a slow `Drop` never holds readers up.
        let _retired = std::mem::replace(&mut *self.current.lock().unwrap(), next);""",
):
    return """
use std::sync::{Arc, Mutex};

/// A value that is read often and replaced rarely. Readers hold a snapshot; an update never changes a snapshot that a
/// reader already has.
pub struct Rcu<T> {
    /// The published version. Locked only long enough to clone or replace the pointer, never while user code runs.
    current: Mutex<Arc<T>>,
    /// Makes writers take turns. Readers never touch it, so a slow `f` cannot hold them up.
    writers: Mutex<()>,
}

impl<T> Rcu<T> {
    pub fn new(value: T) -> Rcu<T> {
        Rcu { current: Mutex::new(Arc::new(value)), writers: Mutex::new(()) }
    }

    /// The current version. Later updates do not change what this returns.
    pub fn read(&self) -> Arc<T> {
        Arc::clone(&self.current.lock().unwrap())
    }

    /// Replaces the value with `f(&current)`. Updates take turns: `f` sees the result of every update before it, and runs
    /// once. `f` may be slow, and readers must not wait for it, nor for the old version to be freed.
    pub fn update(&self, f: impl FnOnce(&T) -> T) {
        // A panic in an earlier `f` poisons this lock but leaves nothing half-written: the swap below never ran.
        """ + turn + """
        """ + body + """
    }
}
"""


RCU_SOLUTION = rcu_solution()

RCU_TEST_HEAD = """
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Runs `update` on another thread and returns the slowest `read` this thread saw while it ran.
#[allow(dead_code)]
fn slowest_read(read: impl Fn(), update: impl FnOnce() + Send) -> Duration {
    let done = AtomicBool::new(false);
    let mut worst = Duration::ZERO;
    std::thread::scope(|s| {
        s.spawn(|| {
            update();
            done.store(true, SeqCst);
        });
        while !done.load(SeqCst) {
            let t = Instant::now();
            read();
            worst = worst.max(t.elapsed());
        }
    });
    worst
}

/// A value that counts how many of its kind are alive.
#[allow(dead_code)]
struct D {
    id: u32,
    live: Arc<AtomicUsize>,
}

#[allow(dead_code)]
fn counted(live: &Arc<AtomicUsize>, id: u32) -> D {
    live.fetch_add(1, SeqCst);
    D { id, live: live.clone() }
}

impl Drop for D {
    fn drop(&mut self) {
        self.live.fetch_sub(1, SeqCst);
    }
}
"""

RCU_RANDOM = """
#[test]
fn random_updates_and_snapshots_match_a_model() {
    let mut rng = anneal_prelude::Rng::new(6107);
    for _ in 0..300 {
        let r = Rcu::new(vec![0u32]);
        let mut model = vec![0u32];
        let mut saved: Vec<(Arc<Vec<u32>>, Vec<u32>)> = Vec::new();
        let ops = rng.below(40) + 1;
        for _ in 0..ops {
            match rng.below(3) {
                0 => saved.push((r.read(), model.clone())),
                1 => {
                    let x = rng.below(1000) as u32;
                    r.update(|v| {
                        let mut next = v.clone();
                        next.push(x);
                        next
                    });
                    model.push(x);
                }
                _ => {
                    check!(format!("the current value after {:?}", model), (*r.read()).clone(), model.clone());
                }
            }
            for (snapshot, want) in &saved {
                check!(format!("a snapshot taken earlier, model now {:?}", model), (**snapshot).clone(), want.clone());
            }
        }
    }
}
"""

P2.append(dict(
    slug="rcu-cell", title="A cell that readers never wait on", mode="write", level="hard", stage="lock-free",
    tags=["RCU", "read-copy-update", "Arc", "snapshot", "deferred reclamation", "arc-swap"],
    teaches=["Read-copy-update: a reader takes a snapshot and keeps using it; a writer builds a new version beside it and swaps the pointer. Nobody edits a version a reader can see.",
             "The old version is freed when its last reader lets go. `Arc` is the simplest way to know when that is.",
             "Writers need a lock of their own so that each `f` sees the one before it, but readers must never take it.",
             "Do the slow things outside the lock that readers use: the computation of the new value, and the drop of the old one.",
             "A panic in the computation must leave the cell as it was and must not poison later updates."],
    statement="""
        An `Rcu<T>` holds a value that many threads read and a few replace. `read()` returns an `Arc<T>`: a snapshot
        that stays the same however many updates follow. `update(f)` stores `f(&current)` as the next version.

        The starter keeps the whole value behind one `Mutex` and holds it while `f` runs, so a slow update stops every
        reader. Fix it so that:

        - A reader never waits for a running `f`. `f` can take a second.
        - A reader never waits for an old version to be dropped. Dropping a `T` can be slow too.
        - Updates still take turns: `f` sees the result of the update before it, and no update is lost.
        - `f` runs exactly once per update. If it panics, the value stays as it was, and later updates and reads work.
        - A snapshot a reader holds stays valid and unchanged, and its memory is freed when the last holder drops it.

        The tests time the slowest `read` while a slow `f` runs and while a slow `Drop` runs, and need it under 150 ms.
    """,
    examples=[("let old = r.read(); r.update(|v| v + 10)", "*old is unchanged, *r.read() is 10 more"), ("two reads with no update between them", "the same Arc: Arc::ptr_eq is true")],
    constraints=["std only", "no unsafe needed", "T: no bounds beyond what the starter has", "f is FnOnce and may panic"],
    starter=RCU_STARTER,
    solution=RCU_SOLUTION,
    visible=[
        RCU_TEST_HEAD,
        T("reads_the_initial_value", "Rcu::new(5).read()", "*Rcu::new(5).read()", "5"),
        T("update_replaces_the_value", "update(|v| v + 1) on 1", "*r.read()", "2", setup="let r = Rcu::new(1);\nr.update(|v| v + 1);"),
        T("a_snapshot_is_not_changed_by_an_update", "snapshot of 1, then update(|v| v + 10)", "(*old, *r.read())", "(1, 11)", setup="let r = Rcu::new(1);\nlet old = r.read();\nr.update(|v| v + 10);"),
        T("reads_without_an_update_share_one_allocation", "two reads in a row", "Arc::ptr_eq(&r.read(), &r.read())", "true", setup="let r = Rcu::new(String::from(\"x\"));"),
        T("each_update_sees_the_one_before", "append 'a', 'b', 'c'", "r.read().as_str().to_string()", "\"abc\".to_string()",
          setup="let r = Rcu::new(String::new());\nfor c in ['a', 'b', 'c'] {\n    r.update(|s| format!(\"{s}{c}\"));\n}"),
        T("a_vector_grows_and_old_snapshots_keep_their_length", "snapshot of [], push 1, push 2", "(old.len(), mid.len(), r.read().len())", "(0, 1, 2)",
          setup="let r = Rcu::new(Vec::<u32>::new());\nlet old = r.read();\nr.update(|v| [v.as_slice(), &[1]].concat());\nlet mid = r.read();\nr.update(|v| [v.as_slice(), &[2]].concat());"),
        """
        #[test]
        fn a_reader_does_not_wait_for_a_slow_update() {
            let r = Rcu::new(1u32);
            let worst = slowest_read(
                || {
                    assert!(*r.read() >= 1);
                },
                || r.update(|v| {
                    std::thread::sleep(Duration::from_millis(300));
                    v + 1
                }),
            );
            check!("slowest read during a 300 ms update was under 150 ms", worst < Duration::from_millis(150), true);
            check!("the update still landed", *r.read(), 2);
        }
        """,
    ],
    hidden=[
        RCU_TEST_HEAD,
        T("a_unit_value", "Rcu<()>", "*r.read()", "()", setup="let r = Rcu::new(());\nr.update(|_| ());"),
        T("f_runs_once_per_update", "10 updates, count the calls to f", "calls", "10",
          setup="let r = Rcu::new(0u32);\nlet mut calls = 0;\nfor _ in 0..10 {\n    r.update(|v| {\n        calls += 1;\n        v + 1\n    });\n}"),
        T("f_may_return_a_value_built_from_a_borrow", "update(|s| s.to_uppercase())", "r.read().as_str().to_string()", "\"HELLO\".to_string()", setup="let r = Rcu::new(String::from(\"hello\"));\nr.update(|s| s.to_uppercase());"),
        T("the_cell_is_shareable", "Rcu<u64> is Sync and Send", "ok", "true", setup="fn both<T: Sync + Send>() -> bool {\n    true\n}\nlet ok = both::<Rcu<u64>>();"),
        """
        #[test]
        fn an_old_version_lives_until_its_last_reader_lets_go() {
            let live = Arc::new(AtomicUsize::new(0));
            let r = Rcu::new(counted(&live, 0));
            check!("one version alive", live.load(SeqCst), 1);
            let held = r.read();
            r.update(|d| counted(&live, d.id + 1));
            check!("a reader still holds version 0, version 1 is current", live.load(SeqCst), 2);
            check!("the held snapshot is still version 0", held.id, 0);
            check!("the current version is 1", r.read().id, 1);
            drop(held);
            check!("the last reader of version 0 is gone", live.load(SeqCst), 1);
            drop(r);
            check!("the cell is dropped", live.load(SeqCst), 0);
        }
        """,
        """
        #[test]
        fn a_panicking_update_changes_nothing_and_blocks_nobody() {
            let r = Rcu::new(5i32);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.update(|_| -> i32 { panic!("boom") })));
            check!("the panic reaches the caller, the value is as it was", (result.is_err(), *r.read()), (true, 5));
            r.update(|v| v + 1);
            check!("a later update works", *r.read(), 6);
            std::thread::scope(|s| {
                s.spawn(|| r.update(|v| v + 1));
            });
            check!("and one from another thread", *r.read(), 7);
        }
        """,
        """
        #[test]
        fn concurrent_updates_lose_nothing() {
            let r = Rcu::new(0u64);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        for _ in 0..3_000 {
                            r.update(|v| {
                                std::thread::yield_now();
                                v + 1
                            });
                        }
                    });
                }
            });
            check!("8 threads x 3,000 increments", *r.read(), 24_000);
        }
        """,
        """
        #[test]
        fn readers_see_whole_versions_in_order() {
            // Version n is a vector of n copies of n, so a torn or reused version is easy to spot.
            let r = Rcu::new(Vec::<u64>::new());
            let stop = AtomicBool::new(false);
            let bad = AtomicUsize::new(0);
            std::thread::scope(|s| {
                let readers: Vec<_> = (0..3)
                    .map(|_| {
                        s.spawn(|| {
                            let mut last = 0;
                            while !stop.load(SeqCst) {
                                let v = r.read();
                                let n = v.len() as u64;
                                if n < last || v.iter().any(|&x| x != n) {
                                    bad.fetch_add(1, SeqCst);
                                }
                                last = n;
                            }
                        })
                    })
                    .collect();
                std::thread::scope(|w| {
                    for _ in 0..2 {
                        w.spawn(|| {
                            for _ in 0..1_000 {
                                r.update(|v| vec![v.len() as u64 + 1; v.len() + 1]);
                            }
                        });
                    }
                });
                stop.store(true, SeqCst);
                for h in readers {
                    h.join().unwrap();
                }
            });
            check!("reads that were torn, reused or went backwards", bad.load(SeqCst), 0);
            check!("versions after 2 x 1,000 updates", r.read().len(), 2_000);
        }
        """,
        """
        #[test]
        fn a_reader_does_not_wait_for_a_slow_drop() {
            // Version 0 sleeps in its destructor. The update that replaces it must not keep readers waiting for that.
            struct Slow(u32);
            impl Drop for Slow {
                fn drop(&mut self) {
                    if self.0 == 0 {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            }
            let r = Rcu::new(Slow(0));
            let worst = slowest_read(
                || {
                    std::hint::black_box(r.read().0);
                },
                || r.update(|_| Slow(1)),
            );
            check!("slowest read while version 0 was being dropped was under 150 ms", worst < Duration::from_millis(150), true);
            check!("the new version is current", r.read().0, 1);
        }
        """,
        """
        #[test]
        fn many_readers_during_a_slow_update() {
            let r = Rcu::new(0u32);
            let worst = std::sync::Mutex::new(Duration::ZERO);
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| {
                        let start = Instant::now();
                        let mut slowest = Duration::ZERO;
                        while start.elapsed() < Duration::from_millis(400) {
                            let t = Instant::now();
                            std::hint::black_box(*r.read());
                            slowest = slowest.max(t.elapsed());
                        }
                        let mut w = worst.lock().unwrap();
                        *w = (*w).max(slowest);
                    });
                }
                std::thread::sleep(Duration::from_millis(50));
                r.update(|v| {
                    std::thread::sleep(Duration::from_millis(250));
                    v + 1
                });
            });
            check!("slowest read among 3 readers during a 250 ms update was under 150 ms", *worst.lock().unwrap() < Duration::from_millis(150), true);
        }
        """,
        RCU_RANDOM,
    ],
    hints=[("approach", "Readers need only the pointer to the current version, so keep that behind a lock held for a pointer copy and nothing else. The slow part, running `f`, happens before that lock is taken."),
           ("rust", "A second `Mutex<()>` makes writers take turns. In `update`: lock it, `read()` the current version, build `Arc::new(f(&old))`, then swap with `std::mem::replace(&mut *self.current.lock().unwrap(), next)`. Bind the returned old `Arc` to a variable so it is dropped after the lock guard is gone."),
           ("edge case", "`*guard = next` drops the old `Arc` while the guard is still alive; if that was the last reference, `T`'s `Drop` runs under the readers' lock. A panic inside `f` poisons the writers' lock, so take it with `unwrap_or_else(|e| e.into_inner())`: the poison carries no broken state.")],
    notes=("""Read-copy-update is the pattern behind the kernel's routing tables and every config that is read on each request and replaced once an hour. Readers take a snapshot and use it for as long as they like; a writer never edits what a reader can see. It builds a new version beside the old one and swaps the pointer, and the old version is freed once the last reader has let go.

The kernel needs a grace period to learn when that is. Here `Arc`'s reference count says so, and the same count keeps a snapshot alive in a reader that is descheduled for a second. Two things are easy to get wrong. Running `f` under the lock readers use makes a slow update a full outage. Dropping the old version under that lock does the same with a slow destructor.

The pointer swap is still a short lock here. `arc-swap` replaces it with an atomic pointer and a way of knowing which readers are mid-clone, so that readers never take a lock at all; that part is what makes real RCU hard, and what hazard pointers and epochs solve.""", "O(1) read, O(f) update", "O(live versions)"),
    follow_up="The pointer swap still takes a short lock on every read. What would you need to know about a reader that is halfway through cloning the `Arc` to make that lock-free, and how do hazard pointers or epochs answer it?",
    source="Linux RCU (McKenney), arc-swap, crossbeam-epoch, Go's atomic.Pointer config reload pattern",
    related=["F6", "C3"],
    wrong=dict(
        holds_the_lock_while_computing=rcu_solution(body="""let mut current = self.current.lock().unwrap();
        let next = Arc::new(f(&current));
        *current = next;"""),
        reads_before_its_turn=rcu_solution(
            turn="let old = self.read();\n        let _turn = self.writers.lock().unwrap_or_else(|e| e.into_inner());",
            body="""let next = Arc::new(f(&old));
        let _retired = std::mem::replace(&mut *self.current.lock().unwrap(), next);"""),
        drops_the_old_value_under_the_lock=rcu_solution(body="""let old = self.read();
        let next = Arc::new(f(&old));
        drop(old);
        *self.current.lock().unwrap() = next;"""),
        a_panic_poisons_the_writers=rcu_solution(turn="let _turn = self.writers.lock().unwrap();"),
    ),
))

STAGES = [
    ("contention", "Contention", "medium"),
    ("waiting", "Waiting", "medium"),
    ("lock-free", "Lock-free", "hard"),
]

P.extend(P2)

for p in P:
    if p.get("mode", "write") == "write":
        p.pop("rules", None)

if __name__ == "__main__":
    n = write_track("f6-concurrency-performance", "F6", "Concurrency performance", "F", "sde3", 6,
                    "Why more threads can be slower, and what to do about it: sharded counters, cache-line padding and sharded locks, each graded by layout and by timing against the naive version.",
                    STAGES, P)
    print("F6", n)
