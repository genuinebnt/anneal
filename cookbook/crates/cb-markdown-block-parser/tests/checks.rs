//! Every self-check of the recipe, one test each. The checks live in `src/checks/`, because the demo binary runs them
//! too before it prints its report.

use markdown_block_parser::checks;

#[test]
fn the_selected_spec_examples_render_exactly() {
    assert_eq!(checks::spec_examples(), 220);
}

#[test]
fn random_documents_round_trip_through_the_printer_and_the_flat_form() {
    let (blocks, rows) = checks::round_trip_property();
    assert!(blocks >= 2000, "at least one top block per document");
    assert!(rows >= blocks);
}

#[test]
fn random_bytes_never_panic_and_keep_spans_in_range() {
    assert!(checks::fuzz_never_panics() > 20_000);
}

#[test]
fn hostile_inputs_take_linear_work() {
    let (families, growth, _) = checks::pathological_inputs();
    assert_eq!(families, 14);
    assert!(growth < 1.6);
}

#[test]
fn the_demo_document_shows_all_three_views() {
    let shown = checks::demo();
    assert!(shown.contains("--- flat block list"));
    assert!(shown.contains("--- normalised Markdown:\n# Release *notes*\n"));
    assert!(shown.contains("<h1>Release <em>notes</em></h1>"));
}
