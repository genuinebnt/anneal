//! The checks. The binary runs them all, in the order of the old single file, and prints what each found. `cargo test`
//! runs each one as a test (`tests/checks.rs`). A check panics with a clear message when something is wrong.
//!
//! First 2PC: the failure-free cost of each flavour, a crash at every step of every role, blocking and cooperative
//! termination, and 3000 random schedules with loss, duplication and crashes. Then 3PC: no blocking after a
//! coordinator crash on a reliable network, and a partition that breaks atomicity.

use crate::log::{Dec, Flavour};
use crate::sim::{Ev, Net, PState, Sim};
use crate::three_pc::{S3, terminate, three_pc};
use crate::{NP, Rng};

pub fn cost_table() {
    println!(
        "-- failure-free cost per transaction ({NP} participants): forced log writes and messages"
    );
    println!(
        "   {:<15} {:<7} {:>12} {:>14} {:>9}",
        "protocol", "outcome", "forced(coord)", "forced(total)", "messages"
    );
    let expect = [
        (Flavour::Basic, false, 7, 1, 12),
        (Flavour::PresumedAbort, false, 7, 1, 12),
        (Flavour::PresumedCommit, false, 5, 2, 9),
        (Flavour::Basic, true, 5, 1, 10),
        (Flavour::PresumedAbort, true, 2, 0, 8),
        (Flavour::PresumedCommit, true, 6, 2, 10),
    ];
    for (fl, abort, total, coord, msgs) in expect {
        let votes = [true, true, !abort];
        let mut s = Sim::new(1, fl, votes);
        s.go(2000);
        let (f, fc, _) = s.forced_total();
        println!(
            "   {:<15} {:<7} {:>12} {:>14} {:>9}",
            format!("{fl:?}"),
            if abort { "ABORT" } else { "COMMIT" },
            fc,
            f,
            s.sent
        );
        assert_eq!(s.outcome(), if abort { "ABORT" } else { "COMMIT" });
        assert_eq!(
            (f, fc, s.sent),
            (total, coord, msgs),
            "{fl:?} abort={abort}"
        );
    }
    println!(
        "   (presumed abort makes aborts almost free; presumed commit saves 2 forces and {NP} acks on commit)"
    );
}

/// Crash every node at every protocol step, restart it 300ms later, and demand atomicity and termination.
pub fn crash_everywhere() {
    println!(
        "-- crash EVERY step: each node, each crash point, restart after 300ms (calm network)"
    );
    let (mut scenarios, mut commits, mut aborts) = (0, 0, 0);
    for fl in [
        Flavour::Basic,
        Flavour::PresumedAbort,
        Flavour::PresumedCommit,
    ] {
        for votes in [[true; NP], [true, false, true]] {
            for node in 0..=NP {
                for nth in 0.. {
                    let mut s = Sim::new(7, fl, votes);
                    s.plan_nth = vec![(node, nth)];
                    s.go(4000);
                    if s.crashes.is_empty() {
                        break;
                    } // the node never reached its nth step: all points covered
                    scenarios += 1;
                    assert!(
                        s.decided(),
                        "{fl:?} {votes:?} {:?}: participants stuck {:?}",
                        s.crashes,
                        s.states()
                    );
                    match s.outcome() {
                        "COMMIT" => commits += 1,
                        _ => aborts += 1,
                    }
                    if fl == Flavour::Basic && votes == [true; NP] {
                        println!(
                            "   {:<48} -> {:<6} (max in doubt {} ms)",
                            s.crashes[0],
                            s.outcome(),
                            (1..=NP).map(|p| s.in_doubt_ms(p)).max().unwrap()
                        );
                    }
                }
            }
        }
    }
    println!(
        "   {scenarios} crash scenarios over 3 protocols x 2 vote patterns: all atomic and all terminated ({commits} commit, {aborts} abort)"
    );
}

