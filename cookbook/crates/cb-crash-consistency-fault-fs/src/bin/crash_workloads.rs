//! `crash_workloads kv|btree <dir>`: run a workload, printing `ACK n` after each operation. Meant to run under strace.

use std::path::PathBuf;

use crash_consistency_fault_fs::workloads::{run_btree, run_kv};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(2).expect("usage: crash_workloads kv|btree <dir>"));
    std::fs::create_dir_all(&dir).unwrap();
    match args.get(1).map(String::as_str) {
        Some("kv") => run_kv(&dir, |i| println!("ACK {i}")),
        Some("btree") => run_btree(&dir, |i| println!("ACK {i}")),
        _ => panic!("usage: crash_workloads kv|btree <dir>"),
    }
}
