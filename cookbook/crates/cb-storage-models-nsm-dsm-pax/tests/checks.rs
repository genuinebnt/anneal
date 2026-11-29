//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the binary runs them too
//! and prints their tables.

use storage_models_nsm_dsm_pax::checks;

#[test]
fn inserts_cost_one_page_except_in_the_column_store() {
    checks::build_layouts();
}

#[test]
fn every_layout_agrees_with_the_oracle_on_500_queries() {
    checks::check_oracle(&checks::build_layouts());
}

#[test]
fn each_layout_wins_where_the_textbook_says() {
    checks::check_winners(&checks::check_oracle(&checks::build_layouts()));
}

#[test]
fn late_materialisation_touches_less_than_early() {
    checks::check_materialisation(&checks::build_layouts());
}

#[test]
fn equality_on_dictionary_codes_reads_less() {
    checks::check_dictionary(&checks::build_layouts());
}
