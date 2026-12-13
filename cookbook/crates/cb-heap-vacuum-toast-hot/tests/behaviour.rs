use heap_vacuum_toast_hot::heap::*;

fn seed(h: &mut Heap, n: u64) {
    let x = h.begin();
    for id in 0..n {
        h.insert(x, id, id % 4, 0, b"row").unwrap();
    }
    h.commit(x);
}

fn bump_counters(h: &mut Heap, n: u64, rounds: u64, tag_change: bool) {
    for r in 1..=rounds {
        let x = h.begin();
        for id in 0..n {
            h.update(x, id, r, if tag_change { Some((id + r) % 4) } else { None }, None).unwrap();
        }
        h.commit(x);
    }
}

#[test]
fn hot_updates_add_no_index_entries_and_pruning_keeps_the_table_flat() {
    let mut h = Heap::new();
    seed(&mut h, 10);
    let base = h.stats();
    bump_counters(&mut h, 10, 300, false);
    let s = h.stats();
    // A page that is full even after pruning forces an occasional ordinary update (Postgres' fillfactor exists to leave room).
    println!("hot {} cold {} index entries {} -> {}", h.hot_updates, h.cold_updates, base.index_entries, s.index_entries);
    assert!(h.cold_updates * 20 < h.hot_updates, "{} cold of {}", h.cold_updates, h.hot_updates + h.cold_updates);
    assert!(s.index_entries <= base.index_entries + 2 * h.cold_updates as usize, "only the ordinary updates added entries");
    assert!(s.pages <= base.pages + 1, "pruning on page-full kept the table at {} pages (was {})", s.pages, base.pages);
    assert!(h.prunes > 0);
    h.check().unwrap();
    let snap = h.snapshot(0);
    assert_eq!(h.get(3, &snap).unwrap().1, 300);
}

#[test]
fn changing_an_indexed_column_is_not_hot_and_bloats_the_indexes_until_vacuum() {
    let mut h = Heap::new();
    seed(&mut h, 10);
    let base = h.stats();
    bump_counters(&mut h, 10, 100, true);
    let s = h.stats();
    assert!(h.cold_updates > 0 && h.hot_updates < h.cold_updates);
    assert!(s.index_entries > base.index_entries * 20, "{} index entries for 10 live rows", s.index_entries);
    assert!(s.pages > base.pages * 5, "dead versions are not freed by pruning alone when no chain absorbs them: {} pages", s.pages);
    let v = h.vacuum();
    let after = h.stats();
    assert!(v.index_entries_removed > 1000);
    assert_eq!(after.index_entries, 20, "10 rows, two indexes");
    assert_eq!(after.dead_pointers, 0);
    h.check().unwrap();
    let snap = h.snapshot(0);
    assert_eq!(h.scan(&snap).len(), 10);
    // the secondary index still answers, and rechecks the column rather than trusting a stale entry
    let by_tag: usize = (0..4).map(|t| h.by_tag(t, &snap).len()).sum();
    assert_eq!(by_tag, 10);
    // freed slots are reused: more updates do not add pages
    bump_counters(&mut h, 10, 5, false);
    assert!(h.stats().pages <= after.pages + 1);
}

#[test]
fn a_long_running_snapshot_stops_vacuum_from_reclaiming_what_it_can_see() {
    let mut h = Heap::new();
    seed(&mut h, 10);
    let (hold, snap) = h.hold();
    bump_counters(&mut h, 10, 80, false);
    let v1 = h.vacuum();
    let stuck = h.stats();
    // the reader still sees counter 0 on every row, and the old versions are all still there
    assert!((0..10).all(|id| h.get(id, &snap).unwrap().1 == 0));
    assert!(stuck.tuples >= 10 * 80, "{} tuples kept for the reader", stuck.tuples);
    h.release(hold);
    let v2 = h.vacuum();
    let freed = h.stats();
    assert!(freed.tuples <= 20, "{} tuples after the reader left (vacuum 1 freed {}, vacuum 2 freed {})", freed.tuples, v1.pruned_tuples, v2.pruned_tuples);
    h.check().unwrap();
}

#[test]
fn aborted_work_is_invisible_and_cleaned_up() {
    let mut h = Heap::new();
    seed(&mut h, 5);
    let x = h.begin();
    for id in 0..5 {
        h.update(x, id, 99, None, None).unwrap();
    }
    h.insert(x, 50, 0, 0, b"ghost").unwrap();
    h.abort(x);
    let snap = h.snapshot(0);
    assert!((0..5).all(|id| h.get(id, &snap).unwrap().1 == 0));
    assert!(h.get(50, &snap).is_none());
    let v = h.vacuum();
    assert!(v.pruned_tuples >= 6);
    assert_eq!(h.stats().tuples, 5);
    h.check().unwrap();
}

#[test]
fn a_concurrent_writer_gets_a_conflict_not_a_lost_update() {
    let mut h = Heap::new();
    seed(&mut h, 1);
    let (a, b) = (h.begin(), h.begin());
    h.update(a, 0, 1, None, None).unwrap();
    assert_eq!(h.update(b, 0, 2, None, None), Err(Error::Conflict));
    h.commit(a);
    h.abort(b);
}

#[test]
fn big_values_are_compressed_then_chunked_and_unrelated_updates_do_not_copy_them() {
    let mut h = Heap::new();
    let x = h.begin();
    let repetitive = vec![b'a'; 3000];
    let noisy: Vec<u8> = (0..3000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    h.insert(x, 1, 0, 0, &repetitive).unwrap();
    h.insert(x, 2, 0, 0, &noisy).unwrap();
    h.commit(x);
    let s = h.snapshot(0);
    assert_eq!(h.get(1, &s).unwrap().2, repetitive);
    assert_eq!(h.get(2, &s).unwrap().2, noisy);
    // 3000 repeated bytes compress to a few pairs and fit in the tuple; 3000 noisy bytes cannot, and become ~47 chunks of 64
    let chunks = h.stats().toast_chunks;
    assert!((45..=60).contains(&chunks), "{chunks} chunks");
    // an update that does not mention the body keeps the pointer: no new chunks
    let x = h.begin();
    h.update(x, 2, 7, None, None).unwrap();
    h.commit(x);
    assert_eq!(h.stats().toast_chunks, chunks);
    // an update that rewrites it adds a second copy, which the old version still needs until it is dead
    let x = h.begin();
    h.update(x, 2, 8, None, Some(&noisy.iter().rev().copied().collect::<Vec<_>>())).unwrap();
    h.commit(x);
    assert!(h.stats().toast_chunks >= 2 * chunks - 5);
    let v = h.vacuum();
    assert!(v.toast_chunks_removed >= chunks - 5, "{v:?}");
    assert!(h.stats().toast_chunks <= chunks + 2);
}

#[test]
fn without_freezing_forgetting_old_transaction_ids_makes_rows_vanish() {
    let build = |freeze: bool| {
        let mut h = Heap::new();
        seed(&mut h, 20);
        // 300 more transactions pass, so the first is far behind the horizon
        for _ in 0..300 {
            let x = h.begin();
            h.commit(x);
        }
        if freeze {
            assert_eq!(h.vacuum().frozen, 20);
        }
        // the commit log is truncated, as Postgres does once everything old is frozen
        h.clog.truncate(100);
        let snap = h.snapshot(0);
        h.scan(&snap).len()
    };
    assert_eq!(build(true), 20, "frozen tuples are visible without consulting the log");
    assert_eq!(build(false), 0, "unfrozen tuples whose creator the log forgot read as aborted");
}
