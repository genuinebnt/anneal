//! Shape 6: fuzzing a decoder. Anything read from disk is untrusted input. Opening a damaged file may fail; it must not
//! panic, loop forever, or read out of bounds. Two generators: pure noise, and a valid file with a few bytes changed
//! (mutation-based fuzzing, which reaches the deep code that noise never does).
use cow_btree::tree::Db;
use dbtest_kit::{Rng, faults};
use std::panic::{AssertUnwindSafe, catch_unwind};

fn valid_db() -> Db {
    let mut db = Db::create();
    for round in 0..8u64 {
        db.write(|t| (0..20).for_each(|i| t.put(round * 10 + i % 17, round * 100 + i)));
    }
    db
}

/// Open, then touch everything: get, range, check. Returns whether the file was accepted.
fn exercise(disk: cow_btree::disk::Disk) -> bool {
    match Db::open(disk) {
        Ok(db) => {
            let _ = db.range(0, 1000);
            let _ = db.get(5);
            let _ = db.check();
            true
        }
        Err(_) => false,
    }
}

#[test]
fn noise_is_rejected_without_panics() {
    let mut r = Rng::new(1);
    for trial in 0..200 {
        let mut disk = cow_btree::disk::Disk::new();
        for no in 0..r.range(1, 6) as usize {
            let mut p = [0u8; 256];
            p.copy_from_slice(&r.bytes(256));
            disk.write(no, p);
        }
        let ok = catch_unwind(AssertUnwindSafe(|| exercise(disk)));
        assert!(ok.is_ok(), "trial {trial}: panic on random pages");
    }
}

fn flipped(base: &cow_btree::disk::Disk, r: &mut Rng, pages: std::ops::Range<usize>) -> cow_btree::disk::Disk {
    let mut disk = cow_btree::disk::Disk::new();
    for (no, page) in base.pages.iter().enumerate() {
        disk.write(no, *page);
    }
    let no = r.range(pages.start as u64, pages.end.min(disk.pages.len()) as u64) as usize;
    faults::flip_bit(&mut disk.pages[no], r);
    disk
}

#[test]
fn flips_in_the_checksummed_meta_pages_never_panic() {
    let base = valid_db().disk.clone();
    let mut r = Rng::new(2);
    let mut rejected = 0;
    for trial in 0..1000 {
        let disk = flipped(&base, &mut r, 0..2);
        match catch_unwind(AssertUnwindSafe(|| exercise(disk))) {
            Ok(accepted) => rejected += (!accepted) as u32,
            Err(_) => panic!("trial {trial}: panic on a flipped meta page"),
        }
    }
    // a flip in a meta page is either caught by the checksum (the other meta wins) or lands in unused bytes
    println!("meta flips: {rejected} of 1000 files rejected outright (the rest opened the older or the same version)");
}

/// REGRESSION TEST for a bug this fuzzer found: tree pages used to carry no checksum, so a flipped child pointer was
/// followed to a page that does not exist and the read panicked (about 41 of 2000 flips). Tree and freelist pages are now
/// sealed with a checksum and `Db::open` verifies every reachable page, so damage is an error, never a panic. Every
/// single-bit flip in a tree page must also be DETECTED: either open fails, or the flip hit a page nothing reaches.
#[test]
fn flips_in_tree_pages_never_panic_and_are_detected() {
    let base = valid_db().disk.clone();
    let mut r = Rng::new(3);
    let (mut rejected, mut accepted) = (0, 0);
    for trial in 0..4000 {
        let disk = flipped(&base, &mut r, 2..base.pages.len());
        match catch_unwind(AssertUnwindSafe(|| exercise(disk))) {
            Ok(true) => accepted += 1,
            Ok(false) => rejected += 1,
            Err(_) => panic!("trial {trial}: panic on a flipped tree page"),
        }
    }
    println!("tree-page flips: {rejected} rejected, {accepted} accepted (pages no version reaches)");
    assert!(rejected > 1000, "the checksum should reject most flips, got {rejected}");
}

#[test]
fn every_single_bit_flip_in_a_reachable_page_is_rejected() {
    let db = valid_db();
    let st = db.stats();
    let base = db.disk.clone();
    let mut fully_detected = 0;
    for no in 2..base.pages.len() {
        let mut opened = 0;
        for bit in 0..256 * 8 {
            let mut disk = cow_btree::disk::Disk::new();
            for (n, p) in base.pages.iter().enumerate() {
                disk.write(n, *p);
            }
            disk.pages[no][bit / 8] ^= 1 << (bit % 8);
            match catch_unwind(AssertUnwindSafe(|| exercise(disk))) {
                Ok(accepted) => opened += accepted as usize,
                Err(_) => panic!("panic: page {no} bit {bit}"),
            }
        }
        // a page is either live (every flip is caught, padding bytes included) or dead (no version reaches it: none is)
        assert!(opened == 0 || opened == 256 * 8, "page {no}: {opened} of 2048 flips went unnoticed");
        fully_detected += (opened == 0) as usize;
    }
    assert_eq!(fully_detected, st.tree_pages + st.chain_pages, "live pages are exactly those whose every flip is caught");
}
