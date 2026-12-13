//! The scenarios the binary runs, one public function each. `cargo test` runs each one as a test (`tests/checks.rs`).
//! Each prints what it shows, as the single file did, and panics with a message when a safety or liveness promise fails.
//!
//! Part 1: random chaos schedules for each proposer policy, acceptors with amnesia (the checker must catch them), the
//! classic dueling-proposer livelock as an exact script, and how much churn each policy causes. Part 2: a scripted
//! Multi-Paxos run (a stable leader's message costs, then a leader that dies with partially replicated slots and the
//! successor's recovery), and 400 random chaos schedules with a liveness check after calm.

use std::collections::BTreeSet;

use crate::multi::{Ev2, Multi, NR};
use crate::roles::{Acceptor, Msg, NA, NP, Policy};
use crate::sched::{CALM, LOSSY, Rng};
use crate::single::{Ev, Single};
use crate::{Ballot, NOOP, Val, ballot};

// Part 1: single-decree Paxos.

/// Random schedule: proposers start at random times, nodes crash and restart, then the network calms down.
fn chaos_single(seed: u64, policy: Policy, amnesia: bool) -> Result<Single, String> {
    let mut sim = Single::new(seed, LOSSY, policy);
    sim.amnesia = amnesia;
    let mut plan = Rng::new(seed ^ 0x5151);
    for p in 0..NP {
        let t = if policy == Policy::Leader && p > 0 {
            1500 + plan.range(0, 100)
        } else {
            plan.range(0, 200)
        };
        sim.s.at(t, Ev::Start(p));
    }
    for _ in 0..plan.range(2, 9) {
        let (who, t) = (plan.below((NA + NP) as u64) as usize, plan.range(5, 1500));
        sim.s.at(t, Ev::Crash(who));
        sim.s.at(t + plan.range(10, 300), Ev::Restart(who));
    }
    sim.s.at(2500, Ev::Calm);
    sim.run(6000)?;
    Ok(sim)
}

/// The classic livelock as an exact script on the acceptor state machines (no network, no randomness).
pub fn scripted_livelock() {
    let mut acc: Vec<Acceptor> = (0..3)
        .map(|_| Acceptor {
            up: true,
            ..Default::default()
        })
        .collect();
    let mut round = [0u64; 2];
    let mut cur = [0 as Ballot; 2];
    let prepare =
        |acc: &mut Vec<Acceptor>, p: usize, round: &mut [u64; 2], cur: &mut [Ballot; 2]| {
            round[p] = round[0].max(round[1]) + 1;
            cur[p] = ballot(round[p], p);
            for a in acc.iter_mut() {
                assert!(matches!(a.on_prepare(cur[p]), Msg::Promise { .. }));
            }
        };
    prepare(&mut acc, 0, &mut round, &mut cur);
    prepare(&mut acc, 1, &mut round, &mut cur);
    const DUELS: usize = 1000;
    for i in 0..DUELS {
        let p = i % 2; // p's accept arrives after the rival's higher prepare: rejected everywhere
        for a in acc.iter_mut() {
            assert!(matches!(
                a.on_accept(cur[p], 100 + p as Val),
                Msg::Nack { .. }
            ));
        }
        prepare(&mut acc, p, &mut round, &mut cur);
    }
    assert!(
        acc.iter().all(|a| a.accepted.is_none()),
        "no acceptor ever accepted anything: nothing can be chosen"
    );
    println!(
        "  scripted duel: {DUELS} alternating prepare/accept rounds, ballots up to round {}, acceptors that accepted anything: 0",
        round[0].max(round[1])
    );
}

/// With real jitter a nack-driven duel usually desynchronises by itself; this measures how much churn each policy causes.
pub fn contention_stats() {
    println!(
        "  simulated contention: 3 proposers all start at t=0, jittery calm network, 300 seeds each"
    );
    for policy in [Policy::Eager, Policy::Backoff, Policy::Leader] {
        let (mut ballots, mut worst, mut time) = (0, 0, 0);
        for seed in 0..300u64 {
            let mut sim = Single::new(seed, CALM, policy);
            sim.s.at(0, Ev::Start(0));
            for p in 1..NP {
                sim.s.at(
                    if policy == Policy::Leader { 2000 } else { 0 },
                    Ev::Start(p),
                );
            }
            sim.run(5000).expect("safety");
            assert!(sim.chk.chosen.is_some(), "{policy:?} seed {seed} undecided");
            ballots += sim.ballots_started;
            worst = worst.max(sim.ballots_started);
            time += sim.decided_at;
            if policy == Policy::Leader {
                assert_eq!(
                    sim.ballots_started, 1,
                    "a lone proposer needs exactly one ballot"
                );
            }
        }
        println!(
            "    {policy:?}: avg {:.1} ballots started (worst {worst}), avg decision time {:.0}ms",
            ballots as f64 / 300.0,
            time as f64 / 300.0
        );
    }
}

