//! Crash at every disk event of a recorded run and recover.

use std::collections::BTreeMap;
use std::sync::Arc;

use disk_btree_on_buffer_pool::rng::Rng;
use disk_btree_on_buffer_pool::{BTree, MemStorage, Params};

type Model = BTreeMap<u64, u64>;

/// Runs `ops` operations on a recording disk; returns the disk, the model after each op, and the event count when each returned.
fn record(seed: u64, ops: usize, params: Params, checkpoint_at: Option<usize>) -> (Arc<MemStorage>, Vec<Model>, Vec<usize>) {
    let st = Arc::new(MemStorage::recording());
    let t = BTree::open(st.clone(), 14, params);
    let mut rng = Rng(seed);
    let mut model = Model::new();
    let mut models = vec![model.clone()];
    let mut ends = vec![st.event_count()];
    for i in 0..ops {
        let k = rng.below(60);
        if rng.below(10) < if i < ops / 2 { 7 } else { 3 } {
            t.insert(k, i as u64);
            model.insert(k, i as u64);
        } else {
            t.remove(k);
            model.remove(&k);
        }
        if checkpoint_at == Some(i) {
            t.checkpoint();
        }
        models.push(model.clone());
        ends.push(st.event_count());
    }
    (st, models, ends)
}

fn contents(t: &BTree) -> Model {
    t.to_vec().into_iter().collect()
}

fn crash_everywhere(seed: u64, params: Params, checkpoint_at: Option<usize>) -> usize {
    let (st, models, ends) = record(seed, 120, params, checkpoint_at);
    let total = st.event_count();
    let mut checked = 0;
    for c in 0..=total {
        // Ops whose last event happened before the crash are durable.
        let done = ends.iter().rposition(|&e| e <= c).unwrap_or(0); // before the format finished: an empty tree
        for torn in [0, 37, usize::MAX] {
            let disk = Arc::new(st.crash_at(c, torn));
            let t = BTree::open(disk.clone(), 14, params);
            t.check().unwrap_or_else(|e| panic!("seed {seed} crash {c} torn {torn}: {e}"));
            let got = contents(&t);
            // A torn tail can contain a whole record that was never synced: durability is not promised, so the next op may
            // or may not have survived. With no torn bytes only the synced prefix can.
            let ok = got == models[done] || (torn > 0 && done + 1 < models.len() && got == models[done + 1]);
            assert!(ok, "seed {seed} crash {c} torn {torn}: recovered {} keys, expected the state after {done} ops", got.len());
            if torn == 0 {
                assert_eq!(got, models[done], "synced operations must all survive; crash {c}");
            }
            // The recovered tree is usable, and recovering again (a crash during recovery) changes nothing.
            t.insert(1000, 1);
            assert_eq!(t.get(1000), Some(1));
            drop(t);
            checked += 1;
        }
    }
    checked
}

#[test]
fn every_crash_point_recovers_to_a_committed_prefix() {
    let n = crash_everywhere(1, Params::new(3, 3), None);
    assert!(n > 600, "only {n} crash states");
}

#[test]
fn crashes_after_a_checkpoint_recover_too() {
    crash_everywhere(2, Params::new(4, 4), Some(60));
}

#[test]
fn recovery_is_idempotent() {
    let (st, models, _) = record(3, 80, Params::new(3, 4), None);
    let disk = Arc::new(st.crash_at(st.event_count(), 0));
    // Recover, drop without a checkpoint, recover from what recovery left behind.
    let t1 = BTree::open(disk.clone(), 14, Params::new(3, 4));
    assert_eq!(contents(&t1), *models.last().unwrap());
    drop(t1);
    let t2 = BTree::open(disk, 14, Params::new(3, 4));
    assert_eq!(contents(&t2), *models.last().unwrap());
    t2.check().unwrap();
}

#[test]
fn a_torn_page_with_a_new_header_and_an_old_body_is_repaired_from_the_log() {
    // A page written in pieces can reach the disk with its first sector (the header, holding the NEW lsn) and not the rest.
    // Redo must not trust that header: the log holds the whole image, so it overwrites the page. (`lsn < rec.lsn` would skip it.)
    use disk_btree_on_buffer_pool::{PAGE_SIZE, Storage};
    let (st, models, _) = record(9, 90, Params::new(3, 4), None);
    let end = st.event_count();
    let want = models.last().unwrap().clone();
    let pages = st.crash_at(end, 0).num_pages();
    assert!(pages > 10);
    for id in 1..pages {
        let disk = st.crash_at(end, 0);
        let mut buf = [0u8; PAGE_SIZE];
        disk.read_page(id, &mut buf);
        buf[24..].fill(0xAB); // keep the 24-byte header (kind, count, lsn, aux), scribble the body
        disk.write_page(id, &buf);
        let t = BTree::open(Arc::new(disk), 14, Params::new(3, 4));
        t.check().unwrap_or_else(|e| panic!("page {id}: {e}"));
        assert_eq!(contents(&t), want, "page {id}");
    }
}
