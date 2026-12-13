//! The report: runs every check in the old order and prints what each one found, then the scripted session.
//! Run: cargo run --release -p cb-crdt-block-editor-notion-like

use crdt_block_editor_notion_like::checks;

fn main() {
    println!("Peritext-style inline marks");
    print!("{}", checks::peritext_scenarios());
    println!("Movable tree");
    print!("{}", checks::move_scenarios());
    println!("Undo / redo");
    print!("{}", checks::undo_scenario());
    println!("Split / merge");
    print!("{}", checks::split_merge_scenarios());
    let t = std::time::Instant::now();
    let redone = checks::convergence(2000);
    println!(
        "Convergence: 2000 random schedules (3-4 replicas, text/marks/blocks/moves/kinds/split/merge/undo, partitions, reordered + duplicated delivery) OK in {:?}",
        t.elapsed()
    );
    println!(
        "  tree acyclic and single-parent on every replica; {redone} moves undone/redone by out-of-order arrivals"
    );
    print!("{}", checks::session());
    println!("OK");
}
