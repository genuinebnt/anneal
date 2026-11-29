//! Every check of the recipe, one test each, in the order of the report. The checks live in `src/checks/`, because
//! the binary runs them too. The binary threads one seeded generator through every section; here each check starts its
//! own from the same seed, so the data differ but the properties are the same. The last test runs the binary's exact
//! sequence and pins the work counts it prints.

use spatial_search_structures::Rng;
use spatial_search_structures::checks::{self, SEED};

#[test]
fn the_kd_tree_matches_brute_force_and_pruning_collapses_with_dimension() {
    let lines = checks::kd_tree(&mut Rng::new(SEED));
    assert_eq!(
        lines.len(),
        6,
        "a title, a header and one row per dimension"
    );
}

#[test]
fn the_quadtree_matches_a_scan_on_clustered_points() {
    assert!(checks::quadtree(&mut Rng::new(SEED))[0].starts_with("== quadtree: 50000 points"));
}

#[test]
fn the_str_r_tree_window_query_matches_a_scan() {
    assert!(checks::rtree(&mut Rng::new(SEED))[0].contains("fan-out 16"));
}

#[test]
fn the_grid_hash_finds_every_neighbour_within_the_radius() {
    assert!(
        checks::grid(&mut Rng::new(SEED))[0].contains("500 radius-0.01 queries equal brute force")
    );
}

#[test]
fn the_bk_tree_finds_every_word_within_two_edits() {
    let mut rng = Rng::new(SEED);
    let words = checks::random_words(&mut rng);
    assert_eq!(words.len(), 30_000);
    assert!(checks::bk_tree(&mut rng, &words)[0].starts_with("== BK-tree: 30000 words"));
}

#[test]
fn the_vp_tree_matches_brute_force_on_vectors_and_on_strings() {
    let mut rng = Rng::new(SEED);
    let words = checks::random_words(&mut rng);
    assert_eq!(checks::vp_tree(&mut rng, &words).len(), 2);
}

#[test]
fn edge_cases_neither_panic_nor_hang() {
    checks::edge_cases();
}

#[test]
fn the_binary_run_prints_the_same_work_counts() {
    let mut lines = Vec::new();
    checks::run(&mut |l| lines.push(l.to_string()));
    assert_eq!(lines.len(), 20);
    let has = |s: &str| lines.iter().any(|l| l.contains(s));
    assert!(has(
        "     2 |                20 |   0.1% |           47 |   1676 / 1503.5"
    ));
    assert!(has(
        "    20 |             19931 |  99.7% |        20000 |    150 / 0.0"
    ));
    assert!(has(
        "19465 nodes, max depth 10; avg nodes visited: range 78, nearest 10"
    ));
    assert!(has("2668 nodes, height 4; window query visits 75 nodes"));
    assert!(has("8564 cells for 20000 points"));
    assert!(has("17142 distance evals per query"));
    assert!(has("5-NN uses 821 distance evals"));
    assert!(has("3-NN 4149 distance evals per query"));
}
