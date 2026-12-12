from author import T, allow, write_track

P = []

# Section F grading (CURRICULUM §6.1): size, then allocation counters, then relative timing. The assembly checks need the
# nightly toolchain the runner pins. The first three problems do not use it; the two in the Read stage do (`[perf] asm`).

# ---------------------------------------------------------------- measure (easy)

BENCH_HEAD = """
use std::time::Instant;
"""

BENCH_STARTER = BENCH_HEAD + """
/// Runs `f` exactly `iters` times and returns the average time of one call, in nanoseconds.
/// With `iters == 0` it returns 0.0 and never calls `f`.
pub fn ns_per_call<R>(iters: u32, mut f: impl FnMut() -> R) -> f64 {
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    start.elapsed().as_nanos() as f64 / iters as f64
}
"""

BENCH_SOLUTION = BENCH_HEAD + """
/// Runs `f` exactly `iters` times and returns the average time of one call, in nanoseconds.
/// With `iters == 0` it returns 0.0 and never calls `f`.
pub fn ns_per_call<R>(iters: u32, mut f: impl FnMut() -> R) -> f64 {
    if iters == 0 {
        return 0.0;
    }
    let start = Instant::now();
    for _ in 0..iters {
        std::hint::black_box(f());
    }
    start.elapsed().as_nanos() as f64 / iters as f64
}
"""

# The wrong ones differ from the solution in one line each.
BENCH_NO_BLACK_BOX = BENCH_SOLUTION.replace("std::hint::black_box(f());", "f();")
BENCH_TOTAL = BENCH_SOLUTION.replace("start.elapsed().as_nanos() as f64 / iters as f64", "start.elapsed().as_nanos() as f64")
BENCH_WARM_UP = BENCH_SOLUTION.replace("    let start = Instant::now();", "    std::hint::black_box(f());\n    let start = Instant::now();")

BENCH_TEST_HELPERS = """
use std::time::{Duration, Instant};

/// A loop that depends on its own previous result, so the compiler can neither hoist it nor fold it.
#[allow(dead_code)]
fn spin(mut s: u64, rounds: u32) -> u64 {
    for _ in 0..rounds {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
    }
    s
}

/// What a correct measurement of `spin` should read: the same loop timed by hand, result kept alive with `black_box`.
/// Best of three, so one slow patch on the machine does not decide a test.
#[allow(dead_code)]
fn reference_ns(iters: u32, rounds: u32) -> f64 {
    (0..3)
        .map(|_| {
            let mut s = 1u64;
            let start = Instant::now();
            for _ in 0..iters {
                s = std::hint::black_box(spin(s, rounds));
            }
            start.elapsed().as_nanos() as f64 / iters as f64
        })
        .fold(f64::MAX, f64::min)
}

#[allow(dead_code)]
fn measured_ns(iters: u32, rounds: u32) -> f64 {
    (0..3)
        .map(|_| {
            let mut s = 1u64;
            ns_per_call(iters, || {
                s = spin(s, rounds);
                s
            })
        })
        .fold(f64::MAX, f64::min)
}
"""

BENCH_RANDOM = """
#[test]
fn random_work_sizes_track_the_reference() {
    let mut rng = anneal_prelude::Rng::new(7101);
    for _ in 0..6 {
        let rounds = rng.int(300, 3000) as u32;
        let iters = rng.int(500, 3000) as u32;
        let (got, want) = (measured_ns(iters, rounds), reference_ns(iters, rounds));
        let ratio = got / want;
        check!(format!("spin({rounds}) x {iters}: measured {got:.0} ns, reference {want:.0} ns"), (0.5..=2.0).contains(&ratio), true);
    }
}
"""

