//! Every section of the demo's checks, one test each. The checks live in `src/checks/`, because the demo binary runs
//! them too and prints their transcripts. They are the same checks in the same words.
//!
//! The sections build on each other (section 2 expects the item section 1 inserted), so each test starts a fresh
//! server and runs every section up to its own. A broken section fails its own test and every test after it.

use rest_api_patterns::checks::run_through;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s01_offset_pagination_shows_a_row_twice_after_an_insert() {
    run_through(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s02_cursor_pagination_is_stable_and_offset_skips_after_a_delete() {
    run_through(2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s03_filters_and_sorting_go_through_a_whitelist() {
    run_through(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s04_etags_if_match_304_and_idempotent_put() {
    run_through(4).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s05_json_merge_patch() {
    run_through(5).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s06_json_patch_is_all_or_nothing() {
    run_through(6).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s07_post_with_idempotency_keys_and_problem_json() {
    run_through(7).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s08_delete_is_idempotent() {
    run_through(8).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s09_202_accepted_and_a_status_resource() {
    run_through(9).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s10_bulk_create_answers_per_item() {
    run_through(10).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s11_versioning_by_url_and_by_header() {
    run_through(11).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s12_items_carry_hateoas_links() {
    run_through(12).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn s13_hostile_input_is_refused_and_the_server_stays_up() {
    run_through(13).await;
}
