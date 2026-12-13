//! Fuzzing the disk B-tree's pages. Anything read from storage is untrusted: a damaged file must be an error from
//! `try_open`, never a panic and never a tree that quietly answers wrongly. (The first version of this test found that
//! the disk tree's pages had no checksum, so a flipped child pointer panicked or walked off the file; pages now carry a CRC.)
use dbtest_kit::Rng;
use disk_btree_on_buffer_pool::storage::{PAGE_SIZE, Storage};
use disk_btree_on_buffer_pool::{BTree, MemStorage, Params};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

fn valid() -> (MemStorage, Vec<(u64, u64)>) {
    let st = Arc::new(MemStorage::new());
    let t = BTree::open(st.clone(), 16, Params::new(3, 3));
    for i in 0..60u64 {
        t.insert((i * 7) % 50, i);
    }
    t.checkpoint(); // every page on disk, the log empty
    let want = t.to_vec();
    drop(t);
    let copy = MemStorage::new();
    for id in 0..st.num_pages() {
        let mut b = [0u8; PAGE_SIZE];
        st.read_page(id, &mut b);
        copy.allocate();
        copy.write_page(id, &b);
    }
    (copy, want)
}

#[test]
fn the_valid_tree_opens_and_answers() {
    let (st, want) = valid();
    let t = BTree::try_open(Arc::new(st), 16, Params::new(3, 3)).unwrap();
    assert_eq!(t.to_vec(), want);
}

#[test]
fn every_single_bit_flip_in_every_page_is_an_error_not_a_panic() {
    let (base, _) = valid();
    let pages = base.num_pages();
    assert!(pages > 10, "the tree should have several pages, has {pages}");
    for id in 0..pages {
        for bit in 0..PAGE_SIZE * 8 {
            let st = Arc::new(MemStorage::new());
            for p in 0..pages {
                let mut b = [0u8; PAGE_SIZE];
                base.read_page(p, &mut b);
                if p == id {
                    b[bit / 8] ^= 1 << (bit % 8);
                }
                st.allocate();
                st.write_page(p, &b);
            }
            let r = catch_unwind(AssertUnwindSafe(|| BTree::try_open(st, 16, Params::new(3, 3)).is_err()));
            assert_eq!(r.ok(), Some(true), "page {id} bit {bit}: not rejected cleanly");
        }
    }
}

#[test]
fn random_pages_are_rejected_without_panics() {
    let mut r = Rng::new(11);
    for trial in 0..300 {
        let st = Arc::new(MemStorage::new());
        for id in 0..r.range(1, 8) {
            let mut b = [0u8; PAGE_SIZE];
            b.copy_from_slice(&r.bytes(PAGE_SIZE));
            st.allocate();
            st.write_page(id, &b);
        }
        let out = catch_unwind(AssertUnwindSafe(|| BTree::try_open(st, 16, Params::new(3, 3)).is_err()));
        assert_eq!(out.ok(), Some(true), "trial {trial}");
    }
}

/// A torn page write (new first half, old second half) is exactly what the log is for: recovery replaces a page that fails its
/// checksum from the logged image, whatever LSN the torn header claims.
#[test]
fn a_torn_page_is_repaired_from_the_log() {
    let st = Arc::new(MemStorage::recording());
    let t = BTree::open(st.clone(), 16, Params::new(3, 3));
    for i in 0..40u64 {
        t.insert(i, i);
    }
    let want = t.to_vec();
    let n = st.event_count();
    drop(t);
    // crash right after the last event, then tear every page that holds data
    let disk = st.crash_at(n, 0);
    for id in 1..disk.num_pages() {
        let mut b = [0u8; PAGE_SIZE];
        disk.read_page(id, &mut b);
        if b[0] != 0 {
            b[PAGE_SIZE / 2..].fill(0xAB); // second half is stale garbage
            disk.write_page(id, &b);
        }
    }
    let t = BTree::try_open(Arc::new(disk), 16, Params::new(3, 3)).expect("recovery should repair torn pages");
    assert_eq!(t.to_vec(), want);
}
