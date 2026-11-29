//! The scenarios the binary runs, one public function each. `cargo test` runs each one as a test (`tests/checks.rs`).
//! Each prints what it shows, as the single file did, and panics with a message when an invariant or a promise fails.
//!
//! First the annotated timeline: a calm network (seed 11) and a trace of every step. Then random schedules: a chaos
//! phase (crashes, restarts, partitions, loss, client load), then a stable phase with a live majority, where liveness
//! is checked. The same schedules with a deliberately broken voter show the checker has teeth.

use crate::protocol::{Cmd, Role};
use crate::sim::Sim;
use crate::world::{Ev, Net, Rng, Stats};
use crate::{MAJ, N};

// The annotated timeline: cold start, writes, failover, catch-up, then log repair after a partition.

fn commit_all(s: &mut Sim, keys: std::ops::Range<u32>, base: u32) -> Result<(), String> {
    for k in keys {
        s.propose(Cmd::Put(k, base + k))
            .ok_or("no leader to propose to")?;
        s.run_until(s.now + 30)?;
    }
    Ok(())
}

fn timeline() -> Result<(), String> {
    let mut s = Sim::new(11, Net::calm());
    s.trace = true;
    println!(
        "--- phase 1: cold start. Everyone is a follower; the first timeout starts an election"
    );
    s.run_until(800)?;
    let l1 = s.leader().ok_or("no leader")?;
    println!("--- phase 2: clients write three keys through leader {l1}");
    commit_all(&mut s, 0..3, 100)?;
    s.run_until(s.now + 200)?;
    assert!(
        (0..N).all(|i| s.nodes[i].kv.len() == 3),
        "all five nodes applied the three writes"
    );

    println!("--- phase 3: crash leader {l1}: followers time out and elect a successor (failover)");
    let t1 = s.nodes[l1].p.term;
    s.crash(l1);
    s.run_until(s.now + 800)?;
    let l2 = s.leader().ok_or("no failover leader")?;
    assert!(
        l2 != l1 && s.nodes[l2].p.term > t1,
        "failover elected a different leader in a higher term"
    );
    commit_all(&mut s, 3..5, 100)?;
    s.run_until(s.now + 200)?;
    println!("--- phase 4: old leader {l1} restarts, catches up from its disk state");
    s.restart(l1);
    s.run_until(s.now + 600)?;
    assert_eq!(
        s.nodes[l1].kv, s.nodes[l2].kv,
        "restarted node rebuilt the same state machine"
    );
    assert_eq!(s.nodes[l1].kv.len(), 5);

    println!(
        "--- phase 5: partition leader {l2} away WITH uncommitted writes, then heal: log repair"
    );
    s.isolate(l2);
    for k in 0..3 {
        s.propose(Cmd::Put(900 + k, 666)).ok_or("isolated leader")?; // goes to l2: cannot reach a majority
    }
    s.run_until(s.now + 900)?;
    let l3 = (0..N)
        .find(|&i| i != l2 && s.nodes[i].role == Role::Leader)
        .ok_or("majority side elected no leader")?;
    println!(
        "  (isolated old leader {l2} holds {} entries, 3 never committed; new leader {l3} has term {})",
        s.nodes[l2].last_index(),
        s.nodes[l3].p.term
    );
    commit_all(&mut s, 5..7, 100)?;
    s.run_until(s.now + 300)?;
    s.group = [0; N];
    println!("--- healing: the stale leader {l2} meets a higher term");
    s.run_until(s.now + 800)?;
    let lead = s.leader().ok_or("no leader after heal")?;
    for i in 0..N {
        assert_eq!(
            s.nodes[i].p.log, s.nodes[lead].p.log,
            "node {i} log converged to the leader's"
        );
        assert!(
            !s.nodes[i].kv.contains_key(&900),
            "the stale uncommitted writes must never take effect"
        );
        assert_eq!(s.nodes[i].kv.len(), 7);
    }
    println!(
        "  result: all {N} logs identical ({} entries); old leader {l2}'s 3 uncommitted writes discarded; 0 violations in {} checks",
        s.nodes[lead].last_index(),
        s.chk.checks
    );
    Ok(())
}

/// Run the annotated timeline and print its trace.
pub fn annotated_timeline() {
    timeline().expect("timeline scenario");
}

// Random schedules, then the same schedules with a broken voter.

struct Outcome {
    events: u64,
    checks: u64,
    committed: usize,
    stats: Stats,
}

