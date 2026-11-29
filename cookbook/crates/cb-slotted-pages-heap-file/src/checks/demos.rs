//! Three worked cases: one slotted page through deletes and a compaction, an update that forwards and an overflow
//! chain that is freed and recycled, and a flipped bit caught by the checksum.

use crate::heap::{HeapError, HeapFile, Placement};
use crate::page::{OV_CHUNK, PAGE_SIZE, Page, compactions};
use crate::record::{Rec, Rid, decode, pad};
use crate::store::{FileDisk, PageStore, SimDisk};

pub fn page_demo() {
    let mut p = Page::new_slotted(7);
    let ids: Vec<usize> = (0..6)
        .map(|i| p.insert(&pad(vec![i as u8; 40 + i * 5])).unwrap())
        .collect();
    println!(
        "page after 6 inserts: slots={} contiguous_free={} total_free={}",
        p.nslots(),
        p.contiguous_free(),
        p.total_free()
    );
    p.delete(ids[1]);
    p.delete(ids[3]);
    let (cf, tf) = (p.contiguous_free(), p.total_free());
    println!(
        "after deleting slots 1 and 3: contiguous_free={cf} total_free={tf} (holes={})",
        tf - cf
    );
    assert!(tf - cf > 0);
    // Insert something bigger than the gap but smaller than gap+holes: forces in-page compaction.
    let before = compactions();
    let big = pad(vec![9; cf + 20]);
    assert!(big.len() <= tf);
    let s = p.insert(&big).unwrap();
    assert_eq!(s, ids[1], "tombstone slot is reused");
    assert_eq!(compactions(), before + 1);
    for &i in &[0usize, 2, 4, 5] {
        assert_eq!(
            p.get(i).unwrap(),
            &pad(vec![i as u8; 40 + i * 5])[..],
            "slot {i} moved bytes but kept its id"
        );
    }
    p.check().unwrap();
    println!(
        "insert of {} bytes compacted the page; slot ids 0,2,4,5 still resolve to their data",
        big.len()
    );
    // Oversize insert must fail cleanly.
    assert!(p.insert(&vec![1; PAGE_SIZE]).is_none());
    // Checksum detects a flipped bit.
    p.seal();
    assert!(p.verify());
    p.b[300] ^= 0x10;
    assert!(!p.verify());
}

pub fn update_demo() {
    let mut heap = HeapFile::new(SimDisk::default(), Placement::Directory);
    // Fill one page tightly so that growing a tuple must relocate.
    let rids: Vec<Rid> = (0..8)
        .map(|i| heap.insert(&[i as u8; 50]).unwrap())
        .collect();
    assert!(rids.iter().all(|r| r.page == 0));
    let victim = rids[2];
    let st = heap.stats;
    heap.update(victim, &[0xAB; 110]).unwrap(); // does not fit in page 0 any more
    assert_eq!(heap.stats.forwarded, st.forwarded + 1);
    assert_eq!(heap.read(victim).unwrap().unwrap(), vec![0xAB; 110]);
    println!(
        "grown tuple relocated behind a forward pointer; rid {victim:?} unchanged, data intact"
    );
    let p0 = heap.load(0).unwrap();
    assert!(matches!(
        decode(p0.get(victim.slot as usize).unwrap()),
        Rec::Forward(_)
    ));
    // Shrink it: the data comes home, the Moved record is freed (collapse).
    heap.update(victim, &[1, 2, 3]).unwrap();
    assert!(matches!(
        decode(heap.load(0).unwrap().get(victim.slot as usize).unwrap()),
        Rec::Inline(_)
    ));
    heap.check_all();
    // A big value goes to overflow pages and back.
    let big: Vec<u8> = (0..1300u32).map(|i| (i % 251) as u8).collect();
    heap.update(rids[5], &big).unwrap();
    let (_, ov, ..) = heap.space();
    assert_eq!(ov, big.len().div_ceil(OV_CHUNK));
    assert_eq!(heap.read(rids[5]).unwrap().unwrap(), big);
    heap.update(rids[5], b"tiny").unwrap();
    assert_eq!(heap.space().1, 0, "chain freed on shrink");
    assert_eq!(heap.free_pages.len(), ov);
    // Freed overflow pages are recycled by the next big value instead of growing the file.
    let pages_before = heap.disk.pages();
    heap.insert(&big).unwrap();
    assert_eq!(heap.disk.pages(), pages_before, "overflow pages reused");
    heap.check_all();
    println!(
        "overflow chain of {ov} pages allocated, freed on shrink and recycled by the next big insert"
    );
}

fn corruption_demo<D: PageStore>(name: &str, disk: D) {
    let mut heap = HeapFile::new(disk, Placement::Directory);
    let rid = heap.insert(b"precious bytes").unwrap();
    assert!(heap.read(rid).unwrap().is_some());
    heap.disk.flip_bit(rid.page, 400);
    match heap.read(rid) {
        Err(HeapError::Corrupt(p)) => {
            println!("{name}: flipped bit on page {p} detected by the page checksum")
        }
        other => panic!("corruption not detected: {other:?}"),
    }
}

/// A flipped bit is caught by the page checksum, on the simulated disk and on a real file.
pub fn corruption_demos() {
    corruption_demo("sim disk ", SimDisk::default());
    corruption_demo("temp file", FileDisk::create("corrupt"));
}
