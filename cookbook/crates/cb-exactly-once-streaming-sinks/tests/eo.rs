use exactly_once_streaming_sinks::check::{judge, make_input};
use exactly_once_streaming_sinks::engine::{Config, Engine, Mode, Out};

fn run(mode: Mode, seed: u64, crashes: u32, crash_per_10k: u64) -> (Vec<Vec<exactly_once_streaming_sinks::engine::Record>>, exactly_once_streaming_sinks::engine::Outcome) {
    let input = make_input(3, 40, 6, seed);
    let mut cfg = Config::new(mode, seed);
    cfg.max_crashes = crashes;
    cfg.crash_per_10k = crash_per_10k;
    let out = Engine::new(cfg, input.clone()).run();
    (input, out)
}

#[test]
fn without_failures_every_mode_is_exactly_once() {
    for mode in [Mode::AtMostOnce, Mode::AtLeastOnce, Mode::Idempotent, Mode::TwoPhase] {
        for seed in 1..=30 {
            let (input, out) = run(mode, seed, 0, 0);
            assert!(judge(&input, &out.visible).exactly_once(), "{mode:?} seed {seed}");
            assert_eq!(out.visible.len(), 120);
            assert_eq!(out.retractions, 0, "{mode:?}: with no crash nothing is retracted");
        }
    }
}

#[test]
fn two_phase_is_exactly_once_under_random_crashes() {
    let mut crashed = 0;
    for seed in 1..=300 {
        let (input, out) = run(Mode::TwoPhase, seed, 6, 120);
        crashed += (out.crashes > 0) as u32;
        let rep = judge(&input, &out.visible);
        assert!(rep.exactly_once(), "seed {seed}: {rep:?} after {} crashes", out.crashes);
        assert_eq!(out.visible.len(), 120, "seed {seed}");
    }
    assert!(crashed > 200, "the schedule should crash most runs ({crashed})");
}

#[test]
fn two_phase_survives_a_crash_at_every_single_step() {
    let seed = 7;
    let input = make_input(3, 20, 5, seed);
    let base = Engine::new(Config::new(Mode::TwoPhase, seed), input.clone()).run();
    for s in 1..=base.steps + 5 {
        let mut cfg = Config::new(Mode::TwoPhase, seed);
        cfg.crash_at = vec![s];
        let out = Engine::new(cfg, input.clone()).run();
        let rep = judge(&input, &out.visible);
        assert!(rep.exactly_once(), "crash at step {s}: {rep:?}");
        assert_eq!(out.retractions, 0, "crash at step {s}");
    }
}

#[test]
fn two_phase_survives_two_crashes_close_together() {
    let seed = 11;
    let input = make_input(2, 20, 4, seed);
    let base = Engine::new(Config::new(Mode::TwoPhase, seed), input.clone()).run();
    for s in (1..=base.steps).step_by(3) {
        for gap in [1, 2, 7] {
            let mut cfg = Config::new(Mode::TwoPhase, seed);
            cfg.crash_at = vec![s, s + gap];
            let out = Engine::new(cfg, input.clone()).run();
            assert!(judge(&input, &out.visible).exactly_once(), "crashes at {s} and {}", s + gap);
        }
    }
}

#[test]
fn two_phase_never_retracts_what_a_reader_saw() {
    for seed in 1..=200 {
        let (_, out) = run(Mode::TwoPhase, seed, 6, 120);
        assert_eq!(out.retractions, 0, "seed {seed}");
    }
}

#[test]
fn idempotent_sink_ends_exactly_once_but_readers_see_retractions() {
    let mut retracted_runs = 0;
    for seed in 1..=300 {
        // two hot keys fed by three partitions: the merge order decides the running sums, so a replay can disagree with the first run
        let input = make_input(3, 40, 2, seed);
        let mut cfg = Config::new(Mode::Idempotent, seed);
        cfg.max_crashes = 6;
        cfg.crash_per_10k = 120;
        cfg.observe_per_100 = 50;
        let out = Engine::new(cfg, input.clone()).run();
        assert!(judge(&input, &out.visible).exactly_once(), "seed {seed}");
        retracted_runs += (out.retractions > 0) as u32;
    }
    assert!(retracted_runs > 20, "readers should observe values that later change ({retracted_runs})");
}

