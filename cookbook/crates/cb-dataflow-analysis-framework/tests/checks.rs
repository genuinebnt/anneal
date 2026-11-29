//! Every self-check of the recipe, one test each. The battery draws every random CFG, input and fact from one
//! generator; seeded with `SEED`, it replays the binary's exact run, so that test also pins the report's numbers.

use dataflow_analysis_framework::checks::{self, Rng, SEED};

#[test]
fn the_demo_cfg_runs_through_all_six_analyses() {
    let text = checks::demo();
    for name in [
        "reaching-defs",
        "liveness",
        "available-exprs",
        "very-busy-exprs",
        "const-prop",
        "sign",
    ] {
        assert!(text.contains(&format!("  {name}:\n")), "{text}");
    }
    // six analyses, five blocks each
    assert_eq!(text.matches("    b").count(), 30, "{text}");
}

#[test]
fn the_battery_replays_the_seeded_run() {
    let text = checks::battery(&mut Rng::new(SEED));
    assert!(
        text.contains("1500 random CFGs, 498569 concrete steps checked"),
        "{text}"
    );
    assert!(text.contains("caught on 1252/1500 programs"), "{text}");
    assert!(
        text.contains("  liveness              9.33     5.72     5.66"),
        "{text}"
    );
}

#[test]
fn the_battery_holds_on_another_seed() {
    let text = checks::battery(&mut Rng::new(0x5EED_0000_0000_0042));
    assert!(text.contains("all six analyses sound"), "{text}");
}

#[test]
fn rpo_order_wins_on_the_ladders() {
    let text = checks::ladders();
    assert!(
        text.contains("  640  const-prop          1439     1442      803"),
        "{text}"
    );
}