P.append(dict(
    slug="benchmark-that-measures-nothing", title="The benchmark that measures nothing", mode="write", level="easy", stage="measure",
    tags=["black_box", "benchmarking", "dead code elimination", "release build"],
    teaches=["In a release build the compiler deletes work whose result nobody uses, so a timing loop can report the cost of an empty loop.",
             "`std::hint::black_box` hides a value from the optimizer: pass the result of the code under test through it.",
             "A timing function's contract is part of its API: how many calls it makes, whether it returns a total or an average, and what it does for zero."],
    statement="""
        `ns_per_call(iters, f)` runs the closure `f` exactly `iters` times and returns the average time of one
        call in nanoseconds. With `iters == 0` it returns `0.0` and never calls `f`.

        The starter compiles and looks right. In a release build it reports almost nothing for any work that has no
        visible effect, because the compiler sees that the result of `f()` is thrown away and removes the call.

        Fix it so that the measured time is the time of the work. The tests time a loop with a known cost and compare.
        `f` may return any type, and may keep state between calls.
    """,
    examples=[("ns_per_call(1000, || spin(x, 2000))", "about 2000 times the cost of one round"),
              ("ns_per_call(0, || panic!())", "0.0")],
    constraints=["iters fits a u32", "f is FnMut and returns any type", "std only"],
    starter=BENCH_STARTER,
    solution=BENCH_SOLUTION,
    visible=[
        BENCH_TEST_HELPERS,
        T("calls_f_exactly_iters_times", "iters = 250, f counts its calls", "n", "250",
          setup="let mut n = 0u32;\nns_per_call(250, || {\n    n += 1;\n});"),
        T("zero_iterations", "iters = 0: returns 0.0 and f is never called", "(ns, called)", "(0.0, false)",
          setup="let mut called = false;\nlet ns = ns_per_call(0, || {\n    called = true;\n});"),
        T("returns_the_average_not_the_total", "five calls that each sleep 2 ms", "(1_800_000.0..30_000_000.0).contains(&ns)", "true",
          setup="let ns = ns_per_call(5, || std::thread::sleep(Duration::from_millis(2)));"),
        T("measures_pure_work", "spin(2000 rounds) x 2000, against a reference loop", "(0.5..=2.0).contains(&(measured_ns(2000, 2000) / reference_ns(2000, 2000)))", "true"),
        T("measures_short_work", "spin(200 rounds) x 20000, against a reference loop", "(0.5..=2.0).contains(&(measured_ns(20_000, 200) / reference_ns(20_000, 200)))", "true"),
    ],
    hidden=[
        BENCH_TEST_HELPERS,
        T("one_iteration", "iters = 1 of a spin(2000)", "ns > 0.0", "true", setup="let ns = ns_per_call(1, || spin(3, 2000));"),
        T("state_persists_between_calls", "f appends to a Vec on each call", "v", "(0..40).collect::<Vec<u32>>()",
          setup="let mut v = Vec::new();\nns_per_call(40, || v.push(v.len() as u32));"),
        T("any_return_type", "f returns a String", "(ns >= 0.0, n)", "(true, 100)",
          setup="let mut n = 0;\nlet ns = ns_per_call(100, || {\n    n += 1;\n    format!(\"call {n}\")\n});"),
        T("unit_return_type", "f returns ()", "ns >= 0.0", "true", setup="let ns = ns_per_call(10, || ());"),
        T("a_trivial_closure_is_finite", "a million calls of a cheap closure", "ns.is_finite() && ns >= 0.0", "true",
          setup="let mut x = 1u64;\nlet ns = ns_per_call(1_000_000, || {\n    x = x.wrapping_mul(6364136223846793005).wrapping_add(1);\n    x\n});"),
        T("doubling_iters_keeps_the_average", "spin(1000) at 1000 and at 2000 iterations", "(0.5..=2.0).contains(&(b / a))", "true",
          setup="let a = measured_ns(1000, 1000);\nlet b = measured_ns(2000, 1000);"),
        T("ten_times_the_work_reads_about_ten_times", "spin(500) against spin(5000)", "(5.0..=20.0).contains(&(big / small))", "true",
          setup="let small = measured_ns(2000, 500);\nlet big = measured_ns(2000, 5000);"),
        T("a_slow_closure_is_not_rounded_to_zero", "10 calls that sleep 1 ms", "(900_000.0..30_000_000.0).contains(&ns)", "true",
          setup="let ns = ns_per_call(10, || std::thread::sleep(Duration::from_millis(1)));"),
        BENCH_RANDOM,
    ],
    hints=[("approach", "The optimizer may remove any call whose result is unused and whose work has no side effect. Your loop calls `f()` and drops the result."),
           ("rust", "`std::hint::black_box(f())` forces the value to exist. Keep the `Instant` calls outside the loop, and return early for zero."),
           ("edge case", "Divide by `iters` once at the end. Dividing when `iters` is 0 gives NaN, and the tests expect `0.0` and no call.")],
    notes=("""A release build removes work whose result is unused and whose effects it can see, which is what makes a benchmark of pure code read as zero. `black_box` is an opaque use of a value: the compiler must produce it, but may not look inside. It is not free, so put it around the result of each call and leave the timer outside the loop.

`black_box` on the result is not always enough. If the closure's inputs are constants, the compiler may compute the answer once and reuse it for every iteration, so hide the inputs too. `criterion` and `divan` do both.""", "O(iters)", "O(1)"),
    follow_up="The closure's input is a constant and the loop still reads suspiciously fast. What else can the compiler do, and where in the benchmark would you put `black_box`?",
    source="criterion, divan, std::hint::black_box",
    related=["F2", "F5"],
    perf=dict(release=True),
    wrong=dict(
        no_black_box=BENCH_NO_BLACK_BOX,
        returns_the_total=BENCH_TOTAL,
        warms_up_inside_the_count=BENCH_WARM_UP,
    ),
))

# ---------------------------------------------------------------- count allocations

ALLOC_HEAD = """
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
"""

ALLOC_SKELETON = ALLOC_HEAD + """
/// What `measure` saw: allocations made, and bytes requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allocs {
    pub count: u64,
    pub bytes: u64,
}

pub struct Counting;

#[global_allocator]
static GLOBAL: Counting = Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        System.realloc(ptr, layout, new_size)
    }
}

/// Runs `f` and returns its result with the heap allocations `f` made on this thread.
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, Allocs) {
    let r = f();
    (r, Allocs { count: 0, bytes: 0 })
}
"""


def counting_solution(shared=False, count_realloc=True, realloc_bytes="new_size", count_free=False):
    if shared:
        state = """
static COUNT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

fn note(bytes: usize) {
    COUNT.fetch_add(1, Ordering::Relaxed);
    BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
}

fn now() -> (u64, u64) {
    (COUNT.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed))
}
"""
        head = "use std::alloc::{GlobalAlloc, Layout, System};\nuse std::sync::atomic::{AtomicU64, Ordering};\n"
    else:
        state = """
thread_local! {
    // `const` initialisation: no lazy setup, so the allocator can touch it without allocating.
    static SEEN: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn note(bytes: usize) {
    // `try_with`: an allocation can happen while this thread's locals are being torn down.
    let _ = SEEN.try_with(|s| {
        let (c, b) = s.get();
        s.set((c + 1, b + bytes as u64));
    });
}

fn now() -> (u64, u64) {
    SEEN.try_with(|s| s.get()).unwrap_or((0, 0))
}
"""
        head = ALLOC_HEAD
    realloc_note = f"        note({realloc_bytes});\n" if count_realloc else ""
    free_note = "        note(layout.size());\n" if count_free else ""
    return head + """
/// What `measure` saw: allocations made, and bytes requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allocs {
    pub count: u64,
    pub bytes: u64,
}

pub struct Counting;

#[global_allocator]
static GLOBAL: Counting = Counting;
""" + state + """
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
""" + free_note + """        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
""" + realloc_note + """        System.realloc(ptr, layout, new_size)
    }
}

/// Runs `f` and returns its result with the heap allocations `f` made on this thread.
pub fn measure<R>(f: impl FnOnce() -> R) -> (R, Allocs) {
    let before = now();
    let r = f();
    let after = now();
    (r, Allocs { count: after.0 - before.0, bytes: after.1 - before.1 })
}
"""


ALLOC_SOLUTION = counting_solution()

ALLOC_RANDOM = """
#[test]
fn random_allocation_sequences_are_counted_exactly() {
    let mut rng = anneal_prelude::Rng::new(7202);
    for _ in 0..200 {
        let k = rng.int(0, 12);
        let sizes: Vec<usize> = (0..k).map(|_| rng.int(1, 2000) as usize).collect();
        let want = Allocs { count: sizes.len() as u64, bytes: sizes.iter().sum::<usize>() as u64 };
        let (kept, got) = measure(|| sizes.iter().map(|&n| Vec::<u8>::with_capacity(n)).collect::<Vec<_>>());
        // The outer Vec of Vecs is one more allocation, unless there are no elements.
        let outer = if sizes.is_empty() { Allocs { count: 0, bytes: 0 } } else { Allocs { count: 1, bytes: (sizes.len() * std::mem::size_of::<Vec<u8>>()) as u64 } };
        let want = Allocs { count: want.count + outer.count, bytes: want.bytes + outer.bytes };
        check!(format!("allocate {k} buffers of sizes {sizes:?}"), got, want);
        drop(kept);
    }
}
"""