#[test]
fn at_least_once_never_loses_but_duplicates() {
    let (mut dup_runs, mut lost) = (0, 0);
    for seed in 1..=300 {
        let (input, out) = run(Mode::AtLeastOnce, seed, 6, 120);
        let rep = judge(&input, &out.visible);
        lost += rep.missing;
        dup_runs += (rep.duplicates > 0) as u32;
        assert_eq!(rep.inconsistent_keys, 0, "state is restored from the checkpoint, so the sums stay right (seed {seed})");
    }
    assert_eq!(lost, 0);
    assert!(dup_runs > 100, "{dup_runs}");
}

#[test]
fn at_most_once_loses_but_never_duplicates() {
    let (mut lossy_runs, mut dups) = (0, 0);
    for seed in 1..=300 {
        let (input, out) = run(Mode::AtMostOnce, seed, 6, 120);
        let rep = judge(&input, &out.visible);
        dups += rep.duplicates;
        lossy_runs += (rep.missing > 0) as u32;
    }
    assert_eq!(dups, 0);
    assert!(lossy_runs > 100, "{lossy_runs}");
}

#[test]
fn aligned_barriers_give_consistent_snapshots() {
    for seed in 1..=200 {
        let (_, out) = run(Mode::TwoPhase, seed, 0, 0);
        assert_eq!(out.snapshot_violations, 0, "seed {seed}");
        assert!(out.checkpoints >= 2);
    }
}

#[test]
fn without_alignment_a_snapshot_includes_records_past_the_barrier() {
    let mut bad = 0;
    for seed in 1..=200 {
        let input = make_input(3, 40, 6, seed);
        let mut cfg = Config::new(Mode::TwoPhase, seed);
        cfg.skip_alignment = true;
        bad += (Engine::new(cfg, input).run().snapshot_violations > 0) as u32;
    }
    assert!(bad > 50, "unaligned barriers should corrupt checkpoints often ({bad})");
}

#[test]
fn two_phase_output_waits_for_the_checkpoint() {
    let (mut tp, mut idem) = (0.0, 0.0);
    for seed in 1..=40 {
        tp += run(Mode::TwoPhase, seed, 0, 0).1.mean_visibility_delay;
        idem += run(Mode::Idempotent, seed, 0, 0).1.mean_visibility_delay;
    }
    assert!(tp > idem * 2.0, "two-phase {tp} vs idempotent {idem}");
}

#[test]
fn a_longer_checkpoint_interval_delays_output_and_costs_more_replay() {
    let measure = |every: u64| {
        let (mut delay, mut replay) = (0.0, 0u64);
        for seed in 1..=60 {
            let input = make_input(3, 40, 6, seed);
            let mut cfg = Config::new(Mode::TwoPhase, seed);
            cfg.checkpoint_every = every;
            cfg.max_crashes = 3;
            cfg.crash_per_10k = 100;
            let out = Engine::new(cfg, input).run();
            delay += out.mean_visibility_delay;
            replay += out.replayed_records;
        }
        (delay, replay)
    };
    let (d_short, r_short) = measure(10);
    let (d_long, r_long) = measure(80);
    assert!(d_long > d_short, "{d_long} vs {d_short}");
    assert!(r_long > r_short, "{r_long} vs {r_short}");
}

#[test]
fn the_checker_sees_missing_duplicate_and_inconsistent_outputs() {
    let input = make_input(1, 6, 1, 3); // one key: sums are easy
    let good = Engine::new(Config::new(Mode::TwoPhase, 3), input.clone()).run().visible;
    assert!(judge(&input, &good).exactly_once());
    // drop one output
    let mut missing = good.clone();
    missing.pop();
    assert_eq!(judge(&input, &missing).missing, 1);
    // repeat one
    let mut dup = good.clone();
    dup.push(good[0].clone());
    assert_eq!(judge(&input, &dup).duplicates, 1);
    // change one value
    let mut bad: Vec<Out> = good.clone();
    bad[2].sum += 100;
    assert_eq!(judge(&input, &bad).inconsistent_keys, 1);
}