/// 5000 random schedules (15% loss, 10% duplication, stragglers, crashes with persistent state): always safe, and with
/// back-off or a distinguished proposer every proposer learns the value once the network calms down.
pub fn single_chaos() {
    println!(
        "-- 5000 random schedules (15% loss, 10% duplication, stragglers, proposer and acceptor crashes with persistent state)"
    );
    let (mut decided, mut chosen_vals) = ([0u32; 3], BTreeSet::new());
    for seed in 0..5000u64 {
        let policy = [Policy::Eager, Policy::Backoff, Policy::Leader][(seed % 3) as usize];
        let sim = chaos_single(seed, policy, false)
            .unwrap_or_else(|e| panic!("seed {seed} {policy:?}: {e}"));
        if let Some(v) = sim.chk.chosen {
            decided[(seed % 3) as usize] += 1;
            chosen_vals.insert(v);
        }
        // After a calm period, back-off and the distinguished proposer must have chosen a value for everyone.
        if policy != Policy::Eager {
            assert!(
                sim.chk.chosen.is_some()
                    && sim.props.iter().all(|p| p.learner.chosen == sim.chk.chosen),
                "seed {seed}: liveness"
            );
        }
    }
    println!(
        "  5000/5000 schedules safe (never two chosen values, a chosen value never changed, all learners agreed)"
    );
    println!(
        "  decided within 6s: eager {}/1667, back-off {}/1667 (all), leader {}/1666 (all); values chosen across runs: {:?}",
        decided[0], decided[1], decided[2], chosen_vals
    );
}

/// Acceptors WITHOUT stable storage (amnesia on crash): the checker must catch two chosen values in some schedule.
pub fn amnesia_is_caught() {
    println!("-- teeth: acceptors WITHOUT stable storage (amnesia on crash) must be caught");
    let errs: Vec<String> = (0..3000u64)
        .filter_map(|s| chaos_single(s, Policy::Backoff, true).err())
        .collect();
    let (caught, first) = (errs.len(), errs.first().cloned().unwrap_or_default());
    println!("  {caught}/3000 schedules violated safety; first: {first}");
    assert!(caught > 0, "forgetting accepted state must be detectable");
}

// Part 2: Multi-Paxos.

fn scripted_multi() -> Result<(), String> {
    let mut m = Multi::new(5, CALM);
    m.trace = true;
    m.retransmit = false; // the script controls exactly which Accepts arrive
    println!("-- stable leader: phase 1 once, then one round trip per command");
    m.run(1000)?;
    let l = m.leader().ok_or("no leader")?;
    let (p0, a0) = (m.prepares, m.accepts);
    for c in 101..=105 {
        m.s.at(m.s.now + 1, Ev2::Submit(c));
        m.run_for(30)?;
    }
    m.run_for(300)?;
    let (dp, da) = (m.prepares - p0, m.accepts - a0);
    println!(
        "  5 commands cost {dp} Prepare and {da} Accept messages; per-slot Paxos would need {} + {da}",
        5 * (NR - 1)
    );
    assert_eq!((dp, da), (0, 5 * (NR as u64 - 1)));
    for r in 0..NR {
        assert_eq!(m.prefix(r), vec![101, 102, 103, 104, 105], "replica {r}");
    }

    println!(
        "-- leader {l} dies with PARTIALLY replicated slots: slot 5 on {{{l},a}}, slot 6 only on {{{l}}}, slot 7 on {{{l},b}}"
    );
    let o: Vec<usize> = (0..NR).filter(|&r| r != l).collect();
    let only = |keep: &[usize], blocked: &mut BTreeSet<(usize, usize)>| {
        blocked.clear();
        for &x in o.iter().filter(|x| !keep.contains(x)) {
            blocked.insert((l, x));
        }
    };
    only(&[o[0]], &mut m.s.blocked);
    m.s.at(m.s.now + 1, Ev2::Submit(106));
    m.run_for(60)?;
    only(&[], &mut m.s.blocked);
    m.s.at(m.s.now + 1, Ev2::Submit(107));
    m.run_for(60)?;
    only(&[o[1]], &mut m.s.blocked);
    m.s.at(m.s.now + 1, Ev2::Submit(108));
    m.run_for(60)?;
    m.s.at(m.s.now + 1, Ev2::Crash(l));
    m.run_for(5)?;
    // Force the successor to be o[0], reaching only o[1] and o[3] in phase 1 so it sees slot 5 (own) and slot 7 (o[1]).
    m.s.blocked = BTreeSet::from([(o[0], o[2]), (o[2], o[0])]);
    // The assert is kept as the single file wrote it. A lint attribute on a macro call is ignored, so a block holds it.
    #[allow(clippy::unnecessary_get_then_check)]
    {
        assert!(m.chosen.get(&6).is_none(), "slot 6 was never chosen");
    }
    m.reps[o[0]].epoch += 1;
    m.start_election(o[0]);
    m.run_for(200)?;
    assert_eq!(m.leader(), Some(o[0]), "the forced candidate won");
    m.s.blocked.clear();
    m.s.at(m.s.now + 1, Ev2::Submit(109));
    m.s.at(m.s.now + 2, Ev2::Submit(110));
    m.s.at(m.s.now + 3, Ev2::Restart(l));
    m.run_for(1200)?;
    for r in 0..NR {
        assert_eq!(m.prefix(r), m.prefix(o[0]), "replica {r} log differs");
    }
    println!(
        "  final log on every replica (0 = no-op): {:?}",
        m.prefix(o[0])
    );
    let log = m.prefix(o[0]);
    assert_eq!(
        &log[5..10],
        &[106, NOOP, 108, 109, 110],
        "visible slots preserved, hole filled with a no-op, new commands appended"
    );
    Ok(())
}

