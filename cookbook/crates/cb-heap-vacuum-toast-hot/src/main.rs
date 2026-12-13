use heap_vacuum_toast_hot::heap::*;

fn seed(h: &mut Heap, n: u64) {
    let x = h.begin();
    for id in 0..n {
        h.insert(x, id, id % 4, 0, b"row").unwrap();
    }
    h.commit(x);
}

fn bump(h: &mut Heap, n: u64, rounds: u64, tag_change: bool) {
    for r in 1..=rounds {
        let x = h.begin();
        for id in 0..n {
            h.update(x, id, r, if tag_change { Some((id + r) % 4) } else { None }, None).unwrap();
        }
        h.commit(x);
    }
}

fn line(label: &str, s: &TableStats) {
    println!("   {label:<34} pages {:>3}  tuples {:>4}  redirects {:>2}  dead stubs {:>3}  index entries {:>4}", s.pages, s.tuples, s.redirects, s.dead_pointers, s.index_entries);
}

fn main() {
    println!("== 1. 3000 updates of 10 rows, counter column only (HOT)");
    let mut h = Heap::new();
    seed(&mut h, 10);
    line("before", &h.stats());
    bump(&mut h, 10, 300, false);
    line("after (no VACUUM ever ran)", &h.stats());
    println!("   {} HOT updates, {} ordinary, {} opportunistic prunes", h.hot_updates, h.cold_updates, h.prunes);
    assert!(h.cold_updates * 20 < h.hot_updates);

    println!("== 2. the same updates, but each also changes an indexed column (never HOT)");
    let mut h = Heap::new();
    seed(&mut h, 10);
    bump(&mut h, 10, 100, true);
    line("after 1000 updates, no VACUUM", &h.stats());
    let v = h.vacuum();
    line("after VACUUM", &h.stats());
    println!("   VACUUM pruned {} tuples, removed {} index entries, freed {} stubs", v.pruned_tuples, v.index_entries_removed, v.dead_pointers_removed);
    assert_eq!(h.stats().index_entries, 20);

    println!("== 3. a long-running snapshot holds the horizon back");
    let mut h = Heap::new();
    seed(&mut h, 10);
    let (hold, snap) = h.hold();
    bump(&mut h, 10, 80, false);
    h.vacuum();
    line("VACUUM with the reader still open", &h.stats());
    println!("   the reader still sees counter {} on row 3; the writer sees {}", h.get(3, &snap).unwrap().1, h.get(3, &h.snapshot(0)).unwrap().1);
    h.release(hold);
    h.vacuum();
    line("VACUUM after the reader left", &h.stats());
    assert!(h.stats().tuples <= 20);

    println!("== 4. TOAST");
    let mut h = Heap::new();
    let x = h.begin();
    h.insert(x, 1, 0, 0, &vec![b'a'; 3000]).unwrap();
    let noisy: Vec<u8> = (0..3000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    h.insert(x, 2, 0, 0, &noisy).unwrap();
    h.commit(x);
    let chunks = h.stats().toast_chunks;
    println!("   3000 repeated bytes: stored inline compressed; 3000 noisy bytes: {chunks} chunks of 64 bytes in the toast table");
    let x = h.begin();
    h.update(x, 2, 1, None, None).unwrap();
    h.commit(x);
    println!("   an update that leaves the body alone: chunks {} -> {} (the pointer is reused)", chunks, h.stats().toast_chunks);
    assert_eq!(chunks, h.stats().toast_chunks);

    println!("== 5. freezing before the commit log is truncated");
    for freeze in [false, true] {
        let mut h = Heap::new();
        seed(&mut h, 20);
        for _ in 0..300 {
            let x = h.begin();
            h.commit(x);
        }
        if freeze {
            h.vacuum();
        }
        h.clog.truncate(100);
        println!("   {} VACUUM: {} of 20 rows still visible after the log was truncated", if freeze { "with   " } else { "without" }, h.scan(&h.snapshot(0)).len());
    }
    println!("all assertions passed");
}
