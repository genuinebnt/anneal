//! Shape 5: algebraic laws. A compressed bitmap is a set; its operations must obey the laws of set algebra, and agree
//! with a plain `Vec<bool>` oracle. Laws find bugs examples never think of (run boundaries, padding bits, fill words).
use dbtest_kit::Rng;
use hash_and_bitmap_indexes::Wah;

fn random_set(r: &mut Rng, n: usize) -> Vec<bool> {
    // a mix of regimes, because compression bugs live where runs meet: dense, sparse, long runs, boundary-sized
    let mode = r.below(4);
    (0..n)
        .map(|i| match mode {
            0 => r.chance(50),
            1 => r.chance(2),
            2 => (i / 63) % 3 == 0,
            _ => (i / 31 + i / 62) % 2 == 0 || r.chance(1),
        })
        .collect()
}
fn wah(v: &[bool]) -> Wah {
    Wah::from_positions(v.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| i as u32), v.len())
}
fn bits(w: &Wah, n: usize) -> Vec<bool> {
    let mut out = vec![false; n];
    w.positions().into_iter().for_each(|p| out[p as usize] = true);
    out
}

#[test]
fn operations_equal_a_plain_boolean_vector() {
    let mut r = Rng::new(1);
    for _ in 0..300 {
        // lengths around multiples of the 63-bit group, where padding bugs hide
        let n = *r.pick(&[1usize, 62, 63, 64, 125, 126, 127, 500, 1000]);
        let (a, b) = (random_set(&mut r, n), random_set(&mut r, n));
        let (wa, wb) = (wah(&a), wah(&b));
        assert_eq!(bits(&wa, n), a);
        let zip = |f: fn(bool, bool) -> bool| a.iter().zip(&b).map(|(x, y)| f(*x, *y)).collect::<Vec<_>>();
        assert_eq!(bits(&wa.and(&wb), n), zip(|x, y| x & y), "and, n={n}");
        assert_eq!(bits(&wa.or(&wb), n), zip(|x, y| x | y), "or, n={n}");
        assert_eq!(bits(&wa.and_not(&wb), n), zip(|x, y| x & !y), "and_not, n={n}");
        assert_eq!(bits(&wa.not(), n), a.iter().map(|x| !x).collect::<Vec<_>>(), "not, n={n}");
        assert_eq!(wa.count_ones() as usize, a.iter().filter(|x| **x).count(), "count, n={n}");
    }
}

#[test]
fn set_algebra_laws_hold() {
    let mut r = Rng::new(2);
    for _ in 0..200 {
        let n = *r.pick(&[63usize, 100, 126, 700]);
        let (a, b, c) = (random_set(&mut r, n), random_set(&mut r, n), random_set(&mut r, n));
        let (a, b, c) = (wah(&a), wah(&b), wah(&c));
        let same = |x: &Wah, y: &Wah| x.positions() == y.positions();
        assert!(same(&a.and(&b), &b.and(&a)), "commutative and");
        assert!(same(&a.or(&b), &b.or(&a)), "commutative or");
        assert!(same(&a.and(&b.and(&c)), &a.and(&b).and(&c)), "associative and");
        assert!(same(&a.and(&b.or(&c)), &a.and(&b).or(&a.and(&c))), "distributive");
        assert!(same(&a.and(&a), &a), "idempotent");
        assert!(same(&a.not().not(), &a), "double negation");
        assert!(same(&a.and(&b).not(), &a.not().or(&b.not())), "De Morgan");
        // inclusion-exclusion: |A or B| + |A and B| = |A| + |B|
        assert_eq!(a.or(&b).count_ones() + a.and(&b).count_ones(), a.count_ones() + b.count_ones());
        // complement partitions the universe
        assert_eq!(a.count_ones() + a.not().count_ones(), a.not().or(&a).count_ones());
    }
}
