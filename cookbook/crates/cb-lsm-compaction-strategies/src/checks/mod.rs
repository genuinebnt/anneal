//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, printing their tables as they go. Each panics with a message that names the policy when
//! something is wrong.

mod workload; // the seeded workloads, the model and the harness

use crate::{Bloom, FilterMode, KEYS, LN2, M, Policy, Rng, T, Tree, mix, monkey_bits_per_key};
pub use workload::{ReadCost, Report};
use workload::{WORKLOADS, measure, run_workload, verify};

/// One row per workload, one cell per policy (in the order of [`POLICIES`]): the run's report and the read costs measured
/// on its final tree.
pub type Matrix = Vec<Vec<(Report, ReadCost)>>;

/// The four policies every workload runs under, with their names in the tables.
const POLICIES: [Policy; 4] = [
    Policy::Leveled,
    Policy::SizeTiered,
    Policy::Lazy,
    Policy::Fifo {
        cap: 1500,
        ttl: None,
    },
];
const NAMES: [&str; 4] = ["leveled", "size-tiered", "lazy-leveling", "fifo(cap 1500)"];

/// A bloom filter's false-positive rate is near the textbook value, and Monkey spends the same memory for a smaller sum
/// of false-positive rates.
pub fn check_bloom_and_monkey() {
    // Bloom filter: measured false-positive rate near the textbook (0.6185)^bpk.
    let keys: Vec<u64> = (0..20_000).map(|i| mix(i) | 1).collect();
    let b = Bloom::build(&keys, 10.0).unwrap();
    assert!(keys.iter().all(|&k| b.maybe(k)), "no false negatives");
    let fp = (0..50_000u64)
        .filter(|&i| b.maybe(mix(i + 1_000_000) & !1))
        .count() as f64
        / 50_000.0;
    println!(
        "bloom: 10 bits/key, k={}, measured false-positive rate {:.3}% (theory {:.3}%)",
        b.k,
        fp * 100.0,
        100.0 * 0.6185f64.powf(10.0)
    );
    assert!(fp < 0.02);
    // Monkey allocation: same memory, strictly smaller sum of false-positive rates, deeper runs get fewer bits per key.
    let sizes = [512usize, 2048, 8192, 32768];
    let budget = 5.0 * sizes.iter().sum::<usize>() as f64;
    let bpk = monkey_bits_per_key(&sizes, budget);
    let used: f64 = sizes.iter().zip(&bpk).map(|(&n, &b)| n as f64 * b).sum();
    assert!(
        (used - budget).abs() / budget < 1e-6,
        "monkey spends exactly the budget"
    );
    assert!(
        bpk.windows(2).all(|w| w[0] >= w[1]),
        "bigger (deeper) runs get fewer bits per key: {bpk:?}"
    );
    let sum_p = |v: &[f64]| v.iter().map(|b| (-b * LN2 * LN2).exp()).sum::<f64>();
    let (pm, pu) = (sum_p(&bpk), sum_p(&[5.0; 4]));
    println!(
        "monkey allocation over runs {sizes:?}: bits/key {:?} -> sum of FPRs {pm:.3} vs uniform {pu:.3}",
        bpk.iter()
            .map(|b| (b * 100.0).round() / 100.0)
            .collect::<Vec<_>>()
    );
    assert!(pm < pu);
}

/// Runs every workload under every policy, checking each get and each flush against the model, and prints the table.
pub fn run_matrix() -> Matrix {
    let mut reports: Vec<Vec<(Report, ReadCost)>> = Vec::new();
    println!(
        "\n20000 ops per cell, M={M} entries/memtable, T={T}, {KEYS} key ranks, 5 bits/key uniform bloom, every get checked against a BTreeMap"
    );
    for (wi, w) in WORKLOADS.iter().enumerate() {
        let mut row = Vec::new();
        println!(
            "\nworkload: {}  ({}% put, {}% delete, rest get)",
            w.name, w.put_pct, w.del_pct
        );
        println!(
            "{:<15} {:>6} {:>7} {:>7} {:>5} {:>5} {:>9} {:>9} {:>8} {:>9}",
            "policy",
            "WA",
            "SA end",
            "SA max",
            "runs",
            "lvls",
            "IO/hit",
            "IO/miss",
            "scan IO",
            "forgot"
        );
        for (pi, &p) in POLICIES.iter().enumerate() {
            let verify_every = if wi == 0 { 1 } else { 4 };
            let mut rep = run_workload(p, *w, 20_000, verify_every, 0x15a + wi as u64);
            let rc = measure(&mut rep.tree, &rep.model);
            let lv = rep.tree.levels.iter().filter(|l| !l.is_empty()).count();
            println!(
                "{:<15} {:>6.2} {:>7.2} {:>7.2} {:>5} {:>5} {:>9.2} {:>9.2} {:>8.1} {:>9}",
                NAMES[pi],
                rep.wa,
                rep.sa,
                rep.max_sa,
                rep.tree.run_count(),
                lv,
                rc.hit_io,
                rc.miss_io,
                rc.scan_seeks,
                rep.forgotten
            );
            row.push((rep, rc));
        }
        reports.push(row);
    }
    reports
}

