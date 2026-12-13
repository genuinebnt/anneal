use scan_kernels_runtime_filters::kernels::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn reference(col: &[i32], c: i32) -> Vec<u32> {
    col.iter().enumerate().filter(|(_, x)| **x < c).map(|(i, _)| i as u32).collect()
}

#[test]
fn every_kernel_returns_the_same_selection_vector_for_every_length_and_selectivity() {
    let mut rng = Rng(0x1234_5678_9abc);
    let (mut a, mut b, mut c2) = (vec![], vec![], vec![]);
    for len in (0..=140).chain([255, 256, 257, 1000, 4097]) {
        for pct in [0u64, 1, 10, 50, 90, 99, 100] {
            let col: Vec<i32> = (0..len).map(|_| (rng.next() % 100) as i32).collect();
            let c = pct as i32; // values are 0..100, so `x < pct` passes about pct percent
            let want = reference(&col, c);
            branchy(&col, c, &mut a);
            branchless(&col, c, &mut b);
            avx2(&col, c, &mut c2);
            assert_eq!(a, want, "branchy len {len} pct {pct}");
            assert_eq!(b, want, "branchless len {len} pct {pct}");
            assert_eq!(c2, want, "avx2 len {len} pct {pct}");
            assert_eq!(bitmap_to_sel(&bitmap_lt(&col, c)), want, "bitmap len {len} pct {pct}");
        }
    }
}

#[test]
fn the_extremes_of_i32_compare_correctly() {
    let col = vec![i32::MIN, -1, 0, 1, i32::MAX, i32::MIN, i32::MAX, 0, 5, -5];
    for c in [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX] {
        let mut out = vec![];
        avx2(&col, c, &mut out);
        assert_eq!(out, reference(&col, c), "c = {c}");
        assert_eq!(sum_where_lt(&col, c), sum_where_lt_scalar(&col, c), "sum c = {c}");
    }
}

#[test]
fn a_misaligned_start_gives_the_same_answer() {
    let mut rng = Rng(7);
    let big: Vec<i32> = (0..1100).map(|_| (rng.next() % 1000) as i32).collect();
    for off in 0..17 {
        let col = &big[off..off + 999];
        let mut out = vec![];
        avx2(col, 500, &mut out);
        assert_eq!(out, reference(col, 500), "offset {off}");
    }
}

#[test]
fn the_compress_table_lists_exactly_the_set_lanes_in_order() {
    #[allow(clippy::needless_range_loop)]
    for m in 0..256usize {
        let lanes: Vec<u32> = (0..8).filter(|l| (m >> l) & 1 == 1).collect();
        assert_eq!(&LUT[m][..lanes.len()], &lanes[..], "mask {m:#010b}");
    }
    assert_eq!(LUT[0b0000_0101][..2], [0, 2]);
}

#[test]
fn bitmaps_combine_and_count() {
    let mut rng = Rng(99);
    let x: Vec<i32> = (0..777).map(|_| (rng.next() % 100) as i32).collect();
    let y: Vec<i32> = (0..777).map(|_| (rng.next() % 100) as i32).collect();
    let both = bitmap_and(&bitmap_lt(&x, 30), &bitmap_lt(&y, 60));
    let want = (0..777).filter(|i| x[*i] < 30 && y[*i] < 60).count();
    assert_eq!(bitmap_count(&both), want);
    assert_eq!(bitmap_to_sel(&both).len(), want);
}

#[test]
fn the_fused_sum_equals_filter_then_sum_and_cannot_overflow_32_bits() {
    let mut rng = Rng(5);
    for len in [0usize, 1, 7, 8, 9, 100, 1001] {
        let col: Vec<i32> = (0..len).map(|_| (rng.next() % 2_000_000_000) as i32).collect();
        let mut sel = vec![];
        branchy(&col, 1_500_000_000, &mut sel);
        assert_eq!(sum_where_lt(&col, 1_500_000_000), sum_selected(&col, &sel), "len {len}");
    }
}
