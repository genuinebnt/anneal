//! The public API, used the way a reader would use it: two hash indexes behind one trait, and compressed bitmaps.

use hash_and_bitmap_indexes::{DynHash, Extendible, Linear, Wah};

fn exercise(h: &mut dyn DynHash) {
    for k in 0..1000 {
        assert_eq!(h.insert(k, k * 2), None);
    }
    assert_eq!(
        h.insert(5, 0),
        Some(10),
        "an insert of a present key returns the old value"
    );
    assert_eq!(h.get(999), Some(1998));
    assert_eq!(h.remove(3), Some(6));
    assert_eq!(h.get(3), None);
    assert_eq!(h.len(), 999);
    h.check();
    let mut items = h.items();
    items.sort_unstable();
    assert_eq!(items[0], (0, 0));
}

#[test]
fn both_hash_indexes_behave_as_maps() {
    exercise(&mut Extendible::new(8));
    exercise(&mut Linear::new(8));
}

#[test]
fn bitmaps_combine_without_decompressing() {
    let n = 10_000;
    let evens = Wah::from_positions((0..n as u32).step_by(2), n);
    let low = Wah::from_positions(0..100, n);
    assert_eq!(evens.and(&low).count_ones(), 50);
    assert_eq!(evens.or(&low).count_ones(), 5050);
    assert_eq!(low.and_not(&evens).positions()[..3], [1, 3, 5]);
    assert_eq!(low.not().count_ones(), n as u64 - 100);
    assert!(
        low.bytes() < n / 8,
        "a short run of ones then one long zero fill"
    );
}