/// The textbook trade-offs, on the two write-heavy workloads.
pub fn check_tradeoffs(reports: &Matrix) {
    for wi in 0..2 {
        let r = &reports[wi];
        let (lev, tier, lazy, fifo) = (&r[0], &r[1], &r[2], &r[3]);
        let n = WORKLOADS[wi].name;
        assert!(
            lev.0.wa > tier.0.wa,
            "{n}: leveled write amp {:.2} must exceed tiered {:.2}",
            lev.0.wa,
            tier.0.wa
        );
        assert!(
            lev.0.sa < tier.0.sa,
            "{n}: leveled space amp {:.2} must be below tiered {:.2}",
            lev.0.sa,
            tier.0.sa
        );
        assert!(lev.0.max_sa < tier.0.max_sa);
        assert!(
            lazy.0.wa < lev.0.wa,
            "{n}: lazy leveling writes less than leveled"
        );
        assert!(
            lev.1.scan_seeks < tier.1.scan_seeks,
            "{n}: scans visit fewer runs under leveling"
        );
        assert_eq!(
            fifo.0.tree.st.compact_written, 0,
            "FIFO never rewrites anything"
        );
        assert!(
            fifo.0.wa < tier.0.wa && fifo.0.wa <= 1.0,
            "so its write amp (only memtable-absorbed flushes) is the lowest"
        );
        assert!(fifo.0.forgotten > 0, "and it forgets old data");
        assert!(lev.0.forgotten == 0 && tier.0.forgotten == 0 && lazy.0.forgotten == 0);
    }
    println!(
        "\nasserted on both write-heavy workloads: WA leveled > lazy and > tiered; SA leveled < tiered; scan IO leveled < tiered; FIFO never compacts and is lossy"
    );
}

/// Bloom filters: none against uniform against Monkey at equal memory, on the zipf write-heavy final trees.
pub fn check_filters(reports: &mut Matrix) {
    println!(
        "\nIO per lookup of an ABSENT key (zipf write-heavy final trees); uniform and Monkey use the same total memory:"
    );
    println!(
        "{:<15} {:>9} {:>12} {:>12} {:>14}",
        "policy", "no bloom", "uniform 5b", "monkey 5b", "filter Kbit"
    );
    let mut cost = Vec::new();
    for (pi, &name) in NAMES.iter().take(3).enumerate() {
        let (rep, _) = &mut reports[0][pi];
        let mut c = [0.0; 3];
        let mut bits = 0;
        for (mi, mode) in [
            FilterMode::None,
            FilterMode::Uniform(5.0),
            FilterMode::Monkey(5.0),
        ]
        .into_iter()
        .enumerate()
        {
            rep.tree.apply_filters(mode);
            if mi == 2 {
                bits = rep.tree.filter_bits();
            }
            c[mi] = measure(&mut rep.tree, &rep.model).miss_io;
        }
        let ub = {
            rep.tree.apply_filters(FilterMode::Uniform(5.0));
            rep.tree.filter_bits()
        };
        println!(
            "{:<15} {:>9.2} {:>12.2} {:>12.2} {:>7.1}/{:<6.1}",
            name,
            c[0],
            c[1],
            c[2],
            bits as f64 / 1000.0,
            ub as f64 / 1000.0
        );
        assert!(
            c[0] > c[1] && c[1] > 0.0,
            "{name}: a bloom filter must cut absent-key IO ({:.2} -> {:.2})",
            c[0],
            c[1]
        );
        assert!(
            (bits as f64) < ub as f64 * 1.05,
            "{name}: Monkey must not use more memory than uniform"
        );
        cost.push(c);
    }
    assert!(
        cost[0][2] < cost[0][1],
        "leveled: Monkey beats uniform at equal memory ({:.3} vs {:.3})",
        cost[0][2],
        cost[0][1]
    );
    assert!(
        cost[2][2] < cost[2][1],
        "lazy: Monkey beats uniform at equal memory ({:.3} vs {:.3})",
        cost[2][2],
        cost[2][1]
    );
    assert!(
        cost[0][1] < cost[1][1],
        "with blooms, leveled does fewer absent-key reads than tiered (more runs)"
    );
    assert!(cost[0][0] < cost[1][0], "and without blooms too");
}

/// Tombstones: merges keep the ones that still shadow an older version, and a major compaction drops them all.
pub fn check_tombstones(reports: &mut Matrix) {
    println!("\ntombstones: zipf write-heavy run, leveled");
    let (rep, _) = &mut reports[0][0];
    let (dropped, kept) = (rep.tree.st.tombstones_dropped, rep.tree.st.tombstones_kept);
    let before = rep.tree.tombstones();
    println!(
        "  merges dropped {dropped} tombstones and had to keep {kept} (older versions still lived deeper); {before} tombstones in the tree now"
    );
    assert!(dropped > 0 && kept > 0);
    let mut full = rep.tree.clone();
    let live = rep.model.live.len();
    full.apply_filters(FilterMode::Uniform(5.0));
    full.flush();
    full.major_compact();
    let after = full.tombstones();
    println!(
        "  after a major compaction to one run: {after} tombstones, {} entries for {live} live keys",
        full.total_entries()
    );
    assert_eq!(after, 0, "at the bottom of the tree every tombstone can go");
    assert_eq!(
        full.total_entries(),
        live,
        "and space amplification is exactly 1"
    );
    verify(&mut full, &rep.model, true);
}

/// The TTL flavour of FIFO expires whole tables and never rewrites anything.
pub fn check_fifo_ttl() {
    let mut t = Tree::new(Policy::Fifo {
        cap: usize::MAX,
        ttl: Some(1500),
    });
    let mut rng = Rng(9);
    for i in 0..10_000u64 {
        t.put(2 * rng.below(KEYS) as u64);
        let _ = i;
    }
    println!(
        "\nFIFO with TTL of 1500 writes: {} tables expired whole, {} remain, write amp {:.2}",
        t.dropped_tables,
        t.run_count(),
        t.st.flush_written as f64 / t.st.user_writes as f64
    );
    assert!(t.dropped_tables > 0 && t.runs().all(|s| t.seq - s.max_seq <= 1500 + M as u64));
}
