//! The demo: the same 400 random workloads under each isolation level, judged by the checker.

use ssi_serializable_snapshot_isolation::sim::{Workload, run};
use ssi_serializable_snapshot_isolation::{Mode, check};

fn main() {
    let w = Workload { keys: 5, txns: 40, clients: 5, max_ops: 5, scan_pct: 15 };
    println!("{:<16} {:>9} {:>10} {:>12} {:>10}  anomalies seen in 400 runs", "level", "committed", "ww aborts", "ssi aborts", "bad runs");
    for (name, mode) in [("read committed", Mode::ReadCommitted), ("snapshot (SI)", Mode::Snapshot), ("serializable SSI", Mode::Serializable)] {
        let (mut stats, mut bad, mut names) = ((0, 0, 0), 0, std::collections::BTreeSet::new());
        for seed in 0..400 {
            let (h, s) = run(mode, seed, &w);
            stats = (stats.0 + s.committed, stats.1 + s.write_conflicts, stats.2 + s.ssi_aborts);
            let rep = check(&h);
            bad += usize::from(!rep.valid());
            names.extend(rep.names());
        }
        println!("{name:<16} {:>9} {:>10} {:>12} {:>10}  {names:?}", stats.0, stats.1, stats.2, bad);
        if mode == Mode::Serializable {
            assert_eq!(bad, 0, "SSI must never produce an anomaly");
        }
    }
    println!("all assertions passed");
}
