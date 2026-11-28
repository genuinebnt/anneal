//! CAPSTONE 09 (async): a miniature tokio: tasks, work-stealing scheduler, timer driver, sync primitives, mio reactor
//! LEVEL: capstone
//! Use in: understanding what tokio/smol do under `#[tokio::main]`; debugging lost wakeups, starvation, cancellation bugs.   Run: cargo run --release -p cb-mini-async-runtime
//!
//! ARCHITECTURE
//! ```text
//!   user futures ──spawn──▶ Arc<Task>{state, Mutex<Option<BoxFuture>>} ──▶ JoinHandle<T> (slot + waker)
//!                                   │ wake() = CAS state machine, schedules at most once
//!                                   ▼
//!   ┌──────────── Scheduler trait ───────────────┐      ┌───── Timer (BTreeMap<(deadline,seq)>) ─────┐
//!   │ LocalQueue (VecDeque, block_on drives it)  │      │ Clock: Real(Instant) | Manual(AtomicU64)   │
//!   │ MtShared: Injector + N x (Worker, Stealer) │◀wake─│ driver thread sleeps until next deadline   │
//!   │   idle workers park on Condvar             │      └────────────────────────────────────────────┘
//!   └────────────────────────────────────────────┘      ┌───── Reactor (mio::Poll thread) ───────────┐
//!         worker i: local.pop → injector → steal ◀──wake─│ token → IoState{epoch, wakers} x2 (r/w)    │
//!                                                        └────────────────────────────────────────────┘
//! ```
//! WHAT: one file (runtime first, its checks after it) that reproduces the moving parts of an async runtime using only `Future`/`Waker`/`Wake`, crossbeam
//! deques, parking_lot and mio. No `unsafe` is needed at all: `Wake` for `Arc<Task>` replaces the raw-vtable waker and
//! `Pin<Box<..>>` replaces pin projections.
//! WHY: every `.await` bottoms out in "store my waker somewhere, return Pending, someone calls wake()". Building the
//! somewhere (timer queue, reactor, channel slot, join slot) shows why wakeups get lost and why cancellation is "drop".
//! HOW (the hazards the tests target):
//!  * Task state machine IDLE -> SCHEDULED -> RUNNING -> (NOTIFIED) -> IDLE | COMPLETE. LOST WAKEUP: if `wake` ignored a
//!    RUNNING task and the poll then returned Pending, the event that woke us would be forgotten forever; instead a wake
//!    during RUNNING sets NOTIFIED and the poller re-schedules after Pending. DOUBLE SCHEDULE: two threads waking an IDLE
//!    task must not both enqueue it (two workers would poll the same future concurrently: UB in real runtimes, a data
//!    race here); only the CAS winner of IDLE->SCHEDULED enqueues. A `polling` flag asserts exclusivity at run time.
//!  * MEMORY ORDER: every wake writes the state, also when the task is already queued. A wake that only read it would
//!    publish nothing, and the run could miss data the waker had stored without a lock. Every later write of the state is
//!    a read-modify-write, so no plain store cuts that chain. The root wakers of `block_on` do the same with a swap.
//!  * Wakers are stored BEFORE re-checking the condition (timer fired? epoch changed? queue empty?), the standard
//!    register-then-recheck pattern that closes the race between "check" and "park".
//!  * SLEEPING WORKERS have no timeout. While a worker moves a batch from one queue to another, the tasks are in neither,
//!    so another worker can look, see nothing and sleep after their wake-ups are used up. So a worker that takes a task
//!    and still sees queued work wakes one more.
//!  * ORDER OF AN ENDING: the future is destroyed first, then the `JoinHandle` hears of it. A panic in its destructor
//!    (or in dropping an output nobody wants) is caught and does not reach the worker.
//!  * SHUTDOWN: each executor keeps a list of its live tasks (weak references). Dropping it refuses new work, stops the
//!    threads after the polls in progress, then destroys every remaining future. A waiting task is in no queue, and
//!    task -> future -> waker -> task would keep it alive for ever. Spawning later destroys the future unpolled.
//!    Limits: do not drop a runtime from one of its own tasks, and sockets used outside it afterwards get no more events.
//!  * Edge-triggered IO: mio reports readiness once per transition, so the reactor bumps an epoch counter and wakes; the
//!    consumer always TRIES the syscall first and only on WouldBlock registers a waker and re-checks the epoch. Several
//!    tasks may wait for one direction (two `accept` calls): each has its own entry, removed when its future is dropped.
//!  * Cancellation = dropping the future (destructors run); `abort()` just marks the task so its next run drops it.
//!  * Cancellation safety: `select2`/`timeout` drop the loser. That is only safe for futures that lose no data when
//!    dropped mid-await: `mpsc::recv`, `Notify::notified`, `Sleep` are safe; a half-finished `write_all` is NOT (a prefix
//!    was already written), and `send` hands the value back inside the error only if it was never enqueued.
//!  * Simpler than tokio: `Notify` keeps one flag, so two `notify_one` calls that arrive before either waiter runs release
//!    only one waiter (tokio picks a waiter per call). `Semaphore` and `mpsc` wake every waiter and are not fair.
//! TESTING: `cargo run --release -p cb-mini-async-runtime` runs the checks. The memory-order checks can only fail on a
//! model of weak memory: `MIRIFLAGS=-Zmiri-seed=0 cargo +nightly miri run -p cb-mini-async-runtime` runs just those.
//!    No check fails without the swap that re-queues a task after a wake during its poll.
//! COMMON USES: tokio (multi-thread work-stealing scheduler, mio-backed IO driver, hierarchical timer wheel, `JoinHandle`,
//! oneshot/mpsc/Notify/Semaphore), async-std and smol (global executor + `async-io` reactor, `smol::block_on`),
//! embassy (no_std executor with static tasks and an interrupt-driven timer queue instead of threads).
//! Read: https://tokio.rs/blog/2019-10-scheduler , https://github.com/smol-rs/smol , https://rust-lang.github.io/async-book/