pub fn blocking_demo() {
    println!(
        "-- BLOCKING: coordinator crashes after all participants voted YES, before any decision, and stays down"
    );
    let mut s = Sim::new(3, Flavour::Basic, [true; NP]);
    s.trace = true;
    s.plan_named = vec![(0, "all votes in, before logging")];
    s.restart_after = None;
    s.go(5000);
    assert_eq!(s.outcome(), "IN DOUBT");
    assert!(
        s.states().iter().all(|&x| x == PState::Prepared),
        "all three are stuck holding locks"
    );
    let stuck: Vec<u64> = (1..=NP).map(|p| s.in_doubt_ms(p)).collect();
    println!(
        "   after 5000 ms: states {:?}, in doubt for {stuck:?} ms; cooperative termination cannot help (every peer is uncertain)",
        s.states()
    );
    assert!(stuck.iter().all(|&t| t > 4500));
    println!("   coordinator finally restarts:");
    s.at(s.now + 1, Ev::Restart(0));
    s.run(s.now + 1000);
    assert_eq!(s.outcome(), "ABORT");
    println!("   -> all participants resolved: {:?}", s.states());

    println!(
        "-- cooperative termination: coordinator dies after telling ONLY participant 1 to COMMIT (never restarts)"
    );
    for coop in [false, true] {
        let mut s = Sim::new(3, Flavour::Basic, [true; NP]);
        s.trace = coop;
        s.coop = coop;
        s.plan_named = vec![(0, "Commit sent to 1 of")];
        s.restart_after = None;
        s.go(3000);
        println!(
            "   cooperative termination {}: {:?} after 3000 ms",
            if coop { "ON " } else { "OFF" },
            s.states()
        );
        if coop {
            assert_eq!(s.outcome(), "COMMIT");
        } else {
            assert_eq!(s.outcome(), "IN DOUBT");
        }
    }
}

/// Random schedules: loss, duplication, several crashes at random protocol steps, then calm and full recovery.
pub fn random_schedules() {
    println!(
        "-- 3000 random schedules: 0-20% loss, 5% duplication, 0-3 crashes at random steps, random votes and protocol"
    );
    let (mut commit, mut abort, mut crashes, mut msgs, mut max_doubt) = (0, 0, 0, 0u64, 0u64);
    for seed in 0..3000u64 {
        let mut r = Rng::new(seed ^ 0xC0FFEE);
        let fl = [
            Flavour::Basic,
            Flavour::PresumedAbort,
            Flavour::PresumedCommit,
        ][(seed % 3) as usize];
        let votes: [bool; NP] = std::array::from_fn(|_| r.chance(85));
        let mut s = Sim::new(seed, fl, votes);
        s.net = Net {
            drop: r.below(21),
            dup: 5,
        };
        s.restart_after = Some(30 + r.below(500));
        s.plan_nth = (0..r.below(4))
            .map(|_| (r.below(NP as u64 + 1) as usize, r.below(7) as usize))
            .collect();
        s.at(3000, Ev::Restart(0)); // belt and braces: everyone is restarted and the network calms down by 3 s
        for p in 1..=NP {
            s.at(3000, Ev::Restart(p));
        }
        s.go(3000);
        s.net = Net { drop: 0, dup: 0 };
        s.run(15_000);
        assert!(
            s.decided(),
            "seed {seed} {fl:?} {votes:?} {:?}: stuck {:?}",
            s.crashes,
            s.states()
        );
        assert!(s.atomic());
        crashes += s.crashes.len();
        msgs += s.sent;
        max_doubt = max_doubt.max((1..=NP).map(|p| s.in_doubt_ms(p)).max().unwrap());
        if s.outcome() == "COMMIT" {
            commit += 1
        } else {
            abort += 1
        }
    }
    println!(
        "   3000/3000 atomic and terminated: {commit} committed, {abort} aborted, {crashes} crashes injected, {msgs} messages, longest in-doubt window {max_doubt} ms"
    );
}

pub fn three_pc_part() {
    println!(
        "-- 3PC under CRASH-STOP of the coordinator (reliable network): crash after every possible send"
    );
    let mut checked = 0;
    for votes in [[true; NP], [true, false, true]] {
        for k in 0..=3 * NP {
            let mut st = three_pc(votes, k);
            let group: Vec<usize> = (0..NP).collect();
            terminate(&group, &mut st); // the live participants run the termination protocol: no waiting for the coordinator
            assert!(
                st.iter()
                    .all(|&x| x == st[0] && matches!(x, S3::Committed | S3::Aborted)),
                "votes {votes:?} crash {k}: {st:?}"
            );
            checked += 1;
        }
    }
    println!(
        "   {checked} crash points: participants always reached the same decision WITHOUT the coordinator (2PC blocked here)"
    );

    println!(
        "-- 3PC under a PARTITION: coordinator + participant 1 got PRE-COMMIT, participants 2 and 3 are cut off"
    );
    let mut st = [S3::PreCommitted, S3::Uncertain, S3::Uncertain];
    let a = terminate(&[0], &mut st); // side A: sees PreCommitted, commits
    let b = terminate(&[1, 2], &mut st); // side B: all Uncertain, aborts (it cannot know A exists)
    println!("   side A decides {a:?}, side B decides {b:?}: final states {st:?}");
    assert!(
        a == Dec::Commit && b == Dec::Abort,
        "the timeout rules split the decision"
    );
    println!(
        "   => ATOMICITY VIOLATED. 3PC needs a reliable failure detector; with partitions use consensus (Paxos Commit) instead."
    );
}
