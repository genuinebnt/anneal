//! The random workloads: inserts (some late), deletes, refreshes, compression and retention runs, and queries, each
//! compared with the oracle. A run of 2000 seeds prints the totals and the pruning statistics.

use crate::cagg::Mode;
use crate::checks::oracle::Oracle;
use crate::checks::random::{Rng, val};
use crate::db::Db;
use crate::hypertable::ScanStats;
use crate::rows::{Buckets, NEG, Row, time_bucket};

#[derive(Default, Debug)]
struct Totals {
    ops: u64,
    inserts_rejected: u64,
    late_inserts: u64,
    deletes: u64,
    refreshes: u64,
    compress_runs: u64,
    chunks_dropped: u64,
    realtime_checks: u64,
    stale_buckets_masked: u64,
    fresh_checks: u64,
    invalidations: u64,
    rematerialised: u64,
    decompress_on_delete: u64,
    scan: ScanStats,
}

fn sorted_rows(mut v: Vec<Row>) -> Vec<Row> {
    v.sort();
    v
}

fn run_workload(seed: u64, t: &mut Totals) {
    let mut rng = Rng::new(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let interval = 100;
    let widths_pool = [5i64, 10, 20, 25, 50, 100];
    let widths = [
        widths_pool[rng.below(6) as usize],
        widths_pool[rng.below(6) as usize],
    ];
    let space = [1u32, 3][rng.below(2) as usize];
    let mut db = Db::new(interval, space, &widths);
    let mut o = Oracle {
        hist: vec![],
        floor: NEG,
        interval,
    };
    let mut now = 0i64;
    for i in 0..rng.range(30, 120) {
        t.ops += 1;
        let ctx = format!("seed {seed} op {i}");
        now += rng.range(0, 25);
        match rng.below(100) {
            0..=44 => {
                let rows: Vec<Row> = (0..rng.range(1, 8))
                    .map(|_| {
                        let late = rng.chance(25);
                        t.late_inserts += late as u64;
                        let ts = if late {
                            now - rng.range(0, 500)
                        } else {
                            now + rng.range(0, 10)
                        };
                        Row {
                            ts,
                            dev: rng.below(8) as u32,
                            bits: val(&mut rng),
                        }
                    })
                    .collect();
                let (a, b) = (db.insert(&rows), o.insert(&rows));
                assert_eq!(a, b, "{ctx}: insert verdict");
                t.inserts_rejected += a.is_err() as u64;
            }
            45..=50 => {
                let (a, b) = (now - rng.range(0, 500), now - rng.range(-20, 400));
                let dev = rng.chance(50).then(|| rng.below(8) as u32);
                assert_eq!(
                    db.delete(a.min(b), a.max(b), dev),
                    o.delete(a.min(b), a.max(b), dev),
                    "{ctx}: rows deleted"
                );
                t.deletes += 1;
            }
            51..=60 => {
                db.refresh_all(now - rng.range(0, 120));
                t.refreshes += 1;
                assert!(db.caggs.iter().all(|c| c.pending.is_empty()));
                for c in &db.caggs {
                    let (lo, hi) = (time_bucket(c.w, NEG), time_bucket(c.w, now + 1000) + c.w);
                    let got = c.read(&mut db.ht, lo, hi, None, Mode::RealTime);
                    assert_eq!(
                        got,
                        o.cagg(c.w, lo, hi, None),
                        "{ctx}: after refresh RealTime must equal the oracle exactly"
                    );
                }
            }
            61..=68 => {
                db.ht.compress_policy(now - rng.range(0, 300));
                t.compress_runs += 1;
            }
            69..=72 => {
                let cutoff = (now - 150 - rng.range(0, 250)).max(o.floor);
                t.chunks_dropped += db.drop_chunks(cutoff) as u64;
                o.drop_chunks(cutoff);
                assert_eq!(db.ht.floor.max(NEG), o.floor.max(NEG));
            }
            _ => {
                let (a, b) = (now - rng.range(0, 600), now + rng.range(-100, 30));
                let (lo, hi) = (a.min(b), a.max(b));
                let dev = rng.chance(40).then(|| rng.below(8) as u32);
                assert_eq!(
                    sorted_rows(db.ht.scan(lo, hi, dev)),
                    o.raw(lo, hi, dev),
                    "{ctx}: raw scan [{lo},{hi}) {dev:?}"
                );
                for c in &db.caggs {
                    let (blo, bhi) = (time_bucket(c.w, lo), time_bucket(c.w, hi) + c.w);
                    let want = o.cagg(c.w, blo, bhi, dev);
                    assert_eq!(
                        c.read(&mut db.ht, blo, bhi, dev, Mode::Fresh),
                        want,
                        "{ctx}: Fresh read w={}",
                        c.w
                    );
                    t.fresh_checks += 1;
                    // RealTime may only differ inside buckets with pending invalidations
                    let pend = c.merged_pending();
                    let masked = |m: &Buckets| -> Buckets {
                        m.iter()
                            .filter(|(k, _)| !pend.iter().any(|&(a, b)| k.0 >= a && k.0 < b))
                            .map(|(k, v)| (*k, *v))
                            .collect()
                    };
                    let rt = c.read(&mut db.ht, blo, bhi, dev, Mode::RealTime);
                    assert_eq!(
                        masked(&rt),
                        masked(&want),
                        "{ctx}: RealTime read outside pending ranges, w={}",
                        c.w
                    );
                    t.stale_buckets_masked +=
                        (want.len() as i64 - masked(&want).len() as i64).max(0) as u64;
                    t.realtime_checks += 1;
                }
            }
        }
    }
    // final: everything refreshed must match; compression + decompression of every chunk must preserve rows
    db.refresh_all(now + 500);
    db.ht.compress_policy(now + 10_000);
    let all = sorted_rows(db.ht.scan(NEG, now + 10_000, None));
    assert_eq!(
        all,
        o.raw(NEG, now + 10_000, None),
        "seed {seed}: final full scan after compressing everything"
    );
    t.invalidations += db.caggs.iter().map(|c| c.stats.invalidations).sum::<u64>();
    t.rematerialised += db
        .caggs
        .iter()
        .map(|c| c.stats.rematerialised_ranges)
        .sum::<u64>();
    t.decompress_on_delete += db.ht.decompress_on_delete;
    let s = &db.ht.stats;
    t.scan.scans += s.scans;
    t.scan.chunks_total += s.chunks_total;
    t.scan.chunks_scanned += s.chunks_scanned;
    t.scan.segments_seen += s.segments_seen;
    t.scan.segments_skipped += s.segments_skipped;
}

/// Seeds `0..seeds` of the random workload, each against the oracle, then the totals and the pruning statistics.
pub fn random_workloads(seeds: u64) {
    let mut t = Totals::default();
    for seed in 0..seeds {
        run_workload(seed, &mut t);
    }
    println!("\n{seeds} random hypertable workloads vs brute-force oracle: all equal");
    println!(
        "  ops {} (late inserts {}, rejected inserts {}, deletes {}, refreshes {}, compress runs {}, chunks dropped {})",
        t.ops,
        t.late_inserts,
        t.inserts_rejected,
        t.deletes,
        t.refreshes,
        t.compress_runs,
        t.chunks_dropped
    );
    println!(
        "  cagg: fresh checks {}, real-time checks {}, stale buckets masked {}, invalidations {}, re-materialised ranges {}",
        t.fresh_checks,
        t.realtime_checks,
        t.stale_buckets_masked,
        t.invalidations,
        t.rematerialised
    );
    println!("  decompress-on-delete events {}", t.decompress_on_delete);
    println!(
        "  pruning over all scans: chunks scanned {} of {} visited-or-skipped ({:.1}%), segments skipped {} of {}",
        t.scan.chunks_scanned,
        t.scan.chunks_total,
        100.0 * t.scan.chunks_scanned as f64 / t.scan.chunks_total.max(1) as f64,
        t.scan.segments_skipped,
        t.scan.segments_seen
    );
    assert!(
        t.scan.chunks_scanned < t.scan.chunks_total,
        "time predicates must exclude chunks"
    );
    assert!(
        t.stale_buckets_masked > 0
            && t.invalidations > 1000
            && t.decompress_on_delete > 0
            && t.chunks_dropped > 0
    );
}
