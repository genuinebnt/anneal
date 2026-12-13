"""Adds problems to the F3 track without touching the hand-written ones (see f5_more.py)."""
import os
import author
from author import T, write_problem

HEAD = """
use std::cell::{Cell, RefCell};
use std::ops::{Deref, DerefMut};
"""

TYPES = """
/// A pool of reusable objects, for one thread.
pub struct Pool<T> {
    idle: RefCell<Vec<T>>,
    make: fn() -> T,
    reset: fn(&mut T),
    created: Cell<usize>,
}

/// An object on loan from a pool. Dropping it gives the object back.
pub struct Pooled<'a, T> {
    pool: &'a Pool<T>,
    item: Option<T>,
}
"""

STARTER = HEAD + TYPES + """
impl<T> Pool<T> {
    /// An empty pool. `make` builds a new object when none is idle; `reset` cleans an object as it comes back.
    pub fn new(make: fn() -> T, reset: fn(&mut T)) -> Pool<T> {
        Pool { idle: RefCell::new(Vec::new()), make, reset, created: Cell::new(0) }
    }

    /// Takes an idle object, or makes one.
    pub fn get(&self) -> Pooled<'_, T> {
        self.created.set(self.created.get() + 1);
        Pooled { pool: self, item: Some((self.make)()) }
    }

    /// How many objects are waiting to be reused.
    pub fn idle(&self) -> usize {
        self.idle.borrow().len()
    }

    /// How many objects `make` has built.
    pub fn created(&self) -> usize {
        self.created.get()
    }
}

impl<T> Pooled<'_, T> {
    /// Keeps the object for good: it is not returned to the pool.
    pub fn detach(mut self) -> T {
        self.item.take().unwrap()
    }
}

impl<T> Deref for Pooled<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.item.as_ref().unwrap()
    }
}

impl<T> DerefMut for Pooled<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.item.as_mut().unwrap()
    }
}
"""


def solution(get_body=None, drop_body=None):
    get_body = get_body or """        let item = self.idle.borrow_mut().pop().unwrap_or_else(|| {
            self.created.set(self.created.get() + 1);
            (self.make)()
        });
        Pooled { pool: self, item: Some(item) }"""
    drop_body = drop_body or """        if let Some(mut item) = self.item.take() {
            (self.pool.reset)(&mut item);
            self.pool.idle.borrow_mut().push(item);
        }"""
    return STARTER.replace("""        self.created.set(self.created.get() + 1);
        Pooled { pool: self, item: Some((self.make)()) }""", get_body) + """
impl<T> Drop for Pooled<'_, T> {
    fn drop(&mut self) {
""" + drop_body + """
    }
}
"""


TEST_HEAD = """
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

fn buffer() -> Vec<u8> {
    Vec::with_capacity(64)
}

fn clear(v: &mut Vec<u8>) {
    v.clear();
}

fn keep(_: &mut Vec<u8>) {}

static LIVE: AtomicUsize = AtomicUsize::new(0);

/// Counts how many of its kind are alive.
struct Counted;
impl Counted {
    fn new() -> Counted {
        LIVE.fetch_add(1, SeqCst);
        Counted
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, SeqCst);
    }
}
"""

RANDOM = """
#[test]
fn random_borrowing_matches_a_model() {
    let mut rng = anneal_prelude::Rng::new(9707);
    for _ in 0..200 {
        let pool = Pool::new(buffer, clear);
        let mut held = Vec::new();
        let (mut idle, mut created) = (0usize, 0usize);
        let mut log = Vec::new();
        for _ in 0..rng.int(0, 40) {
            if rng.bool() || held.is_empty() {
                held.push(pool.get());
                if idle > 0 {
                    idle -= 1;
                } else {
                    created += 1;
                }
                log.push("get");
            } else {
                let i = rng.below(held.len());
                drop(held.swap_remove(i));
                idle += 1;
                log.push("drop");
            }
            check!(log.join(", "), (pool.idle(), pool.created()), (idle, created));
        }
    }
}
"""

