//! The update-heavy workload table: steps per read, peak memory and GC work for every storage and GC mode, and the
//! index maintenance of physical against logical pointers.

use crate::checks::Rng;
use crate::checks::histories::{gen_ops, run};
use crate::engine::{Cc, GCS, Gc};
use crate::storage::{SCHEMES, Scheme};

struct PerfRow {
    name: &'static str,
    gc: Gc,
    new_steps: f64,
    old_steps: f64,
    peak: usize,
    examined: u64,
    removed: u64,
    installs: u64,
    idx_changes: u64,
}

fn perf(scheme: Scheme, gc: Gc) -> PerfRow {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    // update-heavy: 100 keys, 4 concurrent transactions, ~75% writes; slot 0 is a long reader holding an old snapshot
    let ops = gen_ops(&mut rng, 120_000, 4, 100, 62);
    let e = run(&ops, Cc::MvoccLite, gc, scheme, 100, 4, false);
    let s = &e.st;
    PerfRow {
        name: e.store.name(),
        gc,
        new_steps: (s.read_steps - s.old_steps) as f64 / (s.reads - s.old_reads) as f64,
        old_steps: s.old_steps as f64 / s.old_reads.max(1) as f64,
        peak: s.peak_bytes,
        examined: s.gc_examined,
        removed: s.gc_removed,
        installs: s.installs,
        idx_changes: s.index_col_changes,
    }
}

pub fn check_perf_table() -> Vec<String> {
    let mut report = Vec::new();
    report.push("-- update-heavy workload (120k steps, 100 keys, MVOCC-lite, long reader in slot 0); steps = versions or undo records examined per read".to_string());
    report.push(format!(
        "   {:<12}{:<13}{:>11}{:>11}{:>11}{:>12}{:>10}",
        "storage", "gc", "steps/read", "steps/old", "peak KB", "gc examined", "removed"
    ));
    let mut rows = Vec::new();
    for scheme in SCHEMES {
        for gc in GCS {
            let r = perf(scheme, gc);
            report.push(format!(
                "   {:<12}{:<13}{:>11.2}{:>11.2}{:>11.1}{:>12}{:>10}",
                r.name,
                format!("{:?}", r.gc),
                r.new_steps,
                r.old_steps,
                r.peak as f64 / 1024.0,
                r.examined,
                r.removed
            ));
            rows.push(r);
        }
    }
    let get = |n: &str, g: Gc| rows.iter().find(|r| r.name == n && r.gc == g).unwrap();
    // direction of the chain decides who pays: new snapshots favour N2O, old snapshots favour O2N
    assert!(
        get("append N2O", Gc::Off).new_steps < get("append O2N", Gc::Off).new_steps,
        "N2O: current reads are short"
    );
    assert!(
        get("append N2O", Gc::Off).old_steps > get("append N2O", Gc::Off).new_steps,
        "N2O: old snapshots walk farther than current ones"
    );
    assert!(
        get("append N2O", Gc::Epoch).new_steps < get("append O2N", Gc::Epoch).new_steps,
        "N2O beats O2N for current reads even with GC"
    );
    assert!(
        get("delta", Gc::Off).peak < get("append N2O", Gc::Off).peak,
        "delta storage is smaller than full versions"
    );
    for scheme in ["append N2O", "time-travel", "delta"] {
        assert!(
            get(scheme, Gc::Epoch).peak <= get(scheme, Gc::Off).peak,
            "GC bounds space ({scheme})"
        );
        assert!(
            get(scheme, Gc::Epoch).examined < get(scheme, Gc::Vacuum).examined,
            "epoch GC visits only touched keys ({scheme})"
        );
    }
    let r = get("append N2O", Gc::Off);
    let m = 3u64;
    report.push(format!(
        "-- index maintenance for {} installed versions ({} changed the indexed column), {m} secondary indexes",
        r.installs, r.idx_changes
    ));
    report.push(format!("   {:<44}{:>12}", "scheme", "index writes"));
    report.push(format!(
        "   {:<44}{:>12}",
        "append-only + physical pointers",
        r.installs * m
    ));
    report.push(format!(
        "   {:<44}{:>12}",
        "time-travel/delta + physical (main slot fixed)", r.idx_changes
    ));
    report.push(format!(
        "   {:<44}{:>12}",
        "any scheme + logical pointers (PK)", r.idx_changes
    ));
    report.push(
        "   (logical pointers pay one extra primary-index probe on every secondary lookup instead)"
            .to_string(),
    );
    assert!(r.idx_changes < r.installs);
    report
}