P.append(dict(
    slug="count-allocations", title="Count the allocations in a hot loop", mode="write", level="easy", stage="measure",
    tags=["GlobalAlloc", "allocation counting", "thread_local", "realloc"],
    teaches=["A `#[global_allocator]` sees every heap allocation in the process, which is how `dhat` and the test helpers count them.",
             "`realloc` is its own entry point: a counter that only wraps `alloc` misses every `Vec` that grows.",
             "A counter has to be per thread, or one thread's work shows up in another's measurement.",
             "Inside an allocator you cannot allocate: a thread-local needs `const` initialisation."],
    statement="""
        Write a counting allocator and `measure(f)`, which runs `f` and returns its result with an `Allocs`:
        how many allocations `f` made and how many bytes they asked for.

        - `alloc` counts one allocation of `layout.size()` bytes.
        - `realloc` counts one allocation of `new_size` bytes. A `Vec` that grows is one allocation per growth.
        - `dealloc` counts nothing.
        - Only the calling thread counts. Work done by other threads while `f` runs is not part of its result.

        The starter forwards every call to `System` and reports zeros. The `#[global_allocator]` is already in
        place. Everything the tests allocate goes through yours.
    """,
    examples=[("measure(|| Vec::<u64>::with_capacity(10)).1", "Allocs { count: 1, bytes: 80 }"),
              ("measure(|| Vec::<u8>::new()).1", "Allocs { count: 0, bytes: 0 }")],
    constraints=["std only", "the allocator must not allocate", "counts are per thread"],
    starter=ALLOC_SKELETON,
    solution=ALLOC_SOLUTION,
    visible=[
        T("vec_new_does_not_allocate", "measure(|| Vec::<u8>::new())", "n", "Allocs { count: 0, bytes: 0 }", setup="let (_, n) = measure(|| Vec::<u8>::new());"),
        T("with_capacity_is_one_allocation", "measure(|| Vec::<u64>::with_capacity(10))", "n", "Allocs { count: 1, bytes: 80 }", setup="let (_, n) = measure(|| Vec::<u64>::with_capacity(10));"),
        T("box_counts_its_size", "measure(|| Box::new([0u8; 100]))", "n", "Allocs { count: 1, bytes: 100 }", setup="let (_, n) = measure(|| Box::new([7u8; 100]));"),
        T("a_string_copy_is_one_allocation", "measure(|| String::from(\"hello\"))", "n", "Allocs { count: 1, bytes: 5 }", setup="let (_, n) = measure(|| String::from(\"hello\"));"),
        T("the_result_comes_back", "measure(|| 6 * 7)", "(r, n.count)", "(42, 0)", setup="let (r, n) = measure(|| 6 * 7);"),
        T("allocations_outside_are_not_counted", "1000 allocations before an empty measure", "n.count", "0",
          setup="let keep: Vec<Box<u64>> = (0..1000).map(Box::new).collect();\nlet (_, n) = measure(|| ());\ndrop(keep);"),
    ],
    hidden=[
        T("growth_is_a_realloc_each_time", "push 9 bytes onto an empty Vec<u8>: capacity 8, then 16", "n", "Allocs { count: 2, bytes: 24 }",
          setup="let (_, n) = measure(|| {\n    let mut v = Vec::new();\n    for i in 0..9u8 {\n        v.push(i);\n    }\n    v\n});"),
        T("realloc_counts_the_new_size", "reserve(100) on a Vec<u32> of capacity 4", "n", "Allocs { count: 1, bytes: 400 }",
          setup="let mut v = Vec::<u32>::with_capacity(4);\nlet (_, n) = measure(|| v.reserve(100));"),
        T("zeroed_allocation_counts", "vec![0u8; 1000]", "n", "Allocs { count: 1, bytes: 1000 }", setup="let (_, n) = measure(|| vec![0u8; 1000]);"),
        T("freeing_counts_nothing", "allocate and drop a Box<u64>", "n", "Allocs { count: 1, bytes: 8 }",
          setup="let (_, n) = measure(|| {\n    let b = Box::new(1u64);\n    drop(b);\n});"),
        T("three_boxes_add_up", "boxes of 10, 20 and 30 bytes", "n", "Allocs { count: 3, bytes: 60 }",
          setup="let (_, n) = measure(|| {\n    (Box::new([0u8; 10]), Box::new([0u8; 20]), Box::new([0u8; 30]))\n});"),
        T("nested_measures_both_count", "an inner measure of two boxes inside an outer measure", "(inner.count, outer.count)", "(2, 2)",
          setup="let ((_, inner), outer) = measure(|| measure(|| (Box::new(1u8), Box::new(2u8))));"),
        """
        #[test]
        fn another_threads_allocations_are_not_counted() {
            use std::sync::atomic::{AtomicBool, Ordering};
            use std::sync::Arc;
            let stop = Arc::new(AtomicBool::new(false));
            let busy = {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        std::hint::black_box(Box::new(0u8));
                    }
                })
            };
            std::thread::sleep(std::time::Duration::from_millis(20));
            let (_, n) = measure(|| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                Box::new(1u8)
            });
            stop.store(true, Ordering::Relaxed);
            busy.join().unwrap();
            check!("one Box here while another thread allocates in a loop", n, Allocs { count: 1, bytes: 1 });
        }
        """,
        """
        #[test]
        fn each_thread_measures_its_own_work() {
            let handle = std::thread::spawn(|| measure(|| Vec::<u64>::with_capacity(10)).1);
            let (_, here) = measure(|| Box::new(1u8));
            check!("a thread allocating 80 bytes, this thread 1 byte", (handle.join().unwrap(), here), (Allocs { count: 1, bytes: 80 }, Allocs { count: 1, bytes: 1 }));
        }
        """,
        T("a_collected_vec_of_vecs", "four Vec<u8> of 16 bytes collected into a Vec", "n", "Allocs { count: 5, bytes: 160 }",
          setup="let (_, n) = measure(|| (0..4).map(|_| vec![1u8; 16]).collect::<Vec<_>>());"),
        ALLOC_RANDOM,
    ],
    hints=[("approach", "Make `alloc` and `realloc` record the request, then forward to `System`. `measure` is the difference between two readings of the counter."),
           ("rust", "A `static` `AtomicU64` is process-wide. A `thread_local!` with `const { Cell::new(..) }` is per thread and needs no lazy setup, so reading it inside the allocator does not allocate."),
           ("edge case", "`Vec::push` growing is `realloc`, not `alloc`. Count the new size, not the old one. `System.alloc_zeroed` calls `alloc` by default, so zeroed allocations are already counted.")],
    notes=("""A global allocator is called for every heap allocation in the process, so it is where allocation counts come from: `dhat`, `jemalloc`'s stats and the test prelude all work this way. The one rule is that the allocator cannot allocate, which rules out a lazily initialised thread-local or a `Mutex<Vec>`. A `const` thread-local is plain static memory.

Counting per thread is what makes the number mean something: a test that measures one function must not see the allocations of the test runner's other threads. `realloc` has to be counted on its own because `Vec` growth never calls `alloc`.""", "O(1) per allocation", "O(1)"),
    follow_up="How would you attribute allocations to the function that made them, and what does that cost per allocation?",
    source="dhat, jemalloc stats, the counting allocator in the anneal test prelude",
    related=["F3", "F1"],
    wrong=dict(
        process_wide=counting_solution(shared=True),
        forgets_realloc=counting_solution(count_realloc=False),
        counts_the_old_size=counting_solution(realloc_bytes="layout.size()"),
        counts_frees=counting_solution(count_free=True),
    ),
))

