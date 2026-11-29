//! The attacks on [`crate::limits`]: sizes that wrap, lengths that lie, bombs, deep nesting and an over-read.

use crate::limits::*;
use crate::rng::Rng;
pub fn sizes_and_limits() {
    assert_eq!(
        vuln_table_bytes(0x4000_0001, 4),
        Some(4),
        "attack: 2^30+1 items 'need' 4 bytes"
    );
    assert_eq!(fixed_table_bytes(0x4000_0001, 4), None);
    assert_eq!(fixed_table_bytes(100, 4), Some(400));
    assert!(
        vuln_accept_length(65_536 + 10),
        "attack: 65546 passes a limit of 1024"
    );
    assert!(!fixed_accept_length(65_546) && fixed_accept_length(10));
    let mut r = Rng::new(9);
    for _ in 0..20_000 {
        let (a, b) = (
            r.next() as u32 >> r.below(32),
            r.next() as u32 >> r.below(32),
        );
        let truth = u64::from(a) * u64::from(b);
        assert_eq!(
            fixed_table_bytes(a, b),
            (truth <= 4096).then_some(truth as u32)
        );
    }
}
pub fn input_limits() {
    let lie = [0xff, 0xff, 0xff, 0xff, 1];
    assert_eq!(
        vuln_reservation(&lie),
        Some(u64::from(u32::MAX)),
        "attack: 5 bytes demand 4 GiB"
    );
    assert_eq!(fixed_reservation(&lie), None);
    assert_eq!(fixed_reservation(&[0, 0, 0, 2, 7, 7]), Some(2));
    let bomb: Vec<u8> = [255, 0].repeat(10_000);
    assert_eq!(
        rle_decode(&bomb, usize::MAX).unwrap().len(),
        2_550_000,
        "attack: 127x expansion with no limit"
    );
    assert_eq!(rle_decode(&bomb, 64 * 1024), None);
    assert_eq!(rle_decode(&[3, b'a', 2, b'b'], 64).unwrap(), b"aaabb");
    assert_eq!(
        rle_decode(&[3, b'a', 2], 64),
        None,
        "truncated input is refused"
    );
    // 5000 levels is safe to run here; a few hundred thousand would overflow the stack and ABORT (not catchable)
    let deep: Vec<u8> = [vec![b'['; 5000], vec![b']'; 5000]].concat();
    assert_eq!(
        nesting_depth(&deep, None),
        Some(5000),
        "attack: recursion depth chosen by the sender"
    );
    assert_eq!(nesting_depth(&deep, Some(64)), None);
    assert_eq!(nesting_depth(b"[[][]]", Some(64)), Some(2));
    for trailing in [&b"[]garbage"[..], b"abc", b"[]]", b"["] {
        assert_eq!(nesting_depth(trailing, Some(64)), None, "{trailing:?}");
    }
}
pub fn stale_buffer() {
    let mut s = EchoServer::new();
    s.fixed_echo(b"Authorization: Bearer s3cr3t-token", 4)
        .unwrap();
    let leaked = s.vuln_echo(b"hi", 60).unwrap().to_vec();
    assert!(
        leaked.windows(12).any(|w| w == b"s3cr3t-token"),
        "attack: over-read of a reused buffer, no unsafe needed"
    );
    s.fixed_echo(b"Authorization: Bearer s3cr3t-token", 4)
        .unwrap();
    assert_eq!(s.fixed_echo(b"hi", 60), None);
    assert_eq!(s.fixed_echo(b"hi", 2), Some(&b"hi"[..]));
    assert_eq!(
        s.fixed_echo(&[0; 129], 1),
        None,
        "too long: refused, no panic"
    );
    // what bounds checking DOES stop: reading past the allocation is None (or a panic), never neighbouring memory
    assert_eq!(s.vuln_echo(b"hi", 129), None);
}
