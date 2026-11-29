//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the binary runs them too
//! and prints their lines.

use lru_k_replacer_disk_scheduler::checks;

#[test]
fn the_replacer_matches_a_brute_force_oracle() {
    checks::check_replacer();
}

#[test]
fn the_scheduler_orders_coalesces_and_drains_on_shutdown() {
    checks::check_scheduler();
}

#[test]
fn the_pool_pins_evicts_and_writes_back_as_promised() {
    checks::check_pool_semantics();
}

#[test]
fn lru_2_beats_lru_on_a_scan_and_the_pool_matches_the_simulation() {
    checks::check_hit_ratio();
}

#[test]
fn eight_threads_never_see_a_torn_or_recycled_page_and_lose_no_write() {
    let (ratio, writes, _) = checks::check_concurrency();
    assert!(writes > 5000 && ratio > 0.0);
}