# ---------------------------------------------------------------- fix: the allocating handler

HANDLER_STARTER = """
use std::fmt::Write;

/// Handles one request line, "METHOD /path?query HTTP/1.1", and appends one response line to `out`.
///
/// - not exactly three space-separated parts, or the third does not start with `HTTP/`: `400 bad request`
/// - a method other than GET or POST (any letter case): `405 ` and the method in capitals
/// - `/users/<digits>`: `200 users <number> <query>`, with `-` when there is no query
/// - `/health`: `200 health`
/// - anything else: `404 ` and the path
pub fn handle(line: &str, out: &mut String) {
    let parts: Vec<&str> = line.split(' ').collect();
    if parts.len() != 3 || !parts[2].starts_with("HTTP/") {
        out.push_str(&String::from("400 bad request\\n"));
        return;
    }
    let method = parts[0].to_ascii_uppercase();
    if method != "GET" && method != "POST" {
        out.push_str(&format!("405 {method}\\n"));
        return;
    }
    let (path, query) = match parts[1].split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (parts[1].to_string(), String::new()),
    };
    let segments: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
    let response = match segments.iter().map(|s| s.as_str()).collect::<Vec<_>>().as_slice() {
        ["users", id] if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => match id.parse::<u64>() {
            Ok(n) => {
                let q = if query.is_empty() { "-".to_string() } else { query.clone() };
                format!("200 users {n} {q}\\n")
            }
            Err(_) => format!("404 {path}\\n"),
        },
        ["health"] => "200 health\\n".to_string(),
        _ => format!("404 {path}\\n"),
    };
    let _ = write!(out, "{response}");
}
"""


def handler_solution(parts_collect=False, format_line=False, parse_loose=False, echo_method_as_is=False):
    split = "    let parts: Vec<&str> = line.split(' ').collect();\n    let (Some(&method), Some(&target), Some(&version), true) = (parts.first(), parts.get(1), parts.get(2), parts.len() == 3) else {\n        out.push_str(\"400 bad request\\n\");\n        return;\n    };\n" if parts_collect else "    let mut parts = line.split(' ');\n    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {\n        out.push_str(\"400 bad request\\n\");\n        return;\n    };\n"
    method_echo = "        out.push_str(method);\n" if echo_method_as_is else "        out.extend(method.chars().map(|c| c.to_ascii_uppercase()));\n"
    digits = "!id.is_empty()" if parse_loose else "!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())"
    health = "        (Some(\"health\"), None, _) => out.push_str(\"200 health\\n\"),\n"
    if format_line:
        ok = "            Ok(n) => out.push_str(&format!(\"200 users {n} {}\\n\", if query.is_empty() { \"-\" } else { query })),\n"
    else:
        ok = "            Ok(n) => {\n                let _ = writeln!(out, \"200 users {n} {}\", if query.is_empty() { \"-\" } else { query });\n            }\n"
    return """
use std::fmt::Write;

/// Handles one request line, "METHOD /path?query HTTP/1.1", and appends one response line to `out`.
///
/// - not exactly three space-separated parts, or the third does not start with `HTTP/`: `400 bad request`
/// - a method other than GET or POST (any letter case): `405 ` and the method in capitals
/// - `/users/<digits>`: `200 users <number> <query>`, with `-` when there is no query
/// - `/health`: `200 health`
/// - anything else: `404 ` and the path
pub fn handle(line: &str, out: &mut String) {
""" + split + """    if !version.starts_with("HTTP/") {
        out.push_str("400 bad request\\n");
        return;
    }
    if !(method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("POST")) {
        out.push_str("405 ");
""" + method_echo + """        out.push('\\n');
        return;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    match (segments.next(), segments.next(), segments.next()) {
        (Some("users"), Some(id), None) if """ + digits + """ => match id.parse::<u64>() {
""" + ok + """            Err(_) => {
                let _ = writeln!(out, "404 {path}");
            }
        },
""" + health + """        _ => {
            let _ = writeln!(out, "404 {path}");
        }
    }
}
"""


HANDLER_SOLUTION = handler_solution()

HANDLER_REFERENCE = """
/// The same rules written for clarity, allowed to allocate: what the tests compare against.
#[allow(dead_code)]
fn reference(line: &str) -> String {
    let parts: Vec<&str> = line.split(' ').collect();
    if parts.len() != 3 || !parts[2].starts_with("HTTP/") {
        return "400 bad request\\n".to_string();
    }
    let method = parts[0].to_ascii_uppercase();
    if method != "GET" && method != "POST" {
        return format!("405 {method}\\n");
    }
    let (path, query) = parts[1].split_once('?').unwrap_or((parts[1], ""));
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        ["users", id] if id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u64>().is_ok() => {
            format!("200 users {} {}\\n", id.parse::<u64>().unwrap(), if query.is_empty() { "-" } else { query })
        }
        ["health"] => "200 health\\n".to_string(),
        _ => format!("404 {path}\\n"),
    }
}

/// Runs `handle` with room in `out` and returns what it wrote and how many allocations it made.
#[allow(dead_code)]
fn run(line: &str) -> (String, u64) {
    let mut out = String::with_capacity(256);
    let (_, n) = anneal_prelude::allocs(|| handle(line, &mut out));
    (out, n.count)
}
"""

