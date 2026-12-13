//! The report: the four demos, then the precision, scaling and reordering tables.
//! Run: cargo run --release -p cb-alias-analysis-points-to

use alias_analysis_points_to::checks;

fn main() {
    print!("{}", checks::demo_unify());
    print!("{}", checks::demo_field());
    print!("{}", checks::demo_context());
    print!("{}", checks::demo_strong());
    print!("{}", checks::precision_table());
    print!("{}", checks::timing_table());
    print!("{}", checks::reorder_table());
    println!("alias_analysis_points_to: all checks passed");
}
