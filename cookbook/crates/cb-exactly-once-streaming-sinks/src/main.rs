use exactly_once_streaming_sinks::check::{judge, make_input};
use exactly_once_streaming_sinks::engine::{Config, Engine, Mode};

fn main() {
    let modes = [Mode::AtMostOnce, Mode::AtLeastOnce, Mode::Idempotent, Mode::TwoPhase];

    println!("== 1. Without failures every strategy is correct ==");
    let input = make_input(3, 40, 4, 1);
    println!("3 partitions x 40 records over 4 keys; checkpoint every 25 steps");
    println!("{:<14} {:>8} {:>8} {:>8} {:>12} {:>12}", "mode", "outputs", "steps", "ckpts", "exactly once", "visible delay");
    for mode in modes {
        let out = Engine::new(Config::new(mode, 1), input.clone()).run();
        let rep = judge(&input, &out.visible);
        println!("{:<14} {:>8} {:>8} {:>8} {:>12} {:>12.1}", format!("{mode:?}"), out.visible.len(), out.steps, out.checkpoints, rep.exactly_once(), out.mean_visibility_delay);
        assert!(rep.exactly_once());
    }
    println!("(visible delay = mean steps from the operator producing an output to a reader being able to see it; the two-phase sink holds output until its checkpoint completes)");

    println!("\n== 2. With random crashes ==");
    let runs = 300;
    println!("{runs} runs per mode, up to 6 crashes each (about 1.2% per step); two hot keys so replays can reorder; a reader looks at the sink often");
    println!("{:<14} {:>7} {:>9} {:>11} {:>13} {:>12} {:>9}", "mode", "crashes", "lossy", "duplicated", "inconsistent", "retractions", "delay");
    for mode in modes {
        let (mut crashes, mut lossy, mut dup, mut incons, mut retr) = (0, 0, 0, 0, 0);
        let mut delay = 0.0;
        for seed in 1..=runs {
            let input = make_input(3, 40, 2, seed);
            let mut cfg = Config::new(mode, seed);
            cfg.max_crashes = 6;
            cfg.crash_per_10k = 120;
            cfg.observe_per_100 = 50;
            let out = Engine::new(cfg, input.clone()).run();
            let rep = judge(&input, &out.visible);
            crashes += out.crashes;
            lossy += (rep.missing > 0) as u32;
            dup += (rep.duplicates > 0) as u32;
            incons += (rep.inconsistent_keys > 0) as u32;
            retr += (out.retractions > 0) as u32;
            delay += out.mean_visibility_delay;
            if mode == Mode::TwoPhase {
                assert!(rep.exactly_once() && out.retractions == 0);
            }
        }
        println!("{:<14} {:>7} {:>9} {:>11} {:>13} {:>12} {:>9.1}", format!("{mode:?}"), crashes, lossy, dup, incons, retr, delay / runs as f64);
    }
    println!("(columns count runs, out of {runs}: lossy = some input has no output; duplicated = some input has two; inconsistent = a key's sums fit no single order; retractions = a reader saw a value that later changed)");

    println!("\n== 3. Crash a two-phase run at every step ==");
    let seed = 7;
    let input = make_input(3, 20, 5, seed);
    let base = Engine::new(Config::new(Mode::TwoPhase, seed), input.clone()).run();
    let (mut commits, mut aborts, mut bad) = (0, 0, 0);
    for s in 1..=base.steps + 5 {
        let mut cfg = Config::new(Mode::TwoPhase, seed);
        cfg.crash_at = vec![s];
        let out = Engine::new(cfg, input.clone()).run();
        commits += out.recovery_commits;
        aborts += out.recovery_aborts;
        bad += !judge(&input, &out.visible).exactly_once() as u32;
    }
    println!("a failure-free run takes {} steps; crashed once at each of {} step numbers", base.steps, base.steps + 5);
    println!("recoveries that committed a prepared transaction: {commits}; that aborted one: {aborts}; runs that were not exactly-once: {bad}");
    assert_eq!(bad, 0);
    assert!(commits > 0 && aborts > 0, "both recovery branches should be exercised");

    println!("\n== 4. Checkpoint interval ==");
    println!("{:<10} {:>14} {:>16} {:>12}", "interval", "visible delay", "records replayed", "checkpoints");
    for every in [5u64, 10, 25, 50, 100] {
        let (mut delay, mut replay, mut cps) = (0.0, 0u64, 0usize);
        let n = 60;
        for seed in 1..=n {
            let input = make_input(3, 40, 6, seed);
            let mut cfg = Config::new(Mode::TwoPhase, seed);
            cfg.checkpoint_every = every;
            cfg.max_crashes = 3;
            cfg.crash_per_10k = 100;
            let out = Engine::new(cfg, input.clone()).run();
            assert!(judge(&input, &out.visible).exactly_once());
            delay += out.mean_visibility_delay;
            replay += out.replayed_records;
            cps += out.checkpoints;
        }
        println!("{every:<10} {:>14.1} {:>16.1} {:>12.1}", delay / n as f64, replay as f64 / n as f64, cps as f64 / n as f64);
    }
    println!("(a short interval means output appears sooner and less is replayed after a crash, at the price of more checkpoints)");

    println!("\n== 5. Barrier alignment ==");
    let (mut aligned_bad, mut unaligned_bad) = (0, 0);
    for seed in 1..=100 {
        let input = make_input(3, 40, 6, seed);
        aligned_bad += Engine::new(Config::new(Mode::TwoPhase, seed), input.clone()).run().snapshot_violations;
        let mut cfg = Config::new(Mode::TwoPhase, seed);
        cfg.skip_alignment = true;
        unaligned_bad += Engine::new(cfg, input).run().snapshot_violations;
    }
    println!("snapshots that disagree with the offsets they claim to cover, over 100 runs: aligned {aligned_bad}, unaligned {unaligned_bad}");
    assert_eq!(aligned_bad, 0);
    assert!(unaligned_bad > 0);

    println!("\nall assertions passed");
}
