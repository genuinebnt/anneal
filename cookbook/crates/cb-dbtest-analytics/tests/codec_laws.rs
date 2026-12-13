//! Shape 2: laws of a codec. The RLE / bit-packing hybrid stores runs as (count, value) and short stretches bit-packed. Besides
//! `decode(encode(x)) = x`, an encoding has SIZE laws that follow from its definition, and a size bug is a silent regression.
use dbtest_kit::Rng;
use parquet_arrow_format::rle::{bit_width, decode, encode};

fn values(rng: &mut Rng, n: usize, width: u8) -> Vec<u32> {
    let max = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
    let mut v = Vec::with_capacity(n);
    while v.len() < n {
        let x = (rng.next_u64() as u32) & max;
        let run = if rng.chance(30) { 1 + rng.below(20) as usize } else { 1 }; // a mix of runs and noise
        v.extend(std::iter::repeat_n(x, run.min(n - v.len())));
    }
    v
}

#[test]
fn every_width_and_length_round_trips() {
    let mut rng = Rng::new(3);
    for width in 0..=32u8 {
        // lengths around the groups of 8 that bit-packing works in
        for n in [0usize, 1, 7, 8, 9, 15, 16, 17, 63, 64, 65, 200] {
            let v = if width == 0 { vec![0; n] } else { values(&mut rng, n, width) };
            let enc = encode(&v, width);
            let dec = decode(&enc, width, n).unwrap_or_else(|e| panic!("width {width} n {n}: {e}"));
            assert_eq!(dec, v, "width {width} n {n}");
        }
    }
}

#[test]
fn bit_width_is_the_smallest_width_that_holds_the_maximum() {
    assert_eq!(bit_width(0), 0);
    assert_eq!(bit_width(1), 1);
    for w in 1..32u32 {
        assert_eq!(bit_width((1u32 << w) - 1) as u32, w, "all ones of width {w}");
        assert_eq!(bit_width(1u32 << w) as u32, w + 1, "a power of two needs one more bit");
    }
}

#[test]
fn a_run_costs_a_few_bytes_whatever_its_length() {
    // Law: n copies of one value encode in O(1) bytes (a varint header plus one value), so size grows with log n, not n.
    for width in [1u8, 7, 17, 32] {
        let max = if width == 32 { u32::MAX } else { (1 << width) - 1 };
        let small = encode(&vec![max; 100], width).len();
        let big = encode(&vec![max; 1_000_000], width).len();
        assert!(big <= small + 3, "width {width}: {small} bytes for 100 repeats, {big} for a million");
        assert!(big <= 1 + 3 + (width as usize).div_ceil(8), "width {width}: a run took {big} bytes");
    }
}

#[test]
fn bit_packed_noise_costs_at_most_the_packed_size_plus_headers() {
    // Law: with no runs, the size is at most ceil(n*width/8) plus a header per 504 values (the header holds a 6-bit group count
    // in this encoding) -- never more than a little above the information content.
    let mut rng = Rng::new(5);
    for width in [3u8, 8, 13, 20] {
        let n = 4000;
        let v: Vec<u32> = (0..n).map(|i| ((rng.next_u64() as u32) & ((1 << width) - 1)) ^ (i as u32 & 1)).collect(); // alternate low bit: no runs
        let enc = encode(&v, width);
        let packed = (n * width as usize).div_ceil(8);
        assert!(enc.len() <= packed + packed / 50 + 8, "width {width}: {} bytes for {packed} bytes of information", enc.len());
        assert!(enc.len() >= packed, "cannot be smaller than the information content: {} < {packed}", enc.len());
    }
}

#[test]
fn decoding_garbage_is_an_error_or_a_value_never_a_crash() {
    // Widths 0 to 33: width 0 used to hang (next test) and widths above 32 are not valid.
    let mut rng = Rng::new(8);
    for _ in 0..5000 {
        let width = rng.below(34) as u8;
        let n = rng.below(40) as usize;
        let buf = rng.bytes(n);
        let count = rng.below(100) as usize;
        let r = std::panic::catch_unwind(|| decode(&buf, width, count));
        assert!(r.is_ok(), "panic on width {width} count {count} bytes {buf:?}");
    }
    // a huge claimed count must not make the decoder trust it: the input has two bytes
    let r = std::panic::catch_unwind(|| decode(&[0x02, 0x01], 8, 1_000_000_000));
    assert!(matches!(r, Ok(Err(_))), "{r:?}");
}

/// REGRESSION TEST of a bug that fuzzing found. With width 0 a bit-packed run needs no bytes, so the decoder's loop
/// `for _ in 0..groups * 8` was bounded only by the number in the header, which the input controls: a 7-byte input kept the
/// decoder busy for hours, so a hostile Parquet file could hang a reader. The loop is now capped by the values still wanted.
/// The decoder runs on its own thread so a regression fails after a second instead of hanging the test run.
#[test]
fn width_zero_with_a_huge_bit_packed_header_returns_promptly() {
    let (tx, rx) = std::sync::mpsc::channel();
    let header = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]; // varint: (2^41 - 1) groups, odd, so bit-packed
    std::thread::spawn(move || {
        let _ = tx.send(decode(&header, 0, 10));
    });
    let r = rx.recv_timeout(std::time::Duration::from_millis(1000)).expect("the decoder hung on a width-0 run");
    assert_eq!(r, Ok(vec![0; 10]));
}

#[test]
fn run_lengths_and_widths_that_do_not_fit_are_errors() {
    assert!(decode(&[0x02, 0x01], 33, 1).is_err(), "width above 32");
    assert!(decode(&[0x02, 0x04], 2, 1).is_err(), "an RLE value 4 does not fit in 2 bits");
    // a run header of 11 continuation bytes would shift past 64 bits
    assert!(decode(&[0xFF; 11], 8, 1).is_err());
    // a claimed group count whose byte size overflows usize
    assert!(decode(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F], 8, 1).is_err());
}

#[test]
fn golden_bytes_from_the_specification_and_by_hand() {
    // Round trips cannot see an encoder that chooses a LARGER or different valid encoding; exact bytes can. The first vector is the
    // worked example in the Parquet format specification (eight values of width 3, one bit-packed group): header (1 << 1 | 1) = 3,
    // then 0..7 packed least-significant-bit first = 0x88 0xC6 0xFA.
    assert_eq!(encode(&[0, 1, 2, 3, 4, 5, 6, 7], 3), vec![0x03, 0x88, 0xC6, 0xFA]);
    // a run of 100 fives: header 100 << 1 = 200 = varint [0xC8, 0x01], then the value
    assert_eq!(encode(&[5; 100], 3), vec![0xC8, 0x01, 0x05]);
    // worked by hand: one 3, then fourteen 9s, width 4. The 14-run is not worth an RLE run after topping the literal up to 8, so
    // everything is one bit-packed stretch of 15 values padded with a 0 to 16: two groups, header 5, eight bytes of nibbles.
    let mut v = vec![3];
    v.extend([9; 14]);
    let mut want = vec![0x05, 0x93];
    want.extend([0x99; 6]);
    want.push(0x09);
    assert_eq!(encode(&v, 4), want);
}