HANDLER_RANDOM = """
#[test]
fn random_requests_match_the_reference_and_never_allocate() {
    let mut rng = anneal_prelude::Rng::new(7303);
    let methods = ["GET", "get", "Post", "POST", "PUT", "delete", "", "G"];
    let targets = ["/users/42", "/users/007?verbose=1", "/users/", "/users/4x", "/users/18446744073709551616", "/health", "/health?x", "/", "//users//9", "/a/b/c", "/users/1/2", "/users/+5", "users/5"];
    let versions = ["HTTP/1.1", "HTTP/2", "HTTPS/1", "http/1.1", ""];
    for _ in 0..300 {
        let (m, t, v) = (*rng.pick(&methods), *rng.pick(&targets), *rng.pick(&versions));
        let line = match rng.below(8) {
            0 => format!("{m} {t}"),
            1 => format!("{m}  {t} {v}"),
            _ => format!("{m} {t} {v}"),
        };
        let (got, allocs) = run(&line);
        check!(format!("{line:?}: response and allocations"), (got, allocs), (reference(&line), 0));
    }
}
"""

HANDLER_HEAD = HANDLER_REFERENCE

P.append(dict(
    slug="fix-the-allocating-handler", title="Fix: a request handler that allocates on every call", mode="fix", level="easy", stage="measure",
    tags=["allocation", "Vec::collect", "format!", "split", "fmt::Write", "zero-copy"],
    teaches=["Count first: the allocations in a handler are usually a handful of `collect`, `to_string`, `format!` and `to_uppercase` calls, and each one can be named.",
             "`str::split` and `split_once` return borrowed slices; a `Vec<&str>` of them still allocates the Vec, and an iterator does not.",
             "`write!` into a `String` that already has room allocates nothing, where `format!` allocates a new String.",
             "Zero allocations is a property you can test and keep: `allocs(|| ...)` returns the count."],
    statement="""
        `handle` parses one request line and appends one response line to `out`. It is correct, and it is slow: a
        normal request makes 12 allocations, from `collect`, `to_string`, `format!` and `clone`. The service handles
        a million requests a second.

        Make `handle` allocate **nothing** as long as `out` already has room for the response (the tests give it
        256 bytes). Do not change what it writes. The rules for the response lines are in the doc comment.

        The allocation count is in the failing test output. Count the allocations in the source first.
    """,
    examples=[("GET /users/42?verbose=1 HTTP/1.1", "200 users 42 verbose=1"), ("get /users/007 HTTP/1.1", "200 users 7 -"), ("PUT /health HTTP/1.1", "405 PUT"), ("GET /users/x HTTP/1.1", "404 /users/x")],
    constraints=["the response never exceeds 256 bytes in the tests", "the user id is digits only, at most u64::MAX", "std only"],
    starter=HANDLER_STARTER,
    solution=HANDLER_SOLUTION,
    rules=dict(lines=60),
    visible=[
        HANDLER_HEAD,
        T("user_with_a_query", "GET /users/42?verbose=1 HTTP/1.1", "run(\"GET /users/42?verbose=1 HTTP/1.1\")", "(\"200 users 42 verbose=1\\n\".to_string(), 0)"),
        T("user_without_a_query", "POST /users/7 HTTP/1.1", "run(\"POST /users/7 HTTP/1.1\")", "(\"200 users 7 -\\n\".to_string(), 0)"),
        T("health", "GET /health HTTP/1.1", "run(\"GET /health HTTP/1.1\")", "(\"200 health\\n\".to_string(), 0)"),
        T("unknown_path", "GET /nope HTTP/1.1", "run(\"GET /nope HTTP/1.1\")", "(\"404 /nope\\n\".to_string(), 0)"),
        T("method_not_allowed_is_uppercased", "put /health HTTP/1.1", "run(\"put /health HTTP/1.1\")", "(\"405 PUT\\n\".to_string(), 0)"),
        T("two_parts_is_a_bad_request", "GET /health", "run(\"GET /health\")", "(\"400 bad request\\n\".to_string(), 0)"),
    ],
    hidden=[
        HANDLER_HEAD,
        T("leading_zeros_are_dropped", "GET /users/007 HTTP/1.1", "run(\"GET /users/007 HTTP/1.1\")", "(\"200 users 7 -\\n\".to_string(), 0)"),
        T("a_plus_sign_is_not_a_digit", "GET /users/+5 HTTP/1.1", "run(\"GET /users/+5 HTTP/1.1\")", "(\"404 /users/+5\\n\".to_string(), 0)"),
        T("an_id_over_u64_is_not_found", "GET /users/18446744073709551616 HTTP/1.1", "run(\"GET /users/18446744073709551616 HTTP/1.1\").0", "\"404 /users/18446744073709551616\\n\""),
        T("u64_max_is_found", "GET /users/18446744073709551615 HTTP/1.1", "run(\"GET /users/18446744073709551615 HTTP/1.1\")", "(\"200 users 18446744073709551615 -\\n\".to_string(), 0)"),
        T("empty_line", "the empty line", "run(\"\")", "(\"400 bad request\\n\".to_string(), 0)"),
        T("double_space_is_four_parts", "GET  /health HTTP/1.1", "run(\"GET  /health HTTP/1.1\")", "(\"400 bad request\\n\".to_string(), 0)"),
        T("version_must_start_with_http", "GET /health HTTPS/1", "run(\"GET /health HTTPS/1\")", "(\"400 bad request\\n\".to_string(), 0)"),
        T("repeated_slashes_are_skipped", "GET //users//9 HTTP/1.1", "run(\"GET //users//9 HTTP/1.1\")", "(\"200 users 9 -\\n\".to_string(), 0)"),
        T("extra_segment_is_not_found", "GET /users/1/2 HTTP/1.1", "run(\"GET /users/1/2 HTTP/1.1\")", "(\"404 /users/1/2\\n\".to_string(), 0)"),
        T("root_is_not_found", "GET / HTTP/1.1", "run(\"GET / HTTP/1.1\")", "(\"404 /\\n\".to_string(), 0)"),
        T("output_is_appended", "out already holds \"x\\n\"", "out", "\"x\\n200 health\\n\"",
          setup="let mut out = String::with_capacity(256);\nout.push_str(\"x\\n\");\nhandle(\"GET /health HTTP/1.1\", &mut out);"),
        HANDLER_RANDOM,
    ],
    hints=[("approach", "Every `collect`, `to_string`, `format!`, `clone` and `String::from` in the starter allocates. Replace each with something that borrows or writes straight into `out`."),
           ("rust", "`split(' ')` is an iterator: take three parts with `next()` and check that a fourth does not exist. `split_once('?')` borrows. `write!(out, ...)` and `writeln!` into a `String` with room allocate nothing; `use std::fmt::Write`."),
           ("edge case", "`out.extend(method.chars().map(...))` is fine when `out` has room. Parse the id with `str::parse::<u64>` after checking it is all digits: `parse` alone accepts `+5`.")],
    notes=("""The starter's allocations (up to 10 on one request) are all avoidable and all visible in the source: a `Vec<&str>` for the parts, a `String` for the method, two `String`s for the path and query, a `Vec<String>` of segments and a `String` for each, a second `Vec<&str>`, a `format!` for the response and a `clone`. The fix borrows everything from `line` and writes the answer straight into `out`.

The same work with no allocation is what makes an HTTP parser like `httparse` fast: it returns slices of the input and leaves allocation to the caller. A test that counts allocations keeps it that way, because a later change that adds a `to_string` fails it at once.""", "O(len)", "O(1)"),
    follow_up="`out` fills up. What does `handle` do now, and how would you keep it allocation-free for a response that is always longer than the buffer?",
    source="httparse, hyper's request parsing",
    related=["F3", "F7"],
    perf=dict(allocs=True),
    wrong=dict(
        still_collects_the_parts=handler_solution(parts_collect=True),
        formats_the_response=handler_solution(format_line=True),
        loose_digit_check=handler_solution(parse_loose=True),
        echoes_the_method_as_given=handler_solution(echo_method_as_is=True),
    ),
))

