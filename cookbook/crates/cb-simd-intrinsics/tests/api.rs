//! The public API, used the way a reader would: list the variants, pick the best one, call its kernels through the
//! table, and validate UTF-8 with it.

use simd_intrinsics::{best, validate_utf8, variants};

#[test]
fn scalar_and_portable_come_first_and_best_is_the_last_variant() {
    let names: Vec<_> = variants().iter().map(|k| k.name).collect();
    assert_eq!(&names[..2], ["scalar", "portable"]);
    assert_eq!(best().name, *names.last().unwrap());
    #[cfg(target_arch = "aarch64")]
    assert_eq!(names, ["scalar", "portable", "neon"]);
    #[cfg(target_arch = "x86_64")]
    assert!(names.contains(&"sse2"));
}

#[test]
fn the_kernels_through_the_table() {
    let k = best();
    let text = b"hello, simd world! find the X here";
    assert_eq!((k.find_byte)(text, b'X'), Some(28));
    assert_eq!((k.find_byte)(text, b'Z'), None);
    assert_eq!((k.count_byte)(text, b'l'), 3);
    assert_eq!((k.sum_u8)(text), 3028);
    assert_eq!((k.max_u8)(text), b'w');
    assert_eq!((k.popcount)(&[0xFF, 0x0F, 0x01]), 13);
    let mut out = [0u8; 3];
    (k.sat_add)(&[200, 1, 255], &[100, 2, 0], &mut out);
    assert_eq!(out, [255, 3, 255]);
    assert_eq!((k.dot_f32)(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0]), 32.0);
}

#[test]
fn ascii_prefix_stops_at_the_first_high_byte_past_a_block_boundary() {
    let mut s = vec![b'a'; 100];
    s[70] = 0xC3;
    for k in variants() {
        assert_eq!((k.ascii_prefix)(&s), 70, "{}", k.name);
    }
}

#[test]
fn utf8_validation_agrees_with_std_on_a_few_strings() {
    let k = best();
    for good in [
        "plain ascii",
        "caf\u{e9} cr\u{e8}me",
        "\u{20ac}5",
        "\u{10FFFF}",
    ] {
        assert!(validate_utf8(k, good.as_bytes()), "{good}");
    }
    for bad in [&[0xC0, 0x80][..], &[0xED, 0xA0, 0x80], &[b'a', 0xE2, 0x82]] {
        assert!(!validate_utf8(k, bad), "{bad:02x?}");
    }
}
