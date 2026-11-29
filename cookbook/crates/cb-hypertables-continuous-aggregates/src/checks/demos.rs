//! Three worked cases: gapfill with every fill rule, chunk exclusion and compression on a fixed dataset, and one
//! continuous aggregate through a late row, a refresh and retention.

use crate::cagg::Mode;
use crate::checks::random::Rng;
use crate::db::Db;
use crate::gapfill::{Fill, gapfill, gapfill_oracle};
use crate::hypertable::{Hypertable, ScanStats};
use crate::rows::{Row, time_bucket};

pub fn test_gapfill(rng: &mut Rng) {
    for case in 0..3000 {
        let w = [1i64, 5, 10][rng.below(3) as usize];
        let n = rng.below(12);
        let mut present: Vec<i64> = (0..n).map(|_| rng.range(-5, 40) * w).collect();
        present.sort();
        present.dedup();
        let sparse: Vec<(i64, f64)> = present
            .into_iter()
            .map(|b| (b, rng.range(-20, 20) as f64 * 0.5))
            .collect();
        let (start, end) = (rng.range(-3, 20) * w, rng.range(0, 45) * w);
        for fill in [Fill::Null, Fill::Zero, Fill::Locf, Fill::Linear] {
            assert_eq!(
                gapfill(&sparse, start, end, w, fill),
                gapfill_oracle(&sparse, start, end, w, fill),
                "case {case} {fill:?}"
            );
        }
    }
    // worked example: values at buckets 10 and 40 (width 10), window [0, 60)
    let sparse = [(10, 1.0), (40, 4.0)];
    let show = |f| {
        gapfill(&sparse, 0, 60, 10, f)
            .iter()
            .map(|&(_, v)| v)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        show(Fill::Null),
        [None, Some(1.0), None, None, Some(4.0), None]
    );
    assert_eq!(
        show(Fill::Zero),
        [
            Some(0.0),
            Some(1.0),
            Some(0.0),
            Some(0.0),
            Some(4.0),
            Some(0.0)
        ]
    );
    assert_eq!(
        show(Fill::Locf),
        [None, Some(1.0), Some(1.0), Some(1.0), Some(4.0), Some(4.0)]
    );
    assert_eq!(
        show(Fill::Linear),
        [None, Some(1.0), Some(2.0), Some(3.0), Some(4.0), None]
    );
    // LOCF may reach before the window: the carried value comes from outside it
    assert_eq!(
        gapfill(&sparse, 20, 40, 10, Fill::Locf),
        vec![(20, Some(1.0)), (30, Some(1.0))]
    );
    println!("gapfill (null/zero/locf/linear) vs O(n*m) oracle on 3000 random sparse series: ok");
    println!(
        "  window [0,60) over buckets {{10: 1.0, 40: 4.0}}: null {:?}\n  locf {:?}\n  linear {:?}",
        show(Fill::Null),
        show(Fill::Locf),
        show(Fill::Linear)
    );
    assert_eq!(
        (
            time_bucket(10, -1),
            time_bucket(10, -10),
            time_bucket(10, -11),
            time_bucket(10, 9),
            time_bucket(10, 10)
        ),
        (-10, -10, -20, 0, 10)
    );
}

