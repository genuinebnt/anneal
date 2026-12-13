//! Shape 3: crash at every event. The storage records each page write and log append; `crash_at(i, torn)` rebuilds the disk as
//! a crash before event i would leave it. Recovery plus the checker must then show a state that some prefix of the
//! operations explains: not fewer than the operations that had returned, not more than the ones that had started.
use dbtest_kit::Rng;
use disk_btree_on_buffer_pool::{BTree, MemStorage, Params};
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn every_crash_point_recovers_to_a_prefix_of_the_operations() {
    let st = Arc::new(MemStorage::recording());
    let t = BTree::open(st.clone(), 8, Params::new(3, 3));
    let mut r = Rng::new(4);
    let mut states: Vec<Vec<(u64, u64)>> = vec![vec![]];
    let mut model = BTreeMap::new();
    let mut end_event = vec![st.event_count()]; // event index at which operation k had returned
    for i in 0..60u64 {
        let k = r.below(25);
        if r.chance(65) {
            t.insert(k, i);
            model.insert(k, i);
        } else {
            t.remove(k);
            model.remove(&k);
        }
        states.push(model.iter().map(|(a, b)| (*a, *b)).collect());
        end_event.push(st.event_count());
    }
    let total = st.event_count();
    let mut checked = 0;
    for e in 0..=total {
        for torn in [0usize, 5, 40] {
            let disk = Arc::new(st.crash_at(e, torn));
            if disk.num_pages_hint() == 0 {
                continue; // crashed before the first page existed: nothing to recover
            }
            let rec = BTree::open(disk, 8, Params::new(3, 3));
            rec.check().unwrap_or_else(|m| panic!("event {e} torn {torn}: structure broken after recovery: {m}"));
            let got = rec.to_vec();
            let returned = end_event.iter().rposition(|&x| x <= e).unwrap_or(0);
            // Several prefixes can hold the same state (a remove of an absent key changes nothing), so ask: is there a k in
            // [returned, returned + 1] whose state is what we recovered?
            let hi = (returned + 1).min(states.len() - 1);
            assert!(
                (returned..=hi).any(|k| states[k] == got),
                "event {e} torn {torn}: recovered state is not prefix {returned} or {hi} (lost or invented an operation): {got:?}"
            );
            checked += 1;
        }
    }
    assert!(checked > 250, "only {checked} crash states");
}

trait Hint {
    fn num_pages_hint(&self) -> u64;
}
impl Hint for MemStorage {
    fn num_pages_hint(&self) -> u64 {
        use disk_btree_on_buffer_pool::Storage;
        self.num_pages()
    }
}
