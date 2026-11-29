//! The report: runs every check in the old order and prints what each one found.
//! Run: cargo run --release -p cb-crdt-todo-app-no-db

use crdt_todo_app_no_db::checks;

fn main() {
    println!("Todo CRDT without a database");
    println!("HLC");
    print!("{}", checks::hlc());
    println!("Add-wins vs remove-wins");
    print!("{}", checks::add_wins_vs_remove_wins());
    println!("Multi-value register + PN-counter");
    print!("{}", checks::done_register_and_counter());
    println!("Snapshot save/load");
    print!("{}", checks::snapshot());
    println!("Garbage collection vs an in-flight insert");
    print!("{}", checks::gc_race());
    println!("Strong eventual consistency (3000 scenarios total)");
    print!("{}", checks::strong_eventual_consistency());
    print!("{}", checks::interleaving());
    println!("OK");
}
