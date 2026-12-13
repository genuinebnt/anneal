//! Shape 2: mathematical properties. A balanced tree is a promise about numbers: a height bound, a fill bound, a count.
use dbtest_kit::Rng;
use dbtest_indexes::small_tree;

#[test]
fn adversarial_insertion_orders_keep_the_tree_balanced() {
    // Ascending and descending inserts are the classic way to unbalance or half-fill a tree. Random is the control.
    let n = 2000u64;
    for (name, order) in [
        ("ascending", (0..n).collect::<Vec<_>>()),
        ("descending", (0..n).rev().collect()),
        ("organ pipe", (0..n / 2).chain((n / 2..n).rev()).collect()),
        ("random", {
            let mut v: Vec<u64> = (0..n).collect();
            Rng::new(3).shuffle(&mut v);
            v
        }),
    ] {
        let (_st, t) = small_tree(); // leaf_max = internal_max = 3
        for k in &order {
            t.insert(*k, *k);
        }
        let s = t.check().unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(s.entries as u64, n, "{name}");
        // Fill bound: every leaf except possibly the root holds at least ceil(3/2) = 2 entries, so leaves <= n / 2.
        assert!(s.leaves as u64 <= n / 2, "{name}: {} leaves for {n} keys is under half full", s.leaves);
        assert!(s.leaves as u64 >= n.div_ceil(3), "{name}: fewer leaves than capacity allows");
        // Height bound. An internal node has at least internal_max/2 = 1 key, i.e. >= 2 children, so height <= 1 + log2(leaves) + 1.
        let bound = 2.0 + (s.leaves as f64).log2().ceil();
        assert!(s.height as f64 <= bound, "{name}: height {} exceeds the bound {bound}", s.height);
    }
}

#[test]
fn deleting_everything_returns_every_page_and_an_empty_tree() {
    // Conservation: pages are neither created nor lost. Insert, delete all, the tree is empty and no page is leaked.
    let (_st, t) = small_tree();
    let mut keys: Vec<u64> = (0..500).collect();
    Rng::new(9).shuffle(&mut keys);
    keys.iter().for_each(|k| {
        t.insert(*k, 1);
    });
    let full = t.check().unwrap();
    Rng::new(10).shuffle(&mut keys);
    keys.iter().for_each(|k| {
        assert_eq!(t.remove(*k), Some(1));
    });
    let empty = t.check().unwrap();
    assert_eq!((empty.entries, empty.leaves), (0, 0));
    // pages ever allocated = pages in use + pages on the free list; a leak would break this equation (check enforces it)
    assert!(empty.free_pages as u64 + 1 >= empty.pages, "{empty:?} (full tree was {full:?})");
    // and the freed pages are reused: refilling must not grow the file
    keys.iter().for_each(|k| {
        t.insert(*k, 2);
    });
    let again = t.check().unwrap();
    // the shape differs (a different insertion order), so allow 10% for a different split pattern; a leak would grow it without bound
    assert!(again.pages <= full.pages + full.pages / 10, "refill grew the file from {} to {} pages", full.pages, again.pages);
}

#[test]
fn insert_then_remove_is_the_identity_on_content() {
    // An algebraic law: for a key not present, remove(insert(t, k)) has the same content as t.
    let (_st, t) = small_tree();
    let mut r = Rng::new(21);
    for _ in 0..200 {
        t.insert(r.below(100) * 2, 1); // even keys only
    }
    let before = t.to_vec();
    for _ in 0..200 {
        let odd = r.below(100) * 2 + 1;
        assert_eq!(t.insert(odd, 7), None);
        assert_eq!(t.remove(odd), Some(7));
        assert_eq!(t.to_vec(), before);
    }
    t.check().unwrap();
}

#[test]
fn the_fill_bound_is_checked_independently_of_the_checker() {
    // `check` uses the tree's own idea of "minimum fill"; a bug in that idea passes its own checker. So state the bound
    // again here from the definition: every leaf but a lone root holds at least ceil(leaf_max/2) = 2 entries.
    let (_st, t) = small_tree();
    let mut keys: Vec<u64> = (0..500).collect();
    Rng::new(5).shuffle(&mut keys);
    keys.iter().for_each(|k| {
        t.insert(*k, 1);
    });
    for k in &keys[..450] {
        t.remove(*k);
    }
    let s = t.check().unwrap();
    assert_eq!(s.entries, 50);
    assert!(s.leaves <= 50 / 2 + 1, "{} leaves for 50 entries: merges are not keeping leaves half full", s.leaves);
}
