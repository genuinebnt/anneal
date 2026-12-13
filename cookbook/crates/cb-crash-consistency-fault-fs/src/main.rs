//! The demo: every buggy and fixed protocol under both filesystem models, then the real LSM store and B+tree under strace.

use crash_consistency_fault_fs::protocols::{Append, Replace, append_trace, check_append, check_replace, replace_trace};
use crash_consistency_fault_fs::strace::trace_workload;
use crash_consistency_fault_fs::workloads::{check_btree, check_kv};
use crash_consistency_fault_fs::{Config, Model, Report, explore};

fn line(name: &str, model: &str, r: &Report) {
    println!("{name:<28} {model:<8} {:>6} states  {:>4} inconsistent  {:>4} lost acknowledged work", r.states_checked, r.failure_count, r.durability_losses);
}

fn main() {
    println!("PROTOCOLS (a state is inconsistent if recovery is wrong; 'lost' means correct but missing acknowledged work)");
    for model in [Model::Strict, Model::Ordered] {
        let cfg = Config { model, ..Config::default() };
        let m = format!("{model:?}");
        for (name, v) in [
            ("replace: in place", Replace::InPlace),
            ("replace: rename, no fsync", Replace::RenameNoSync),
            ("replace: fsync, rename", Replace::SyncThenRename),
            ("replace: fsync, rename, dir", Replace::SyncRenameSyncDir),
        ] {
            line(name, &m, &explore(&replace_trace(v), &cfg, check_replace));
        }
        for (name, v) in [("log: never synced", Append::NoSync), ("log: fsync file only", Append::SyncFileOnly), ("log: fsync file + dir", Append::SyncBoth)] {
            line(name, &m, &explore(&append_trace(v), &cfg, check_append));
        }
    }
    let worst = explore(&replace_trace(Replace::RenameNoSync), &Config::default(), check_replace);
    if let Some(f) = worst.failures.first() {
        println!("\nExample, rename without fsync: crash before op {}, {} ops acknowledged, these submitted ops never reached the disk:", f.crash_before, f.acked);
        for l in &f.lost {
            println!("  lost: {l}");
        }
        println!("  recovery says: {}", f.message);
    }

    println!("\nREAL SYSTEMS (strace of the real binaries, Strict model, 512-byte sectors)");
    let program = std::env::current_exe().unwrap().with_file_name("crash_workloads");
    let cfg = Config { exhaustive_up_to: 6, samples: 12, ..Config::default() };
    for (which, check) in [("kv", check_kv as fn(&_, usize) -> _), ("btree", check_btree)] {
        match trace_workload(&program, which) {
            None => println!("{which}: skipped (strace is not available or may not trace here)"),
            Some(trace) => {
                let r = explore(&trace, &cfg, check);
                println!("{which}: {} traced operations, {} crash points", trace.ops.len(), r.crash_points);
                line(&format!("  {which} recovery"), "Strict", &r);
                assert_eq!(r.failure_count, 0, "{:#?}", r.failures);
            }
        }
    }
    println!("all assertions passed");
}
