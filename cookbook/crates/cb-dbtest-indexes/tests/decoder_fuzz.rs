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

/// CHARACTERIZATION TEST. Fuzzing found this: tree pages carry no checksum, so a flipped child pointer is followed to a page
/// that does not exist and `Disk::read` indexes out of bounds. A characterization test pins down what the code does TODAY,
/// bug included, so that fixing it is a visible, deliberate change: when `Db::open`/`get` return errors instead, this
/// test fails, and you flip the assertion to "never panics".
#[test]
fn flips_in_unchecksummed_tree_pages_can_panic_today() {
    let base = valid_db().disk.clone();
    let mut r = Rng::new(3);
    let mut panics = 0;
    for _ in 0..2000 {
        let disk = flipped(&base, &mut r, 2..base.pages.len());
        if catch_unwind(AssertUnwindSafe(|| exercise(disk))).is_err() {
            panics += 1;
        }
    }
    println!("{panics} of 2000 tree-page flips panicked");
    assert!(panics > 0, "no panic found: has the decoder been hardened? Then turn this into a no-panic test.");
}