# ---------------------------------------------------------------- read: bounds checks in the assembly
# These two read the assembly of the solution (`[perf] asm`, HANDOFF §5). The runner emits it with the pinned toolchain
# flags, so a check names a symbol or an instruction kind, never a count that one architecture would not share.

WS_STARTER = """
/// The sum of `values[i] * weights[i]` for every index of `values`. Weights past the end of `values` are ignored.
/// Panics when `weights` is shorter than `values`.
#[allow(clippy::needless_range_loop)]
pub fn weighted_sum(values: &[u32], weights: &[u32]) -> u64 {
    let mut total = 0u64;
    for i in 0..values.len() {
        total += values[i] as u64 * weights[i] as u64;
    }
    total
}
"""


def ws_solution(prologue="let weights = &weights[..values.len()];", body="""for (&v, &w) in values.iter().zip(weights) {
        total += v as u64 * w as u64;
    }"""):
    return """
/// The sum of `values[i] * weights[i]` for every index of `values`. Weights past the end of `values` are ignored.
/// Panics when `weights` is shorter than `values`.
pub fn weighted_sum(values: &[u32], weights: &[u32]) -> u64 {
    // One check here, before the loop: it panics when `weights` is too short and leaves a slice of exactly the length of
    // `values`, so the loop below has nothing left to check.
    """ + prologue + """
    let mut total = 0u64;
    """ + body + """
    total
}
"""


WS_SOLUTION = ws_solution()

WS_HEAD = """
use std::panic::{catch_unwind, AssertUnwindSafe};

/// What the function is for, written the plain way.
#[allow(dead_code)]
fn reference(values: &[u32], weights: &[u32]) -> u64 {
    values.iter().zip(weights).map(|(&v, &w)| v as u64 * w as u64).sum()
}
"""

WS_ASM = """
#[test]
fn the_loop_has_no_bounds_check() {
    let body = anneal_prelude::asm::function("weighted_sum");
    check!("`weighted_sum` calls panic_bounds_check", anneal_prelude::asm::calls(&body, "panic_bounds_check"), false);
}
"""

WS_RANDOM = """
#[test]
fn random_slices_match_the_reference() {
    let mut rng = anneal_prelude::Rng::new(4471);
    for _ in 0..300 {
        let n = rng.below(40);
        let extra = rng.below(4);
        let values: Vec<u32> = rng.vec::<i64>(n, 0, u32::MAX as i64).into_iter().map(|x| x as u32).collect();
        let weights: Vec<u32> = rng.vec::<i64>(n + extra, 0, 1000).into_iter().map(|x| x as u32).collect();
        check!(format!("values {:?}, weights {:?}", values, weights), weighted_sum(&values, &weights), reference(&values, &weights));
    }
}
"""

