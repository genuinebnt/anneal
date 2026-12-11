//! The real systems. Each workload runs under `strace` in a scratch directory; the log becomes a trace; every crash state is
//! recovered with the real code. Skipped (with a message) where `strace` cannot run, for example without ptrace.

use crash_consistency_fault_fs::strace::trace_workload;
use crash_consistency_fault_fs::workloads::{check_btree, check_kv};
use crash_consistency_fault_fs::{Config, Model, Report, Trace, Verdict, explore};

fn traced(which: &str) -> Option<Trace> {
    trace_workload(std::path::Path::new(env!("CARGO_BIN_EXE_crash_workloads")), which)
}

fn run(which: &str, cfg: &Config, check: fn(&std::path::Path, usize) -> Result<Verdict, String>) -> Option<(Trace, Report)> {
    let Some(trace) = traced(which) else {
        eprintln!("SKIPPED: strace is not available or may not trace here");
        return None;
    };
    let report = explore(&trace, cfg, check);
    Some((trace, report))
}

#[test]
fn the_lsm_store_recovers_to_a_prefix_at_every_crash_point() {
    let cfg = Config { model: Model::Strict, sector: 512, exhaustive_up_to: 6, samples: 12, seed: 7 };
    let Some((trace, r)) = run("kv", &cfg, check_kv) else { return };
    assert!(trace.ops.len() > 100, "{} ops", trace.ops.len());
    assert_eq!(r.failure_count, 0, "{:#?}", r.failures);
    // The store documents that its log is never synced: acknowledged writes may be lost, and the tester shows that it does.
    assert!(r.durability_losses > 0, "{r:?}");
}

#[test]
fn the_btree_recovers_and_keeps_every_acknowledged_operation() {
    for sector in [512, 64] {
        let cfg = Config { model: Model::Strict, sector, exhaustive_up_to: 6, samples: 12, seed: 11 };
        let Some((_, r)) = run("btree", &cfg, check_btree) else { return };
        assert!(r.clean(), "sector {sector}: {:#?} {:#?}", r.failures, r.first_loss);
    }
}

#[test]
fn the_same_systems_survive_tiny_sectors_and_an_ordered_filesystem() {
    for (model, sector) in [(Model::Strict, 16), (Model::Ordered, 512)] {
        let cfg = Config { model, sector, exhaustive_up_to: 5, samples: 8, seed: 3 };
        let Some((_, kv)) = run("kv", &cfg, check_kv) else { return };
        assert_eq!(kv.failure_count, 0, "{model:?} sector {sector}: {:#?}", kv.failures);
        let Some((_, bt)) = run("btree", &cfg, check_btree) else { return };
        assert!(bt.clean(), "{model:?} sector {sector}: {:#?}", bt.failures);
    }
}
