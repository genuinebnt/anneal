use cow_btree::crashtest;

#[test]
fn every_crash_point_opens_to_a_committed_version() {
    let mut txns = Vec::new();
    for round in 1..=12u64 {
        let tx: Vec<(u64, u64)> = (0..30).map(|i| ((i * 7 + round * 3) % 90, if (i + round) % 5 == 0 { 0 } else { round * 100 + i })).collect();
        txns.push(tx);
    }
    let rep = crashtest::run(&txns, 42).unwrap();
    assert!(rep.states > 1000, "{rep:?}");
    assert!(rep.opened_previous > 0 && rep.opened_in_flight > 0, "{rep:?}");
    println!("{rep:?}");
}

#[test]
fn a_torn_meta_page_is_rejected_and_the_previous_version_opens() {
    use cow_btree::tree::*;
    let mut db = Db::create();
    db.write(|t| t.put(1, 10));
    db.write(|t| t.put(1, 20));
    // Tear the meta write of the last commit: the trace ends [..., Write(meta), Sync]; crash just before the sync.
    let upto = db.disk.trace.len() - 1;
    for tear in [1, 8, 24, 47] {
        let file = db.disk.crash_at(upto, u64::MAX, tear);
        let opened = Db::open(file).unwrap();
        assert_eq!(opened.get(1), Some(10), "tear {tear}: the half-written meta page must fail its checksum");
    }
    let whole = Db::open(db.disk.crash_at(upto, u64::MAX, 0)).unwrap();
    assert_eq!(whole.get(1), Some(20), "all 256 bytes landed, so the new version is committed even without the sync");
}
