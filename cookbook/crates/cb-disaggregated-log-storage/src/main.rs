use disaggregated_log_storage::segment::*;
use disaggregated_log_storage::volume::*;

fn main() {
    println!("== 1. Why 4 of 6, in three zones ==");
    println!("write quorum {WRITE_Q}, read quorum {READ_Q}, copies {N}: {WRITE_Q}+{READ_Q} > {N} so a recovery read sees every durable write,");
    println!("and {WRITE_Q}+{WRITE_Q} > {N} so two primaries cannot both commit.\n");
    println!("{:<34} {:>7} {:>7}", "failure", "writes", "reads");
    let cases: Vec<(&str, Vec<usize>)> = vec![
        ("none", vec![]),
        ("one segment", vec![0]),
        ("one zone (2 segments)", vec![0, 1]),
        ("one zone + one more segment", vec![0, 1, 2]),
        ("two zones", vec![0, 1, 2, 3]),
    ];
    for (name, down) in cases {
        let live = N - down.len();
        println!("{:<34} {:>7} {:>7}", name, if live >= WRITE_Q { "yes" } else { "NO" }, if live >= READ_Q { "yes" } else { "NO" });
    }

    println!("\n== 2. Shipping the log instead of pages ==");
    let mut v = Volume::new(7);
    let mut p = Primary::new(1);
    let n = 2000u64;
    let mut last = 0;
    for i in 0..n {
        last = p.write(&mut v, (i % 50) as u32, Op::Add { slot: (i % 8) as u8, delta: 1 }, true).unwrap();
    }
    p.commit(&mut v, last, 10).unwrap();
    let log_bytes = v.records_sent as usize * RECORD_BYTES;
    // A database that ships dirty pages writes each modified page to every replica at least once per checkpoint, and the 50
    // pages here are dirtied in every one of 40 checkpoints in the same interval.
    let page_bytes = 6 * PAGE_BYTES * 50 * 40;
    println!("{n} updates, 6 replicas: {} records sent = {} KB over the network", v.records_sent, log_bytes / 1024);
    println!("shipping the 50 dirty pages at 40 checkpoints to 6 replicas instead: {} KB ({}x more)", page_bytes / 1024, page_bytes / log_bytes);

    println!("\n== 3. Pages on demand, and how much replay costs ==");
    let before: u64 = v.segs.iter().map(|s| s.applied_for_reads).sum();
    let page = p.read(&mut v, 3, last).unwrap();
    let cold = v.segs.iter().map(|s| s.applied_for_reads).sum::<u64>() - before;
    println!("page 3 at the last LSN: {:?} (replayed {cold} records)", &page[..8]);
    v.coalesce();
    let before: u64 = v.segs.iter().map(|s| s.applied_for_reads).sum();
    let again = p.read(&mut v, 3, last).unwrap();
    let warm = v.segs.iter().map(|s| s.applied_for_reads).sum::<u64>() - before;
    assert_eq!(page, again);
    println!("after the background coalesce: replayed {warm} records, same page");
    assert!(warm < cold);

    println!("\n== 4. A lost zone, then a crashed primary ==");
    let mut v = Volume::new(11);
    v.drop_pct = 20;
    let mut p = Primary::new(1);
    let mut acked = vec![];
    for i in 0..300u64 {
        if i == 100 {
            v.fail_zone(2);
            println!("zone 2 lost at record 100: writes continue with 4 segments");
        }
        let l = p.write(&mut v, (i % 10) as u32, Op::Add { slot: 0, delta: 1 }, true).unwrap();
        if p.commit(&mut v, l, 50).is_ok() {
            acked.push(l);
        }
    }
    println!("{} commits acknowledged with 20% of messages lost; VDL {}", acked.len(), p.vdl);
    // The old primary was mid-flight when it died: record VDL+2 reached two segments, VDL+1 reached none. The chain has a hole,
    // so recovery must cut the log at the hole and throw the stray record away.
    for s in 0..2 {
        let r = Record { lsn: p.vdl + 2, page: 0, op: Op::Add { slot: 0, delta: 999 }, cpl: true };
        let _ = v.segs[s].put(r, p.epoch);
    }
    let stray = p.vdl + 2;
    v.restore_segment(4);
    v.restore_segment(5);
    let mut np = Primary::recover(&mut v).unwrap();
    println!("recovered: epoch {}, VDL {} (every acknowledged commit survives: {})", np.epoch, np.vdl, np.vdl >= *acked.last().unwrap());
    assert!(np.vdl >= *acked.last().unwrap());
    assert!(v.live().iter().all(|&i| !v.segs[i].records.contains_key(&stray)));
    println!("the stray record {stray} is gone from every segment");
    let stale = p.write(&mut v, 0, Op::Add { slot: 0, delta: 1 }, true);
    println!("the old primary tries to write: {stale:?}");
    assert_eq!(stale, Err(WriteError::Fenced));
    let l = np.write(&mut v, 0, Op::Add { slot: 0, delta: 1 }, true).unwrap();
    np.commit(&mut v, l, 10).unwrap();
    println!("the new primary wrote LSN {l} and committed it");
    println!("\nall assertions passed");
}
