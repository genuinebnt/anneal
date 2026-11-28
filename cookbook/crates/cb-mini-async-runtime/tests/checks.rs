//! Every check of the runtime, one test each. The checks live in `src/checks/`, because the demo binary runs them too
//! before it prints its table. They are the same checks in the same words: each panics with a message that says what
//! went wrong.
//!
//! Tests run in parallel by default, but these share global counters: live tasks, live runtime threads, and the
//! exact thread count that `dropping_a_runtime_joins_all_its_threads` checks. So each test takes one lock first, and
//! after its check it proves that nothing is left alive, as the binary does once at the end.

use std::sync::{Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

use mini_async_runtime::checks::{self, Report};
use mini_async_runtime::{live_tasks, live_threads, poll_violations};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn run(check: fn(&mut Report), row: &str) {
    static QUIET: Once = Once::new();
    QUIET.call_once(checks::quiet_expected_panics);
    // a failed check poisons the lock; the next test may still run
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut rep = Report::default();
    check(&mut rep);
    let names: Vec<&str> = rep.rows().iter().map(|(name, _)| *name).collect();
    assert_eq!(names, [row], "each check adds its one row");
    assert_eq!(
        poll_violations(),
        0,
        "a task was polled by two threads at once"
    );
    // A plain thread that a check started may still be finishing, with a waker in hand. Give it time to let go.
    let t0 = Instant::now();
    while (live_tasks(), live_threads()) != (0, 0) && t0.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(live_tasks(), 0, "leaked tasks");
    assert_eq!(live_threads(), 0, "leaked runtime threads");
}

#[test]
fn the_joiner_hears_of_the_end_only_after_the_future_is_destroyed() {
    run(checks::t_join_after_cleanup, "join after cleanup");
}

#[test]
fn panics_from_destructors_never_reach_the_executor() {
    run(checks::t_panicking_destructors, "panicking destructors");
}

#[test]
fn shutdown_destroys_waiting_sleeping_yielding_and_late_tasks() {
    run(checks::t_shutdown_strands_nothing, "shutdown");
}

#[test]
fn two_operations_can_wait_on_one_socket() {
    run(checks::t_two_waiters, "two waiters, one socket");
}

#[test]
fn dropped_sleeps_leave_the_timer() {
    run(checks::t_cancelled_timers, "cancelled timers");
}

#[test]
fn advancing_the_manual_clock_wakes_sleepers() {
    run(checks::t_manual_advance_wakes, "manual clock");
}

#[test]
fn a_yield_loop_cannot_starve_the_timer() {
    run(
        checks::t_yielding_cannot_starve_timers,
        "yield loop vs timer",
    );
}

#[test]
fn a_worker_that_slept_during_a_batch_move_is_woken() {
    run(checks::t_batch_wake, "batch wake-up");
}

#[test]
fn a_dropped_receiver_destroys_the_queued_values() {
    run(
        checks::t_dropped_receiver_drops_the_queue,
        "dropped receiver",
    );
}

#[test]
fn replacing_a_waker_cannot_deadlock_the_channel() {
    run(checks::t_wakers_dropped_outside_locks, "wakers and locks");
}

#[test]
fn a_wake_publishes_to_the_next_poll() {
    run(checks::t_wake_publishes, "wake publishes");
}

#[test]
fn block_on_sees_what_both_wakers_published() {
    run(checks::t_root_wake_publishes, "root wake publishes");
}

#[test]
fn a_hundred_thousand_tiny_tasks_each_run_once() {
    run(checks::t_100k_tasks, "100k tiny tasks");
}

#[test]
fn idle_workers_steal_from_a_busy_one() {
    run(checks::t_work_stealing, "work stealing");
}

#[test]
fn hammered_wakes_lose_nothing_and_never_poll_twice_at_once() {
    run(checks::t_wake_hazards, "wake hazards");
}

#[test]
fn yield_now_round_robins() {
    run(checks::t_yield_order, "yield_now fairness");
}

#[test]
fn timers_fire_in_deadline_order_on_a_manual_clock() {
    run(checks::t_timers_manual, "timers (manual clock)");
}

#[test]
fn no_timer_fires_early_on_a_real_clock() {
    run(checks::t_timers_real, "timers (real clock)");
}

#[test]
fn timeout_and_select_drop_the_loser_and_run_its_destructors() {
    run(checks::t_timeout_cancel, "timeout/select cancel");
}

#[test]
fn panics_and_aborts_end_tasks_but_not_workers() {
    run(checks::t_panic_abort, "panic + abort");
}

#[test]
fn channels_semaphore_notify_and_combinators_work() {
    run(checks::t_sync, "sync primitives");
}

#[test]
fn an_echo_server_serves_twenty_clients() {
    run(checks::t_echo, "echo server (mio)");
}

#[test]
fn five_programs_give_the_same_results_on_tokio() {
    run(checks::t_differential, "differential vs tokio");
}

#[test]
fn dropping_a_runtime_joins_all_its_threads() {
    run(checks::t_shutdown, "clean shutdown");
}