P.append(dict(
    slug="weighted-sum-no-bounds-check", title="Remove the bounds check from a hot loop", mode="write", level="medium", stage="read",
    tags=["bounds checks", "panic_bounds_check", "slicing", "assembly", "zip"],
    teaches=["Indexing `weights[i]` in a loop over `values` checks `i < weights.len()` on every element, and the compiler cannot drop it because it does not know the two lengths are related.",
             "One check before the loop (`&weights[..values.len()]`) leaves a slice that matches `values`, and a loop that walks both together has nothing left to check.",
             "Reading the assembly is how you know: the function either calls `panic_bounds_check` or it does not.",
             "`zip` has no checks of its own but stops at the shorter slice, so on its own it changes what the function does when `weights` is short."],
    statement="""
        `weighted_sum(values, weights)` returns the sum of `values[i] * weights[i]` over every index of `values`. Extra
        weights past the end of `values` are ignored. When `weights` is shorter than `values` it panics.

        The starter does that, but its loop checks `weights[i]` against the length of `weights` on every element, so each
        iteration carries a compare and a branch to a panic. The compiler cannot remove them, because nothing tells it
        that `weights` is at least as long as `values`.

        Rewrite it so that the function's assembly contains no call to `panic_bounds_check`, and keep every behaviour: the
        result, the ignored extra weights, and the panic when `weights` is too short.

        The tests build the library in release mode and read the assembly of `weighted_sum`.
    """,
    examples=[("weighted_sum(&[1, 2, 3], &[10, 20, 30])", "140"), ("weighted_sum(&[1, 2], &[5, 5, 5])", "15"), ("weighted_sum(&[1, 2], &[5])", "panics")],
    constraints=["std only", "the sum fits a u64", "no unsafe"],
    starter=WS_STARTER,
    solution=WS_SOLUTION,
    visible=[
        WS_HEAD,
        T("equal_lengths", "values [1, 2, 3], weights [10, 20, 30]", "weighted_sum(&[1, 2, 3], &[10, 20, 30])", "140"),
        T("empty", "no values", "weighted_sum(&[], &[7, 7])", "0"),
        T("extra_weights_are_ignored", "values [1, 2], weights [5, 5, 5]", "weighted_sum(&[1, 2], &[5, 5, 5])", "15"),
        T("products_are_computed_in_64_bits", "u32::MAX * 2", "weighted_sum(&[u32::MAX], &[2])", "8_589_934_590"),
        """
        #[test]
        fn short_weights_panic() {
            let r = catch_unwind(AssertUnwindSafe(|| weighted_sum(&[1, 2], &[5])));
            check!("values [1, 2], weights [5] panics", r.is_err(), true);
        }
        """,
        WS_ASM,
    ],
    hidden=[
        WS_HEAD,
        T("no_weights_at_all_with_no_values", "both empty", "weighted_sum(&[], &[])", "0"),
        T("one_value_one_weight", "[6], [7]", "weighted_sum(&[6], &[7])", "42"),
        T("zero_weights_give_zero", "[9, 9, 9], [0, 0, 0]", "weighted_sum(&[9, 9, 9], &[0, 0, 0])", "0"),
        T("the_largest_product_fits", "u32::MAX * u32::MAX", "weighted_sum(&[u32::MAX], &[u32::MAX])", "18_446_744_065_119_617_025"),
        T("each_weight_goes_with_its_own_value", "[1, 0, 0], [5, 100, 100]", "weighted_sum(&[1, 0, 0], &[5, 100, 100])", "5"),
        """
        #[test]
        fn no_weights_for_some_values_panics() {
            let r = catch_unwind(AssertUnwindSafe(|| weighted_sum(&[1], &[])));
            check!("values [1], weights [] panics", r.is_err(), true);
        }
        """,
        """
        #[test]
        fn one_weight_short_panics_even_when_the_sum_would_not_need_it() {
            // The last value is zero, so a version that stops early would still get the right number. It must panic.
            let r = catch_unwind(AssertUnwindSafe(|| weighted_sum(&[3, 4, 0], &[1, 1])));
            check!("values [3, 4, 0], weights [1, 1] panics", r.is_err(), true);
        }
        """,
        """
        #[test]
        fn a_long_input() {
            let values: Vec<u32> = (0..1_000_000u32).collect();
            let weights = vec![3u32; 1_000_000];
            check!("a million values, every weight 3", weighted_sum(&values, &weights), 3 * (999_999u64 * 1_000_000 / 2));
        }
        """,
        WS_RANDOM,
        WS_ASM,
    ],
    hints=[("approach", "The compiler removes `weights[i]`'s check when it can prove `i < weights.len()`. It knows `i < values.len()`. Either make it know the two lengths are equal, or stop indexing and walk the two slices together."),
           ("rust", "Shadow `weights` with a sub-slice of exactly the right length: `let weights = &weights[..values.len()];`. That panics when `weights` is too short, and it is one check outside the loop. Then `values.iter().zip(weights)` has no index to check."),
           ("edge case", "`values.iter().zip(weights)` on its own ends at the shorter slice and never panics, so short weights would go unnoticed. And keep the extra weights ignored. If you keep the index loop, `assert!(weights.len() >= values.len())` before it works; adding `.enumerate()` to the loop does not clear the check.")],
    notes=("""A bounds check is a compare and a branch to a panic function. One is nothing; one per element in a hot loop blocks the compiler from vectorizing it, because a vector iteration cannot stop halfway when the check fails. The compiler removes a check when it can prove it never fires, so the fix is to hand it the proof, or to leave nothing to prove. Slicing `weights` to `values.len()` once, before the loop, is a single check, and it states the invariant: after it the two slices have the same length. `zip` then walks both without an index.

Compilers are uneven at this. When this problem was written, an index loop with `assert!(weights.len() >= values.len())` in front of it, and one over a pair of equally sliced slices, compiled with no check on both x86-64 and AArch64, while the same loop written with `.enumerate()` and `weights[i]` kept one. Read the assembly; do not trust the idiom.

The tempting bare `zip` is a different function. It silently stops at the shorter slice, so a caller that passes too few weights gets a wrong answer instead of a panic. Whether that matters is a design decision; the problem keeps the panic. Do this only where the assembly shows a check in a loop that is hot: elsewhere the check costs nothing you could measure, and `get_unchecked` is rarely the better answer.""", "O(n)", "O(1)"),
    follow_up="You re-sliced once and the checks went away. Name two other ways to give the compiler the same fact, and one change to this loop that would bring the checks back.",
    source="The Rust Performance Book on bounds checks; Rust's `chunks_exact` and `zip` documentation",
    related=["F1", "F5"],
    perf=dict(release=True, asm=True),
    wrong=dict(
        indexes_every_element=WS_STARTER,
        zips_and_never_panics=ws_solution(prologue="", body="for (&v, &w) in values.iter().zip(weights) {\n        total += v as u64 * w as u64;\n    }"),
        slices_the_values_instead=ws_solution(prologue="let values = &values[..weights.len()];"),
    ),
))

# ---------------------------------------------------------------- read: the error path in the hot function

CP_STARTER = """
/// The sum of `xs`, or the index of the first element at which the running total no longer fits a `u32`, as text.
pub fn checked_total(xs: &[u32]) -> Result<u32, String> {
    let mut total = 0u32;
    for (i, &x) in xs.iter().enumerate() {
        total = match total.checked_add(x) {
            Some(t) => t,
            None => return Err(format!("overflow at index {i}")),
        };
    }
    Ok(total)
}
"""


def cp_solution(helper="""#[cold]
#[inline(never)]
fn overflow_at(i: usize) -> String {
    format!("overflow at index {i}")
}
""", call="overflow_at(i)"):
    return """
""" + helper + """
/// The sum of `xs`, or the index of the first element at which the running total no longer fits a `u32`, as text.
pub fn checked_total(xs: &[u32]) -> Result<u32, String> {
    let mut total = 0u32;
    for (i, &x) in xs.iter().enumerate() {
        total = match total.checked_add(x) {
            Some(t) => t,
            None => return Err(""" + call + """),
        };
    }
    Ok(total)
}
"""


CP_SOLUTION = cp_solution()

CP_ASM = """
#[test]
fn the_hot_function_does_not_build_the_message() {
    let body = anneal_prelude::asm::function("checked_total");
    check!("`checked_total` calls a formatting function", anneal_prelude::asm::calls(&body, "format"), false);
    check!("`checked_total` calls an allocator", anneal_prelude::asm::calls(&body, "alloc"), false);
}
"""

CP_RANDOM = """
#[test]
fn random_inputs_match_a_plain_loop() {
    let mut rng = anneal_prelude::Rng::new(9031);
    for _ in 0..300 {
        let n = rng.below(12);
        let xs: Vec<u32> = rng.vec::<i64>(n, 0, u32::MAX as i64 / 2).into_iter().map(|x| x as u32).collect();
        let mut total = 0u32;
        let mut want = None;
        for (i, &x) in xs.iter().enumerate() {
            match total.checked_add(x) {
                Some(t) => total = t,
                None => {
                    want = Some(i);
                    break;
                }
            }
        }
        let want = match want {
            Some(i) => Err(format!("overflow at index {i}")),
            None => Ok(total),
        };
        check!(format!("xs {:?}", xs), checked_total(&xs), want);
    }
}
"""

