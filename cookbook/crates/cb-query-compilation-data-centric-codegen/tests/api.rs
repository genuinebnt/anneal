//! The public API, used the way a reader would: print the demo query as Rust source and as bytecode.

use query_compilation_data_centric_codegen::{demo_join_bytecode, demo_join_source};

#[test]
fn the_demo_source_is_one_function_with_a_loop_per_pipeline() {
    let src = demo_join_source();
    assert!(src.starts_with("fn query(db: &[Table], agg: &mut AggState, out: &mut Vec<Vec<V>>) {"));
    assert_eq!(
        src.matches("// pipeline ").count(),
        2,
        "the build side ends a pipeline"
    );
    assert!(src.find("ht0.entry(").unwrap() < src.find("ht0.get(").unwrap());
}

#[test]
fn the_demo_bytecode_is_the_listing_the_page_shows() {
    let (code, regs) = demo_join_bytecode();
    assert_eq!((code.len(), regs), (20, 16));
    assert_eq!(code[0], "Rewind { cur: 0 }");
    assert_eq!(code.last().map(String::as_str), Some("Halt"));
    assert_eq!(code.iter().filter(|i| i.starts_with("ScanNext")).count(), 2);
}
