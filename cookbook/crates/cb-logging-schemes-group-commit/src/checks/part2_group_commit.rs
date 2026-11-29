//! Part 2's checks: the group commit table (throughput printed, never asserted), batching proved with the device
//! held busy, injected device crashes (every ACKNOWLEDGED commit is durable) and the asynchronous-commit window.

use std::collections::HashSet;
use std::time::Duration;

use crate::group_commit::{Device, GroupLog, Mode, run_commits};

/// Proof of batching that no schedule can break: keep the device busy (hold its lock) until all `n` committers have
/// appended. At most one leader got in before that, with whatever had arrived; everyone else must share the next fsync.
fn check_batching_deterministically(n: u64) {
    let dev = Device::new(Duration::ZERO, None, false);
    let gl = GroupLog::new(&dev, Duration::ZERO);
    std::thread::scope(|s| {
        let busy = dev.inner.lock().unwrap();
        for tx in 0..n {
            let gl = &gl;
            s.spawn(move || gl.commit(tx).unwrap());
        }
        while gl.st.lock().unwrap().appended < n {
            std::thread::yield_now();
        }
        drop(busy);
    });
    let (mut durable, fsyncs) = dev.snapshot();
    durable.sort();
    assert_eq!(
        durable,
        (0..n).collect::<Vec<_>>(),
        "every commit is durable"
    );
    assert!(
        (1..=2).contains(&fsyncs),
        "{n} commits that queued behind a busy device need at most 2 fsyncs, got {fsyncs}"
    );
    println!(
        "   device held busy while {n} transactions commit: {fsyncs} fsync(s) made all of them durable"
    );
}

pub fn group_commit_demo() {
    println!("-- group commit: simulated fsync = 1 ms, 40 commits per thread");
    println!(
        "   {:<22}{:>8}{:>9}{:>8}{:>14}{:>14}",
        "mode", "threads", "commits", "fsyncs", "commits/s", "avg latency ms"
    );
    let cost = Duration::from_millis(1);
    let (mut base8, mut group8) = (0.0, 0.0);
    for threads in [1u64, 2, 4, 8, 16] {
        for (name, mode) in [
            ("fsync per commit", Mode::PerCommit),
            ("group commit", Mode::Group(Duration::ZERO)),
            (
                "group + 300us delay",
                Mode::Group(Duration::from_micros(300)),
            ),
        ] {
            let r = run_commits(mode, threads, 40, cost, None, false);
            let n = r.acked.len() as f64;
            let tput = n / r.elapsed.as_secs_f64();
            println!(
                "   {name:<22}{threads:>8}{:>9}{:>8}{tput:>14.0}{:>14.2}",
                r.acked.len(),
                r.fsyncs,
                r.total_latency.as_secs_f64() * 1000.0 / n
            );
            assert_eq!(r.acked.len() as u64, threads * 40);
            assert_eq!(
                r.acked.iter().collect::<HashSet<_>>(),
                r.durable.iter().collect::<HashSet<_>>(),
                "without crashes everything acked is durable"
            );
            if threads == 8 && mode == Mode::PerCommit {
                base8 = tput;
                assert_eq!(r.fsyncs, 320);
            }
            if threads == 8 && mode == Mode::Group(Duration::ZERO) {
                group8 = tput;
            }
            if let Mode::Group(_) = mode {
                // How much sharing a free run achieves depends on the scheduler: only the always-true bound is asserted.
                assert!(
                    r.fsyncs <= threads * 40,
                    "a batch never costs more than one fsync per commit"
                );
            }
        }
    }
    // Wall-clock throughput is machine dependent (a loaded box can invert it), so it is printed, never asserted.
    check_batching_deterministically(8);
    println!(
        "   at 8 threads: group commit {:.1}x the throughput of one fsync per commit",
        group8 / base8
    );
}

pub fn crash_injection() {
    println!("-- injected device crashes: every ACKNOWLEDGED commit must be durable");
    let (mut runs, mut crashed_runs, mut lost_unacked, mut total_acked) = (0, 0, 0, 0);
    for keep in [false, true] {
        for crash_at in 1..=8u64 {
            for mode in [Mode::PerCommit, Mode::Group(Duration::ZERO)] {
                let r = run_commits(mode, 4, 8, Duration::from_micros(150), Some(crash_at), keep);
                let durable: HashSet<u64> = r.durable.iter().copied().collect();
                assert!(
                    r.acked.iter().all(|a| durable.contains(a)),
                    "acked commit missing from the durable log (keep={keep}, crash at fsync {crash_at})"
                );
                assert_eq!(durable.len(), r.durable.len(), "no record written twice");
                runs += 1;
                crashed_runs += (r.acked.len() < 32) as u32;
                lost_unacked += r.durable.len() - r.acked.len();
                total_acked += r.acked.len();
            }
        }
    }
    println!(
        "   {runs} runs ({crashed_runs} lost commits to the crash), {total_acked} acknowledged commits all durable, {lost_unacked} durable-but-unacknowledged (allowed: the client just retries or checks)"
    );
    assert!(crashed_runs > 0 && lost_unacked > 0);
}

/// Deterministic model of asynchronous commit: acknowledge immediately, a background flusher persists every few commits.
pub fn async_commit_demo() {
    println!("-- asynchronous commit: acknowledged before durable");
    let mut durable: Vec<u32> = vec![];
    let mut volatile: Vec<u32> = vec![];
    let mut acked: Vec<u32> = vec![];
    for tx in 1..=10 {
        volatile.push(tx);
        acked.push(tx); // ack right away
        if tx == 6 {
            durable.append(&mut volatile); // the periodic flusher ran once, after commit 6
        }
    }
    // crash now: volatile is lost
    let lost: Vec<u32> = acked
        .iter()
        .copied()
        .filter(|t| !durable.contains(t))
        .collect();
    println!(
        "   acknowledged {}, durable {}, lost after a crash = {:?} (durability window; the database stays consistent, a PREFIX survives)",
        acked.len(),
        durable.len(),
        lost
    );
    assert_eq!(lost, vec![7, 8, 9, 10]);
    assert!(
        durable.iter().zip(1..).all(|(&d, i)| d == i),
        "what survives is a prefix of the commit order"
    );
    println!(
        "   synchronous / group commit: window = 0 by construction (see the crash injection above)"
    );
}