P.append(dict(
    slug="keep-the-error-path-out", title="Keep the error path out of the hot function", mode="write", level="medium", stage="read",
    tags=["#[cold]", "#[inline(never)]", "format!", "code size", "assembly", "error path"],
    teaches=["Building an error message with `format!` pulls an allocation and the formatting machinery into the function that returns it, and the compiler may inline all of it into the hot path.",
             "Moving the rare work into its own function marked `#[cold]` and `#[inline(never)]` leaves one call in the hot function and moves the code away from it.",
             "The assembly shows it: the hot function calls the helper, and no longer calls `format` or an allocator.",
             "`#[cold]` is a hint about which branch is unlikely; `#[inline(never)]` is what keeps the body from coming back."],
    statement="""
        `checked_total(xs)` adds the numbers in `xs`. It returns `Ok(total)`, or `Err` with the text
        `overflow at index {i}` for the first index `i` at which the running total no longer fits a `u32`.

        The starter builds the message inline with `format!`. The rare case drags a string allocation and the formatting
        code into the function that runs on every call, and into the instruction cache with it.

        Change it so that `checked_total` itself calls neither a formatting function nor an allocator: its assembly
        should only call a helper where the error is built. Keep the output exactly as it is.

        The tests build the library in release mode and read the assembly of `checked_total`.
    """,
    examples=[("checked_total(&[1, 2, 3])", "Ok(6)"), ("checked_total(&[u32::MAX, 1])", "Err(\"overflow at index 1\")"), ("checked_total(&[])", "Ok(0)")],
    constraints=["std only", "the message is exactly `overflow at index {i}`", "no unsafe"],
    starter=CP_STARTER,
    solution=CP_SOLUTION,
    visible=[
        T("a_small_sum", "[1, 2, 3]", "checked_total(&[1, 2, 3])", "Ok(6)"),
        T("empty", "no numbers", "checked_total(&[])", "Ok(0)"),
        T("the_largest_sum_that_fits", "[u32::MAX]", "checked_total(&[u32::MAX])", "Ok(u32::MAX)"),
        T("overflow_names_the_index", "[u32::MAX, 1]", "checked_total(&[u32::MAX, 1])", "Err(\"overflow at index 1\".to_string())"),
        T("the_first_overflow_wins", "[u32::MAX, 1, 1]", "checked_total(&[u32::MAX, 1, 1])", "Err(\"overflow at index 1\".to_string())"),
        CP_ASM,
    ],
    hidden=[
        T("a_zero_never_overflows", "[u32::MAX, 0, 0]", "checked_total(&[u32::MAX, 0, 0])", "Ok(u32::MAX)"),
        T("overflow_at_index_zero_is_impossible", "[0, 0, 0]", "checked_total(&[0, 0, 0])", "Ok(0)"),
        T("index_in_the_middle", "[1, 2, 3, u32::MAX, 5]", "checked_total(&[1, 2, 3, u32::MAX, 5])", "Err(\"overflow at index 3\".to_string())"),
        T("two_halves_that_just_fit", "[u32::MAX / 2, u32::MAX / 2, 1]", "checked_total(&[u32::MAX / 2, u32::MAX / 2, 1])", "Ok(u32::MAX)"),
        T("two_halves_that_just_do_not", "[u32::MAX / 2 + 1, u32::MAX / 2 + 1]", "checked_total(&[u32::MAX / 2 + 1, u32::MAX / 2 + 1])", "Err(\"overflow at index 1\".to_string())"),
        T("a_long_input_that_fits", "a million ones", "checked_total(&vec![1u32; 1_000_000])", "Ok(1_000_000)"),
        T("a_two_digit_index", "[1; 40] then u32::MAX", "checked_total(&xs)", "Err(\"overflow at index 40\".to_string())", setup="let mut xs = vec![1u32; 40];\nxs.push(u32::MAX);"),
        CP_RANDOM,
        CP_ASM,
    ],
    hints=[("approach", "The hot function should only decide that an error happened. Building the text is the rare case, so give it its own function and call that."),
           ("rust", "`#[cold] #[inline(never)] fn overflow_at(i: usize) -> String { format!(...) }`. `#[cold]` tells the optimizer the call is unlikely; `#[inline(never)]` keeps the body out of the caller, which is what the assembly check sees."),
           ("edge case", "The message must be byte for byte the same. A helper that takes the index and does the `format!` keeps it in one place.")],
    notes=("""A function that runs on every request should contain the work of the request and little else. An error message is the opposite: rare, slow to build, and large, because `format!` brings an allocation, the formatting traits and a growth path with it. When the compiler inlines all of that, the hot function gets bigger, its loop is further from its neighbours in the instruction cache, and the optimizer sees a function with an allocation in it and treats the whole thing more carefully.

Moving the cold work into a helper marked `#[cold]` and `#[inline(never)]` leaves one call in the hot function. `#[cold]` tells the compiler the branch that calls it is unlikely, so it moves the call out of the straight path; `#[inline(never)]` keeps it from copying the body back. The standard library does this for its panics: a `Vec` index that fails calls one shared, cold `panic_bounds_check` rather than carrying the message at every site.

Check with the assembly, not by feel. Whether the speed changes depends on the program; the code size does, and that is what the test reads.""", "O(n)", "O(1)"),
    follow_up="The helper is called from one place. Would you still mark it `#[inline(never)]` if it were called from twenty hot functions, and what would you look at to decide?",
    source="The Rust Performance Book on inlining and cold code; the standard library's `panic_bounds_check` and `#[cold]` helpers",
    related=["F1", "F5"],
    perf=dict(release=True, asm=True),
    wrong=dict(
        formats_inline=CP_STARTER,
        wrong_index_in_the_message=cp_solution(call="overflow_at(i + 1)"),
        wraps_instead_of_failing=cp_solution().replace("total.checked_add(x)", "Some(total.wrapping_add(x))"),
    ),
))

STAGES = [
    ("measure", "Measure", "easy"),
    ("read", "Read the machine", "medium"),
]

for p in P:
    if p.get("mode", "write") == "write":
        p.pop("rules", None)

if __name__ == "__main__":
    n = write_track("f1-measure-and-read", "F1", "Measure and read the machine", "F", "sde3", 1,
                    "How to know what the machine is doing: benchmarks that measure real work, allocation counters, and fixing a hot path you have measured.",
                    STAGES, P)
    print("F1", n)
