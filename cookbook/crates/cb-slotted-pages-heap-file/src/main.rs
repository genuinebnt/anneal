//! The demo: one slotted page, updates and overflow pages, checksums, the model test, two backends that must agree,
//! and the placement and workload tables. These are the same checks `cargo test` runs.
//!    Run: cargo run --release -p cb-slotted-pages-heap-file

use slotted_pages_heap_file::checks;

fn main() {
    println!("--- one slotted page ---");
    checks::page_demo();
    println!("\n--- updates: in place, forward pointer, overflow pages ---");
    checks::update_demo();
    println!("\n--- checksums ---");
    checks::corruption_demos();

    println!("\n--- model test: 30000 random ops vs HashMap<Rid, Vec<u8>> ---");
    checks::model_check();

    println!("\n--- same workload on a real file (positional IO) vs the simulated disk ---");
    checks::backends_agree();

    checks::placement_demo();
    checks::workload_table();
    println!("\nall slotted-page / heap-file checks passed");
}
