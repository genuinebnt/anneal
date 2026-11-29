//! The report: runs every check in the old order and prints what each one found.
//! Run: cargo run --release -p cb-crdt-fugue-text-editor

use crdt_fugue_text_editor::checks;

fn main() {
    println!("Treap (position <-> id)");
    print!("{}", checks::treap_vs_vec_oracle());
    print!("{}", checks::local_edits_do_not_scan());
    println!(
        "Convergence: 2000 random schedules per engine (3-5 peers; typing, deletes, undo/redo, diff edits; reordered + duplicated delivery)"
    );
    let t = std::time::Instant::now();
    let nf = checks::fugue_convergence(2000);
    println!(
        "  Fugue converged on 2000 schedules ({nf} ops) in {:?}",
        t.elapsed()
    );
    let t = std::time::Instant::now();
    let ny = checks::yata_convergence(2000);
    println!(
        "  YATA  converged on 2000 schedules ({ny} ops) in {:?}",
        t.elapsed()
    );
    print!("{}", checks::interleaving());
    println!("Cursors");
    print!("{}", checks::cursor_stability());
    println!("Undo / redo");
    print!("{}", checks::undo_redo());
    println!("Diff adapter");
    print!("{}", checks::diff_adapter());
    println!("Wire overhead");
    print!("{}", checks::overhead_report());
    println!("OK");
}