// Read the modules in this order. The runtime's parts come first: counters, then task and join (what a spawned future
// becomes), timer and reactor (the two drivers that wake tasks), context (which runtime is current), and the two
// executors, local and multi_thread. After them come what a task awaits: time, combinators, sync and net. The checks
// come last. Each module uses only the ones before it.
mod combinators; // yield_now, join2, join_all, select2
mod context; // the current runtime, in a thread local
mod counters; // what the checks count: polls, live tasks, live threads
mod join; // Harness and JoinHandle: how a task ends
mod local; // the single-threaded executor
mod multi_thread; // the work-stealing executor
mod net; // TcpListener and TcpStream on the reactor
mod reactor; // the mio thread and the waiting lists
mod sync; // oneshot, mpsc, Semaphore, Notify
mod task; // the task and its state machine
mod time; // sleep, timeout, interval
mod timer; // clocks and deadlines

pub mod checks;

// The public API is the runtime itself, in tokio's shape: two runtimes, spawn and join, time, the sync primitives,
// the combinators and TCP. The internals (tasks, the timer, the reactor, the schedulers) stay inside the crate.
pub use combinators::{
    Either, Join2, JoinAll, Select2, YieldNow, join_all, join2, select2, yield_now,
};
pub use context::spawn;
pub use counters::{live_tasks, live_threads, poll_violations, total_polls};
pub use join::{JoinError, JoinHandle};
pub use local::LocalRuntime;
pub use multi_thread::Runtime;
pub use net::{TcpListener, TcpStream};
pub use sync::mpsc::{MpscReceiver, MpscSender, mpsc_channel};
pub use sync::oneshot::{OsReceiver, OsSender, RecvError, oneshot};
pub use sync::semaphore::{Notify, Permit, Semaphore};
pub use time::{Elapsed, Interval, Sleep, Timeout, interval, now_ns, sleep, sleep_until, timeout};
pub use timer::Clock;