/// Chaos phase (crashes, restarts, partitions, loss, client load) then a stable phase with a live majority.
fn run_schedule(seed: u64, bug: bool, check_liveness: bool) -> Result<Outcome, String> {
    let mut s = Sim::new(seed, Net::lossy());
    s.bug_ignore_log_check = bug;
    let mut plan = Rng::new(seed ^ 0xABCD_EF01);
    const CHAOS_END: u64 = 4000;
    for _ in 0..plan.range(3, 9) {
        let (node, t) = (plan.below(N as u64) as usize, plan.range(100, 3300));
        s.schedule(t, Ev::Crash(node));
        s.schedule(t + plan.range(100, 600), Ev::Restart(node));
    }
    for _ in 0..plan.range(1, 5) {
        let t = plan.range(100, 3000);
        let g: [u8; N] = std::array::from_fn(|_| plan.below(2) as u8);
        s.schedule(t, Ev::Partition(g));
        s.schedule(t + plan.range(200, 1000), Ev::Partition([0; N]));
    }
    for k in 0..90u32 {
        s.schedule(100 + 40 * k as u64, Ev::Propose(Cmd::Put(k % 7, k)));
    }
    let down: Vec<usize> = (0..plan.below(3) as usize)
        .map(|j| (j * 2 + plan.below(2) as usize) % N)
        .collect();
    s.schedule(CHAOS_END, Ev::Stabilize { down: down.clone() });
    s.run_until(CHAOS_END + 3000)?;
    if check_liveness {
        liveness(&mut s, &down)?;
    }
    Ok(Outcome {
        events: s.stats.events,
        checks: s.chk.checks,
        committed: s.chk.committed.len(),
        stats: s.stats.clone(),
    })
}

/// With a stable live majority a leader emerges and NEW proposals commit on every live node.
fn liveness(s: &mut Sim, down: &[usize]) -> Result<(), String> {
    let live: Vec<usize> = (0..N).filter(|i| !down.contains(i)).collect();
    assert!(
        live.len() >= MAJ,
        "liveness is only promised with a live majority"
    );
    let Some(l) = s.leader() else {
        return Err("LIVENESS: no leader 3s after stabilisation".into());
    };
    let term = s.nodes[l].p.term;
    if live.iter().any(|&i| s.nodes[i].p.term != term) {
        return Err("LIVENESS: live nodes disagree on the term after 3s".into());
    }
    for i in 0..5u32 {
        let mut done = false;
        for attempt in 0..8u32 {
            let cmd = Cmd::Put(1000 + i, attempt);
            if s.propose(cmd.clone()).is_none() {
                s.run_until(s.now + 400)?;
                continue;
            }
            s.run_until(s.now + 500)?;
            if s.chk.committed.iter().any(|e| e.cmd == cmd) {
                done = true;
                break;
            }
        }
        if !done {
            return Err(format!("LIVENESS: proposal {i} never committed"));
        }
    }
    s.run_until(s.now + 500)?;
    for &i in &live {
        for k in 0..5u32 {
            if !s.nodes[i].kv.contains_key(&(1000 + k)) {
                return Err(format!(
                    "LIVENESS: live node {i} did not apply proposal {k}"
                ));
            }
        }
    }
    Ok(())
}

/// 500 random chaos schedules: crashes, partitions, 10% loss, 5% duplication, stragglers, invariants after EVERY event.
/// Prints the totals.
pub fn chaos_schedules() {
    let mut tot = (0u64, 0u64, 0usize, Stats::default());
    for seed in 0..500u64 {
        let o = run_schedule(seed, false, true).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        let st = &mut tot.3;
        tot.0 += o.events;
        tot.1 += o.checks;
        tot.2 += o.committed;
        st.sent += o.stats.sent;
        st.dropped += o.stats.dropped;
        st.duplicated += o.stats.duplicated;
        st.leaders_elected += o.stats.leaders_elected;
        st.crashes += o.stats.crashes;
        st.max_term = st.max_term.max(o.stats.max_term);
    }
    let (events, checks, committed, st) = tot;
    println!(
        "  500/500 schedules: safety held and, with a stable majority, a leader emerged and 5 new proposals committed on every live node"
    );
    println!(
        "  {events} events, {checks} full invariant checks; {} messages ({} dropped, {} duplicated); {} crashes; {} elections won; highest term {}",
        st.sent, st.dropped, st.duplicated, st.crashes, st.leaders_elected, st.max_term
    );
    println!(
        "  committed entries across all schedules: {committed} (avg {:.1} per schedule)",
        committed as f64 / 500.0
    );
}

/// The same 500 schedules with a voter that skips the "candidate log up to date" check: the checker must flag some.
pub fn broken_voter_is_caught() {
    let mut caught = 0;
    let mut first = None;
    for seed in 0..500u64 {
        if let Err(e) = run_schedule(seed, true, false) {
            caught += 1;
            first.get_or_insert((seed, e));
        }
    }
    assert!(caught > 0, "the checker must detect the broken voting rule");
    let (seed, e) = first.unwrap();
    println!("  checker flagged {caught}/500 schedules; first: seed {seed}: {e}");
    println!("  (so the 500 clean runs above are evidence, not an artefact of a blind checker)");
}
