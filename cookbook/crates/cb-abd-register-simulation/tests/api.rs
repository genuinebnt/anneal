//! The public API, used the way a reader would: run a seed, ask the checker, replay a tape, and use the checker on a
//! history of your own.

use abd_register_simulation::lin::{self, Op, RegIn, RegOut, Verdict};
use abd_register_simulation::{Bugs, Config, Tape, fails, run, run_seed, verdict};

#[test]
fn a_seed_is_a_replayable_run() {
    let cfg = Config::default();
    let first = run_seed(&cfg, 7);
    let again = run(&cfg, Tape::replay(first.tape.clone(), 7));
    assert_eq!(first.trace_hash, again.trace_hash);
    assert_eq!(verdict(&first), Verdict::Linearizable);
}

#[test]
fn a_planted_bug_makes_some_seed_fail() {
    let cfg = Config {
        bugs: Bugs::only(3),
        ..Config::default()
    }; // small_quorum
    assert!((0..50).any(|s| fails(&run_seed(&cfg, s))));
}

#[test]
fn the_checker_works_on_any_history() {
    let h = vec![
        Op {
            client: 0,
            input: RegIn::Write(1),
            output: Some(RegOut::Ack),
            call: 0,
            ret: 1,
        },
        Op {
            client: 1,
            input: RegIn::Read,
            output: Some(RegOut::Value(0)),
            call: 2,
            ret: 3,
        },
    ];
    assert_eq!(
        lin::check(&lin::Register, &h, 100),
        Verdict::NotLinearizable
    );
}
