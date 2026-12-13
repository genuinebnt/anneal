use dbperf_lsm::bloom::Bloom;
use dbperf_lsm::lsm::*;
use dbperf_lsm::memtable::*;
use perf_measure::rng::Rng;
use std::collections::BTreeMap;

fn value(r: &mut Rng, max: u64) -> Vec<u8> {
    let n = 1 + r.below(max) as usize;
    (0..n).map(|_| r.below(256) as u8).collect()
}

fn drive(cfg: Config, ops: usize, keys: u64, vmax: u64, seed: u64) -> (Lsm, BTreeMap<u64, Vec<u8>>) {
    let mut lsm = Lsm::new(cfg);
    let mut oracle = BTreeMap::new();
    let mut r = Rng(seed);
    for i in 0..ops {
        let k = r.below(keys);
        let v = value(&mut r, vmax);
        oracle.insert(k, v.clone());
        lsm.put(k, v);
        if i % 997 == 0 {
            let q = r.below(keys);
            assert_eq!(lsm.get(q), oracle.get(&q).cloned(), "mid-run read of {q} at op {i}");
        }
    }
    (lsm, oracle)
}

fn check_all(lsm: &mut Lsm, oracle: &BTreeMap<u64, Vec<u8>>, keys: u64) {
    for k in 0..keys + 50 {
        assert_eq!(lsm.get(k), oracle.get(&k).cloned(), "key {k}");
    }
}

fn cfgs() -> Vec<Config> {
    let mut v = vec![];
    for policy in [Policy::Leveled(4), Policy::Tiered(3), Policy::Leveled(10)] {
        for slice in [None, Some(7), Some(100_000)] {
            for sep in [None, Some(40)] {
                for bpk in [0u32, 10] {
                    v.push(Config { mem_bytes: 2048, block_size: 256, bits_per_key: bpk, policy, separate_at: sep, slice });
                }
            }
        }
    }
    v
}

#[test]
fn every_configuration_matches_a_btreemap_during_and_after_compaction() {
    for (n, cfg) in cfgs().into_iter().enumerate() {
        let (mut lsm, oracle) = drive(cfg, 6000, 900, 120, n as u64);
        check_all(&mut lsm, &oracle, 900); // with compactions possibly still running
        lsm.settle();
        check_all(&mut lsm, &oracle, 900);
    }
}

#[test]
fn leveled_keeps_one_run_per_level_and_tiered_fewer_than_t() {
    let base = Config { mem_bytes: 2048, block_size: 256, bits_per_key: 10, policy: Policy::Leveled(4), separate_at: None, slice: None };
    let (mut l, _) = drive(base, 8000, 3000, 60, 1);
    l.settle();
    assert!(l.runs().iter().all(|&n| n <= 1), "{:?}", l.runs());
    assert!(l.runs().len() >= 3, "the test should reach several levels: {:?}", l.runs());
    let (mut t, _) = drive(Config { policy: Policy::Tiered(3), ..base }, 8000, 3000, 60, 1);
    t.settle();
    assert!(t.runs().iter().all(|&n| n < 3), "{:?}", t.runs());
}

#[test]
fn tiered_writes_less_than_leveled_and_reads_more_runs() {
    let base = Config { mem_bytes: 8192, block_size: 512, bits_per_key: 0, policy: Policy::Leveled(8), separate_at: None, slice: None };
    let (mut lv, _) = drive(base, 30_000, 20_000, 60, 5);
    let (mut tr, _) = drive(Config { policy: Policy::Tiered(4), ..base }, 30_000, 20_000, 60, 5);
    lv.settle();
    tr.settle();
    assert!(tr.stats.table_bytes_written < lv.stats.table_bytes_written, "{} vs {}", tr.stats.table_bytes_written, lv.stats.table_bytes_written);
    let (a, b) = (lv.runs().iter().sum::<usize>(), tr.runs().iter().sum::<usize>());
    assert!(b > a, "tiered should hold more runs: {b} vs {a}");
}

#[test]
fn separation_moves_large_values_out_of_the_tree() {
    let base = Config { mem_bytes: 16384, block_size: 1024, bits_per_key: 10, policy: Policy::Leveled(8), separate_at: None, slice: None };
    let mut r = Rng(2);
    let mut run = |sep| {
        let mut l = Lsm::new(Config { separate_at: sep, ..base });
        for _ in 0..20_000 {
            let k = r.below(8000);
            l.put(k, vec![7u8; 1024]);
        }
        l.settle();
        l
    };
    let inline = run(None);
    let sep = run(Some(256));
    assert!(sep.stats.table_bytes_written * 10 < inline.stats.table_bytes_written);
    assert!(sep.stats.vlog_bytes > 0);
}

#[test]
fn bloom_has_no_false_negatives_and_the_expected_false_positive_rate() {
    for bpk in [4u32, 8, 10, 14] {
        let mut b = Bloom::new(50_000, bpk);
        for k in 0..50_000u64 {
            b.insert(k * 3);
        }
        assert!((0..50_000u64).all(|k| b.may_contain(k * 3)));
        let fp = (0..200_000u64).filter(|k| b.may_contain(1_000_000_000 + k)).count() as f64 / 200_000.0;
        let theory = (1.0 - (-(0.693 * bpk as f64).round() * 1.0 / bpk as f64).exp()).powf((0.693 * bpk as f64).round());
        assert!(fp < theory * 2.0 + 0.001, "bpk {bpk}: measured {fp}, theory {theory}");
    }
    assert!(Bloom::new(10, 0).may_contain(5));
}

#[test]
fn both_memtables_return_the_same_sorted_newest_values() {
    let mut o = Ordered::default();
    let mut h = HashLog::default();
    let mut r = Rng(8);
    for _ in 0..5000 {
        let (k, v) = (r.below(700), value(&mut r, 20));
        o.put(k, v.clone());
        h.put(k, v);
    }
    for k in 0..720 {
        assert_eq!(o.get(k), h.get(k));
    }
    assert_eq!(o.len(), h.len());
    assert_eq!(o.drain_sorted(), h.drain_sorted());
}

/// The same tree with its tables in files: every read path goes through the encoding and `pread`.
#[test]
fn a_tree_on_disk_matches_a_btreemap_and_removes_its_replaced_files() {
    let dir = std::env::temp_dir().join(format!("dbperf-lsm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = || std::fs::read_dir(&dir).unwrap().count();
    for (n, cfg) in cfgs().into_iter().enumerate().step_by(5) {
        let mut lsm = Lsm::on_disk(cfg, &dir);
        let mut oracle = BTreeMap::new();
        let mut r = Rng(n as u64);
        for i in 0..3000 {
            let k = r.below(900);
            let v = value(&mut r, 120);
            oracle.insert(k, v.clone());
            lsm.put(k, v);
            if i % 101 == 0 {
                let q = r.below(900);
                assert_eq!(lsm.get(q), oracle.get(&q).cloned(), "mid-run read of {q} at op {i}");
            }
        }
        lsm.settle();
        check_all(&mut lsm, &oracle, 900);
        assert_eq!(files(), lsm.runs().iter().sum::<usize>(), "one file per live table");
        drop(lsm);
        assert_eq!(files(), 0);
    }
    std::fs::remove_dir(&dir).unwrap();
}