problem = dict(
    slug="object-pool", title="An object pool that takes its objects back", mode="write", level="hard", stage="arena-and-allocator",
    tags=["object pool", "Drop", "RAII guard", "Deref", "RefCell", "allocation reuse"],
    teaches=["A pool hands out guards, and the guard's `Drop` returns the object: forgetting to return is then impossible, and a panic returns it too.",
             "Reuse beats re-allocation only if the reused object keeps its capacity: reset it with `clear`, not by replacing it.",
             "`Option<T>` inside the guard lets `Drop` and `detach` both take the object out without a double return.",
             "After a warm-up that builds as many objects as are in use at once, taking and returning allocates nothing."],
    statement="""
        A server needs a scratch buffer per request, and allocating one each time is slow. `Pool<T>` keeps idle
        objects for reuse.

        - `get()` returns a guard that holds an idle object, or builds one with `make` if none is idle.
        - Dropping the guard first runs `reset` on the object, then makes it idle again.
        - `detach()` keeps the object for good: it is not returned to the pool.
        - `idle()` is the number of objects waiting, and `created()` is how many times `make` has run.

        The starter builds a new object on every `get` and never takes one back. The tests check the counts, that
        returned buffers come back empty with their capacity, and that after a warm-up the pool allocates nothing.
    """,
    examples=[("get(), drop, get(), drop", "created() == 1, idle() == 1"), ("three guards alive at once, then dropped", "created() == 3, idle() == 3")],
    constraints=["std only, one thread (RefCell and Cell are fine)", "make and reset are plain fn pointers", "the guard borrows the pool"],
    starter=STARTER,
    solution=solution(),
    visible=[
        TEST_HEAD,
        T("a_new_pool_is_empty", "Pool::new", "(p.idle(), p.created())", "(0, 0)", setup="let p = Pool::new(buffer, clear);"),
        T("get_builds_one", "one get", "(p.created(), p.idle(), g.capacity())", "(1, 0, 64)", setup="let p = Pool::new(buffer, clear);\nlet g = p.get();"),
        T("dropping_returns_the_object", "get, drop", "(p.created(), p.idle())", "(1, 1)", setup="let p = Pool::new(buffer, clear);\ndrop(p.get());"),
        T("the_object_is_reused", "100 get-and-drop cycles", "(p.created(), p.idle())", "(1, 1)", setup="let p = Pool::new(buffer, clear);\nfor _ in 0..100 {\n    drop(p.get());\n}"),
        T("returned_buffers_come_back_empty_with_their_capacity", "write 1000 bytes, drop, get again", "(g.len(), g.capacity() >= 1000, p.created())", "(0, true, 1)",
          setup="let p = Pool::new(buffer, clear);\n{\n    let mut g = p.get();\n    g.extend_from_slice(&[7; 1000]);\n}\nlet g = p.get();"),
        T("guards_alive_together_are_distinct_objects", "three guards at once", "(p.created(), p.idle())", "(3, 0)", setup="let p = Pool::new(buffer, clear);\nlet (_a, _b, _c) = (p.get(), p.get(), p.get());"),
        """
        #[test]
        fn after_a_warm_up_nothing_allocates() {
            let p = Pool::new(buffer, clear);
            drop((p.get(), p.get(), p.get(), p.get()));
            let (_, n) = anneal_prelude::allocs(|| {
                for _ in 0..1000 {
                    let (mut a, mut b) = (p.get(), p.get());
                    a.extend_from_slice(&[1; 32]);
                    b.extend_from_slice(&[2; 32]);
                }
            });
            check!("1000 rounds of two buffers after warming up four", (n.count, p.created()), (0, 4));
        }
        """,
    ],
    hidden=[
        TEST_HEAD,
        T("reset_runs_on_return", "a buffer with data comes back cleared", "p.get().len()", "0", setup="let p = Pool::new(buffer, clear);\np.get().push(5);"),
        T("a_pool_with_no_reset_keeps_the_data", "reset that does nothing", "p.get().to_vec()", "vec![5]", setup="let p = Pool::new(buffer, keep);\np.get().push(5);"),
        T("detach_keeps_the_object_out", "detach, then get", "(v.len(), p.idle(), p.created())", "(1, 0, 2)",
          setup="let p = Pool::new(buffer, clear);\nlet mut g = p.get();\ng.push(1);\nlet v = g.detach();\nlet _next = p.get();"),
        T("detach_does_not_reset", "the detached object keeps its data", "v", "vec![9]", setup="let p = Pool::new(buffer, clear);\nlet mut g = p.get();\ng.push(9);\nlet v = g.detach();"),
        T("drop_order_does_not_matter", "three guards dropped in any order", "(p.idle(), p.created())", "(3, 3)",
          setup="let p = Pool::new(buffer, clear);\nlet (a, b, c) = (p.get(), p.get(), p.get());\ndrop(b);\ndrop(c);\ndrop(a);"),
        T("guards_deref_mut", "write through the guard", "(g.len(), g[0])", "(2, 4)", setup="let p = Pool::new(buffer, clear);\nlet mut g = p.get();\ng.push(4);\ng.push(5);"),
        T("a_panic_returns_the_object", "a panic while a guard is alive", "(p.idle(), p.created())", "(1, 1)",
          setup="let p = Pool::new(buffer, clear);\nlet r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {\n    let _g = p.get();\n    panic!(\"boom\");\n}));\nassert!(r.is_err());"),
        """
        #[test]
        fn dropping_the_pool_drops_the_idle_objects_once() {
            LIVE.store(0, SeqCst);
            {
                let p = Pool::new(Counted::new, |_| {});
                let (a, b, c) = (p.get(), p.get(), p.get());
                drop(a);
                drop(b);
                assert_eq!(LIVE.load(SeqCst), 3);
                drop(c);
            }
            check!("3 objects built, pool dropped", LIVE.load(SeqCst), 0);
        }
        """,
        RANDOM,
    ],
    hints=[("approach", "`get` pops from the idle list and only calls `make` when it is empty. The guard owns the object while it is out, and gives it back in its `Drop`."),
           ("rust", "Store the object as `Option<T>` in the guard: `Drop` and `detach` both call `take()`, so whichever runs first leaves `None` for the other. `Deref` and `DerefMut` unwrap it. `self.pool.idle.borrow_mut().push(item)` in `Drop`, after `(self.pool.reset)(&mut item)`."),
           ("edge case", "Count `created` only when `make` runs, not on every `get`. Reset on return, not on `get`, so that a detached object is untouched. After a warm-up the idle list has capacity, so pushes do not allocate.")],
    notes=("""An object pool trades memory for allocation: it keeps objects alive so that the next request finds one ready, with the capacity it grew to. The guard makes returning automatic. A `Drop` that gives the object back runs on every exit, including a panic, so a request that fails halfway cannot leak a buffer.

The pool must not make reuse a bug: `reset` runs on return, so the next user sees an empty buffer, and `detach` is the way out for an object that must outlive the loan. Real pools (`object-pool`, `sharded-slab`, connection pools such as `deadpool`) add thread safety, a maximum size, and a health check on checkout.""", "O(1) per get and per drop", "O(peak objects in use)"),
    follow_up="Make the pool shared across threads. What goes in the lock, how long is it held, and would a per-thread pool with a shared overflow list do better?",
    source="deadpool, r2d2, object-pool, Go's sync.Pool",
    related=["F3", "C1"],
    perf=dict(allocs=True),
    wrong=dict(
        builds_every_time=solution(get_body="""        self.created.set(self.created.get() + 1);
        Pooled { pool: self, item: Some((self.make)()) }"""),
        discards_on_drop=solution(drop_body="        self.item.take();"),
        returns_without_reset=solution(drop_body="""        if let Some(item) = self.item.take() {
            self.pool.idle.borrow_mut().push(item);
        }"""),
    ),
)

if __name__ == "__main__":
    tdir = os.path.join(author.ROOT, "f3-memory-allocation")
    write_problem(tdir, problem, 5)
    print("F3 object-pool written")