fn chaos_multi(seed: u64) -> Result<Multi, String> {
    let (mut m, mut plan) = (Multi::new(seed, LOSSY), Rng::new(seed ^ 0x77));
    for k in 0..40u32 {
        m.s.at(150 + 60 * k as u64, Ev2::Submit(1000 + k));
    }
    for _ in 0..plan.range(2, 6) {
        let (who, t) = (plan.below(NR as u64) as usize, plan.range(120, 2800));
        m.s.at(t, Ev2::Crash(who));
        m.s.at(t + plan.range(50, 700), Ev2::Restart(who));
    }
    m.s.at(3200, Ev2::Calm);
    m.run(7000)?;
    // Liveness after calm: a leader exists and new commands commit everywhere.
    for k in 0..5u32 {
        // A command sent to a leader that is deposed a moment later is simply lost (the client retries with a new one).
        let landed = (0..10u32).any(|attempt| {
            let cmd = 9000 + 10 * k + attempt;
            m.s.at(m.s.now + 1, Ev2::Submit(cmd));
            m.run_for(500).is_ok() && (0..NR).all(|r| m.prefix(r).contains(&cmd))
        });
        if !landed {
            return Err(format!(
                "LIVENESS: post-calm command {k} never reached every replica"
            ));
        }
    }
    let want = m.prefix(m.leader().ok_or("lost leader")?);
    for r in 0..NR {
        if m.prefix(r) != want {
            return Err(format!(
                "replica {r} log {} != leader's {}",
                m.prefix(r).len(),
                want.len()
            ));
        }
    }
    if let Some(&lost) = m.acked.iter().find(|v| !want.contains(v)) {
        return Err(format!("acknowledged command {lost} vanished"));
    }
    Ok(m)
}

/// The scripted Multi-Paxos scenario, with its trace.
pub fn multi_scripted() {
    scripted_multi().expect("scripted multi-paxos scenario");
}

/// 400 random schedules: lossy network, leader and follower crashes, 40 client commands, then calm. Prints the totals.
pub fn multi_chaos() {
    println!(
        "-- 400 random schedules: lossy network, leader/follower crashes, 40 client commands, then calm"
    );
    let (mut slots, mut acked, mut noops, mut prepares, mut accepts) = (0, 0, 0, 0, 0);
    for seed in 0..400u64 {
        let m = chaos_multi(seed).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        let log = m.prefix(0);
        slots += log.len();
        noops += log.iter().filter(|&&v| v == NOOP).count();
        acked += m.acked.len();
        prepares += m.prepares;
        accepts += m.accepts;
    }
    println!(
        "  400/400 schedules: every slot agreed across replicas after every event, no acknowledged command lost, all logs identical after calm"
    );
    println!(
        "  totals: {slots} log slots ({noops} no-ops), {acked} leader acknowledgements, {prepares} Prepare vs {accepts} Accept messages (phase 1 is rare)"
    );
}
