//! The demo: runs every check (the same ones `cargo test` runs) and prints one row for each, then proves that no task
//! and no runtime thread is left alive.   Run: cargo run --release -p cb-mini-async-runtime

use mini_async_runtime::checks::{self, Report};
use mini_async_runtime::{live_tasks, live_threads, poll_violations, total_polls};

fn main() {
    checks::quiet_expected_panics();
    let mut rep = Report::default();
    println!("c09 mini async runtime");
    if cfg!(miri) {
        // Miri has no mio on every host, and these are the checks that need its weak memory model
        checks::t_wake_publishes(&mut rep);
        checks::t_root_wake_publishes(&mut rep);
        for (name, detail) in rep.rows() {
            println!("{name:<24} | {detail}");
        }
        return;
    }
    checks::t_join_after_cleanup(&mut rep);
    checks::t_panicking_destructors(&mut rep);
    checks::t_shutdown_strands_nothing(&mut rep);
    checks::t_two_waiters(&mut rep);
    checks::t_cancelled_timers(&mut rep);
    checks::t_manual_advance_wakes(&mut rep);
    checks::t_yielding_cannot_starve_timers(&mut rep);
    checks::t_batch_wake(&mut rep);
    checks::t_dropped_receiver_drops_the_queue(&mut rep);
    checks::t_wakers_dropped_outside_locks(&mut rep);
    checks::t_wake_publishes(&mut rep);
    checks::t_root_wake_publishes(&mut rep);
    checks::t_100k_tasks(&mut rep);
    checks::t_work_stealing(&mut rep);
    checks::t_wake_hazards(&mut rep);
    checks::t_yield_order(&mut rep);
    checks::t_timers_manual(&mut rep);
    checks::t_timers_real(&mut rep);
    checks::t_timeout_cancel(&mut rep);
    checks::t_panic_abort(&mut rep);
    checks::t_sync(&mut rep);
    checks::t_echo(&mut rep);
    checks::t_differential(&mut rep);
    checks::t_shutdown(&mut rep);
    let _ = std::panic::take_hook();

    assert_eq!(poll_violations(), 0, "a task was polled concurrently");
    assert_eq!(live_tasks(), 0, "leaked tasks");
    assert_eq!(live_threads(), 0, "leaked threads");
    println!("\n{:<24} | result", "check");
    println!("{:-<24}-+-{:-<90}", "", "");
    for (name, detail) in rep.rows() {
        println!("{name:<24} | {detail}");
    }
    println!(
        "\ntotal task polls {}, concurrent-poll violations {}, live tasks {}, live threads {}",
        total_polls(),
        poll_violations(),
        live_tasks(),
        live_threads()
    );
    println!("ALL CHECKS PASSED");
}
