//! The binary: runs every demo and check in the order of the old single file. Each one prints its lines as it goes,
//! and a failed check panics, so the binary exits with an error.

use undo_redo_editors::checks::*;

fn main() {
    demo_sharing();
    demo_tree_branching();

    typing_is_one_undo_step();

    property_tests();
    tree_never_loses_states();
    memory_report();
    println!("OK");
}
