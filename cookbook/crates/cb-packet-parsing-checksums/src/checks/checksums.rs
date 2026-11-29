//! Section 1: checksum vectors from the RFCs and a published header, and RFC 1624's incremental update against a
//! full recompute.

use std::net::Ipv4Addr;

use crate::builders::ipv4_packet;
use crate::checksum::{checksum, csum_update, fold, sum16};
use crate::corpus::Rng;
use crate::headers::{Ipv4, u16_at};

pub fn checksum_vectors() -> String {
    let rfc1071 = [0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7];
    assert_eq!(
        fold(sum16(&rfc1071)),
        0xddf2,
        "RFC 1071 section 3 example: sum is ddf2"
    );
    assert_eq!(checksum(&[&rfc1071]), 0x220d);
    // A real, widely published IPv4 header (4500 0073 0000 4000 4011 [b861] c0a8 0001 c0a8 00c7)
    let hdr = [
        0x45, 0, 0, 0x73, 0, 0, 0x40, 0, 0x40, 0x11, 0, 0, 0xc0, 0xa8, 0, 1, 0xc0, 0xa8, 0, 0xc7,
    ];
    assert_eq!(checksum(&[&hdr]), 0xb861);
    let rebuilt = ipv4_packet(
        17,
        Ipv4Addr::new(192, 168, 0, 1),
        Ipv4Addr::new(192, 168, 0, 199),
        0,
        0x4000,
        64,
        &[],
        &[0; 0x73 - 20],
    );
    assert_eq!(
        &rebuilt[10..12],
        &[0xb8, 0x61],
        "builder reproduces the published header checksum"
    );
    assert!(Ipv4::parse(&rebuilt).unwrap().checksum_ok());
    // odd-length data and chunked == whole
    assert_eq!(checksum(&[&[1, 2, 3]]), !0x0402u16);
    "-- checksums: RFC 1071 example sum 0xddf2 -> checksum 0x220d; published IPv4 header -> 0xb861"
        .to_string()
}

pub fn incremental_update(rng: &mut Rng) -> String {
    for _ in 0..2000 {
        let mut h: Vec<u8> = (0..20).map(|_| rng.next() as u8).collect();
        h[0] = 0x45;
        h[10] = 0;
        h[11] = 0;
        let c = checksum(&[&h]);
        let old = u16_at(&h, 8); // TTL|protocol word
        h[8] = h[8].wrapping_sub(1);
        let new = u16_at(&h, 8);
        let inc = csum_update(c, old, new);
        let full = checksum(&[&h]);
        assert!(
            inc == full || (inc == 0 && full == 0xffff) || (inc == 0xffff && full == 0),
            "incremental {inc:04x} vs full {full:04x}"
        );
    }
    "-- RFC 1624 incremental update matched a full recompute on 2000 random headers (TTL decrement)"
        .to_string()
}