pub fn demo_pruning_and_compression(rng: &mut Rng) {
    println!("\npruning and compression demo: 1 device-day per chunk, 30 devices, 200 chunks");
    let mut ht = Hypertable::new(1000, 4);
    let n_chunks = 200;
    for slot in 0..n_chunks {
        for dev in 0..30u32 {
            for k in 0..40 {
                // slowly varying sensor with two decimals-ish steps (Gorilla-friendly)
                let v = 20.0 + dev as f64 * 0.5 + ((slot * 40 + k) as f64 / 7.0).sin() * 0.25;
                ht.insert(Row {
                    ts: slot * 1000 + k * 25,
                    dev,
                    bits: ((v * 4.0).round() / 4.0).to_bits(),
                });
            }
        }
    }
    let (raw0, stored0) = ht.storage();
    assert_eq!(raw0, stored0);
    let rows_total: usize = ht.chunks.values().map(|c| c.row_count()).sum();
    // time predicate: 1 hour of 200
    ht.stats = ScanStats::default();
    let a = ht.scan(50_000, 52_000, None);
    println!(
        "  time range covering 2 slots:   chunks scanned {}/{}",
        ht.stats.chunks_scanned, ht.stats.chunks_total
    );
    assert_eq!(
        (ht.stats.chunks_scanned, ht.stats.chunks_total),
        (8, 800),
        "2 slots x 4 space partitions of 200 slots x 4"
    );
    // time + device predicate: space partition prunes too
    ht.stats = ScanStats::default();
    let b = ht.scan(50_000, 52_000, Some(7));
    println!(
        "  + device = 7 (space prune):    chunks scanned {}/{}",
        ht.stats.chunks_scanned, ht.stats.chunks_total
    );
    assert_eq!(ht.stats.chunks_scanned, 2);
    assert!(b.iter().all(|r| r.dev == 7) && b.len() == 80 && a.len() == 30 * 80);
    // compress everything older than slot 190
    let n = ht.compress_policy(190_000);
    let (raw, stored) = ht.storage();
    println!(
        "  compressed {n} chunks: {raw} B raw-equivalent -> {stored} B stored ({:.1}x); {rows_total} rows",
        raw as f64 / stored as f64
    );
    assert!(raw as f64 / stored as f64 > 1.8);
    // segment-by / segment metadata: a device + narrow time predicate on a compressed chunk skips most segments
    ht.stats = ScanStats::default();
    let c = ht.scan(10_000, 10_100, Some(3));
    println!(
        "  device=3, 100ms window on a compressed chunk: segments skipped {}/{}",
        ht.stats.segments_skipped, ht.stats.segments_seen
    );
    assert_eq!(c.len(), 4);
    assert!(ht.stats.segments_skipped * 2 >= ht.stats.segments_seen);
    // retention
    let before = ht.chunks.len();
    let dropped = ht.drop_chunks_below(150_000);
    println!(
        "  drop_chunks below slot 150: {dropped} of {before} chunks removed in O(chunks), no per-row work"
    );
    assert_eq!(dropped, 150 * 4);
    let _ = rng.next();
}

pub fn demo_cagg() {
    println!("\ncontinuous aggregate demo (bucket 10, chunk 100):");
    let mut db = Db::new(100, 1, &[10]);
    let ins = |db: &mut Db, ts: i64, v: f64| {
        db.insert(&[Row {
            ts,
            dev: 1,
            bits: v.to_bits(),
        }])
        .unwrap()
    };
    for ts in (0..100).step_by(5) {
        ins(&mut db, ts, 1.0);
    }
    db.refresh_all(60); // materialises buckets 0..60
    let read = |db: &mut Db, mode| db.caggs[0].read(&mut db.ht, 0, 100, None, mode);
    let m = read(&mut db, Mode::RealTime);
    assert_eq!(m[&(30, 1)].count, 2);
    assert_eq!(db.caggs[0].wm, 60);
    // late arrival into bucket 30 (materialised): invalidation logged, RealTime still stale, Fresh and refresh correct
    ins(&mut db, 33, 100.0);
    assert_eq!(db.caggs[0].merged_pending(), vec![(30, 40)]);
    assert_eq!(
        read(&mut db, Mode::RealTime)[&(30, 1)].count,
        2,
        "stale until refresh (materialised part only)"
    );
    assert_eq!(read(&mut db, Mode::Fresh)[&(30, 1)].count, 3);
    // arrival in the tail (>= watermark): needs no invalidation, real-time part sees it at once
    ins(&mut db, 71, 7.0);
    assert_eq!(db.caggs[0].merged_pending(), vec![(30, 40)]);
    assert_eq!(read(&mut db, Mode::RealTime)[&(70, 1)].count, 3);
    db.refresh_all(60);
    assert!(db.caggs[0].pending.is_empty());
    assert_eq!(
        read(&mut db, Mode::RealTime)[&(30, 1)],
        read(&mut db, Mode::Fresh)[&(30, 1)]
    );
    println!(
        "  late row at t=33 -> invalidation (30,40); RealTime stale (count 2), Fresh/refresh see count 3; tail row t=71 needs no log entry"
    );
    // retention keeps the rollup: drop raw chunks, buckets stay
    let kept = read(&mut db, Mode::Fresh)[&(0, 1)];
    db.drop_chunks(100);
    assert_eq!(db.ht.scan(0, 100, None).len(), 0, "raw rows are gone");
    assert_eq!(
        read(&mut db, Mode::Fresh)[&(0, 1)],
        kept,
        "rollup survives retention"
    );
    println!(
        "  after drop_chunks(100): raw rows 0 but bucket 0 still {{count {}, sum {}}}",
        kept.count, kept.sum
    );
}
