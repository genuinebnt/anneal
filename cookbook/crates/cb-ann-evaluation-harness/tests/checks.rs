//! The self-checks of the old single file. The binary threads ONE generator through all of them, so the first test
//! runs that exact sequence (`checks::run`) and pins a few of the numbers it prints. The other tests run each check
//! on its own, from a fresh generator: they test that the claims hold beyond the binary's one run.

use ann_evaluation_harness::{Rng, checks};

#[test]
fn the_binary_run_reproduces_its_printed_numbers() {
    let s = checks::run();
    assert_eq!(format!("{:.3}", s.ties_id_recall), "0.800");
    let f = |c: Option<f64>| c.map_or("not reached".to_string(), |c| format!("{c:.0}"));
    let table: Vec<String> = s
        .datasets
        .iter()
        .map(|d| {
            format!(
                "{:.1} {} {}",
                d.lid,
                f(d.ivf_cost_at_095),
                f(d.hnsw_cost_at_095)
            )
        })
        .collect();
    assert_eq!(table, ["6.8 813 199", "11.9 455 259", "20.1 6064 1208"]);
    let lids: Vec<String> = s.manifold_lids.iter().map(|l| format!("{l:.1}")).collect();
    assert_eq!(lids, ["2.0", "6.6", "19.7"]);
    let unseen: Vec<String> = s
        .out_of_distribution
        .iter()
        .map(|r| format!("{:.3}", r[2]))
        .collect();
    assert_eq!(unseen, ["0.465", "0.681", "0.863", "0.957"]);
}

#[test]
fn the_metrics_give_the_hand_computed_answers() {
    checks::test_metrics_by_hand();
}

#[test]
fn the_metrics_keep_their_metamorphic_properties() {
    checks::test_metamorphic(&mut Rng::new(checks::SEED));
}

#[test]
fn the_pareto_frontier_matches_a_quadratic_oracle() {
    checks::test_pareto(&mut Rng::new(checks::SEED));
}

#[test]
fn id_recall_punishes_ties_and_distance_recall_does_not() {
    checks::test_ties(&mut Rng::new(checks::SEED));
}

#[test]
fn distances_concentrate_and_hubs_appear_as_the_dimension_grows() {
    checks::curse_of_dimensionality(&mut Rng::new(checks::SEED));
}

#[test]
fn lid_measures_the_manifold_not_the_ambient_dimension() {
    checks::lid_sees_the_manifold(&mut Rng::new(checks::SEED));
}

#[test]
fn queries_from_unseen_clusters_lose_ivf_recall() {
    checks::out_of_distribution(&mut Rng::new(checks::SEED));
}

#[test]
fn hnsw_is_cheap_on_the_manifold_and_high_lid_lowers_ivf_recall() {
    checks::compare_datasets(&mut Rng::new(checks::SEED));
}
