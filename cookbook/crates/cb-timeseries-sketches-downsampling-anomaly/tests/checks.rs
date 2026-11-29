//! Every self-check, one test each. The checks live in `src/checks/`, because the binary runs them too and prints what
//! they return.
//!
//! The binary runs all nine on ONE generator, one after the other. Most tests here start their own generator from the
//! same seed, so their numbers differ from the binary's tables, but every claim is checked the same way. The last test
//! replays the binary's exact run and pins some of the numbers it prints. The seed is fixed, so the tests are
//! deterministic.

use timeseries_sketches_downsampling_anomaly::checks::{self, Rng, SEED};

fn rng() -> Rng {
    Rng::new(SEED)
}

#[test]
fn lttb_picks_the_point_farthest_from_the_chord_and_keeps_lone_spikes() {
    let lines = checks::check_lttb_properties(&mut rng());
    assert!(lines[0].contains("lone spike kept 2000/2000"));
}

#[test]
fn downsampling_table_min_max_keeps_extremes_and_lttb_keeps_shape() {
    let lines = checks::check_downsampling(&mut rng());
    // a title, a header and three methods for each of three shapes
    assert_eq!(lines.len(), 2 + 9);
}

#[test]
fn ddsketch_is_within_one_percent_merges_exactly_and_caps_from_below() {
    let lines = checks::check_ddsketch(&mut rng());
    assert!(lines.iter().filter(|l| l.ends_with("yes")).count() == 4);
    assert!(lines.last().unwrap().starts_with("    cap  600:"));
}

#[test]
fn tdigest_rank_error_is_small_and_smallest_in_the_tails() {
    let lines = checks::check_tdigest(&mut rng());
    assert_eq!(lines.len(), 2 + 3);
}

#[test]
fn irregular_ewma_depends_on_elapsed_time_only() {
    let lines = checks::check_ewma(&mut rng());
    assert!(lines[0].ends_with("ok"));
}

#[test]
fn decomposition_recovers_the_seasonal_pattern() {
    let lines = checks::check_decomposition(&mut rng());
    assert!(lines[0].contains("max seasonal error"));
}

#[test]
fn detectors_have_few_false_alarms_and_catch_shifts_fast() {
    let lines = checks::check_anomaly(&mut rng());
    assert!(lines.last().unwrap().contains("precision"));
}

#[test]
fn pelt_is_exact_and_finds_the_true_change_points() {
    let lines = checks::check_changepoints(&mut rng());
    assert!(lines[1].starts_with("  true     [150, 300, 420, 800]"));
}

#[test]
fn each_forecaster_wins_on_its_own_kind_of_series() {
    let lines = checks::check_forecasting(&mut rng());
    assert_eq!(lines.len(), 2 + 3);
}

#[test]
fn the_report_replays_the_seeded_run() {
    // main's order, on one generator: the same run, and so the same numbers, as `cargo run`
    let mut rng = rng();
    let mut report = vec![];
    report.extend(checks::check_lttb_properties(&mut rng));
    report.extend(checks::check_downsampling(&mut rng));
    report.extend(checks::check_ddsketch(&mut rng));
    report.extend(checks::check_tdigest(&mut rng));
    report.extend(checks::check_ewma(&mut rng));
    report.extend(checks::check_decomposition(&mut rng));
    report.extend(checks::check_anomaly(&mut rng));
    report.extend(checks::check_changepoints(&mut rng));
    report.extend(checks::check_forecasting(&mut rng));
    let text = report.join("\n");
    for pinned in [
        "lone spike kept 2000/2000 (every-nth: 95/2000)",
        "  noise  lttb           200     5.974     1.436   12/20     0.888",
        "  lognormal         585    0.00987          yes",
        "  bimodal           54        0.00041        0.00045    0.00080",
        "max seasonal error 0.111, residual std 0.300",
        "  PELT     [150, 300, 420, 801]  objective 1182.5",
        "  random walk       0.793    0.793      4.183         1.313",
    ] {
        assert!(
            text.contains(pinned),
            "the seeded run no longer prints {pinned:?}"
        );
    }
}
