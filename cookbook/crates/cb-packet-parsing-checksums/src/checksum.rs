//! The Internet checksum (RFC 1071): the ones' complement of the ones' complement sum of 16-bit big-endian words,
//! with an odd trailing byte padded with 0. The sum is order-independent and its carries can be folded in at the end.
//! Verifying means summing everything, checksum field included, and getting 0xFFFF. RFC 1624's incremental update
//! patches a checksum when one word changes. TCP, UDP and ICMPv6 also cover a PSEUDO-HEADER (addresses, protocol,
//! length), so a segment delivered to the wrong host or protocol fails.

use std::net::IpAddr;

/// Add 16-bit big-endian words into a wide accumulator (no folding yet, so no carry is ever lost).
pub(crate) fn sum16(data: &[u8]) -> u64 {
    let mut s = 0u64;
    let (words, rest) = data.as_chunks::<2>();
    for w in words {
        s += u16::from_be_bytes(*w) as u64;
    }
    if let [last] = rest {
        s += (*last as u64) << 8;
    }
    s
}
/// Fold carries back in: the ones' complement SUM.
pub(crate) fn fold(mut s: u64) -> u16 {
    while s >> 16 != 0 {
        s = (s & 0xffff) + (s >> 16);
    }
    s as u16
}
/// The Internet checksum of `parts` (only the LAST part may have odd length).
pub fn checksum(parts: &[&[u8]]) -> u16 {
    !fold(parts.iter().map(|p| sum16(p)).sum())
}
/// RFC 1624 eqn 3: HC' = ~(~HC + ~m + m') for one 16-bit word changing from m to m'.
pub(crate) fn csum_update(hc: u16, m: u16, m_new: u16) -> u16 {
    !fold((!hc) as u64 + (!m) as u64 + m_new as u64)
}
fn ip_octets(ip: &IpAddr) -> Vec<u8> {
    match ip {
        IpAddr::V4(a) => a.octets().to_vec(),
        IpAddr::V6(a) => a.octets().to_vec(),
    }
}
/// TCP/UDP/ICMPv6 pseudo-header (RFC 793 / RFC 8200 section 8.1).
fn pseudo_header(src: &IpAddr, dst: &IpAddr, proto: u8, len: usize) -> Vec<u8> {
    let mut p = ip_octets(src);
    p.extend(ip_octets(dst));
    if src.is_ipv4() {
        p.extend([0, proto]);
        p.extend((len as u16).to_be_bytes());
    } else {
        p.extend((len as u32).to_be_bytes());
        p.extend([0, 0, 0, proto]);
    }
    p
}
/// Checksum to PUT in a segment whose checksum field is currently zero.
pub(crate) fn l4_checksum(src: &IpAddr, dst: &IpAddr, proto: u8, seg: &[u8]) -> u16 {
    checksum(&[&pseudo_header(src, dst, proto, seg.len()), seg])
}
/// Verify a received segment (checksum field included): the sum must be 0xFFFF.
pub fn l4_verify(src: &IpAddr, dst: &IpAddr, proto: u8, seg: &[u8]) -> bool {
    fold(sum16(&pseudo_header(src, dst, proto, seg.len())) + sum16(seg)) == 0xffff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_with_its_checksum_inside_sums_to_all_ones() {
        let mut d = vec![0x45, 0x00, 0x12, 0x34, 0x00, 0x00, 0xab, 0xcd];
        let c = checksum(&[&d]);
        d[4..6].copy_from_slice(&c.to_be_bytes());
        assert_eq!(fold(sum16(&d)), 0xffff);
    }

    #[test]
    fn word_order_does_not_change_the_sum() {
        assert_eq!(
            checksum(&[&[1, 2, 3, 4, 5, 6]]),
            checksum(&[&[5, 6, 1, 2, 3, 4]])
        );
        assert_eq!(
            checksum(&[&[1, 2], &[3, 4, 5]]),
            checksum(&[&[1, 2, 3, 4, 5]]),
            "parts are just concatenated"
        );
    }

    #[test]
    fn the_pseudo_header_ties_a_segment_to_its_addresses() {
        let (a, b, c) = ([10, 0, 0, 1], [10, 0, 0, 2], [10, 0, 0, 3]);
        let (a, b, c) = (IpAddr::from(a), IpAddr::from(b), IpAddr::from(c));
        let mut seg = vec![0u8; 8];
        seg[4] = 0;
        seg[5] = 8; // UDP length
        let csum = l4_checksum(&a, &b, 17, &seg);
        seg[6..8].copy_from_slice(&csum.to_be_bytes());
        assert!(l4_verify(&a, &b, 17, &seg));
        assert!(!l4_verify(&a, &c, 17, &seg), "the wrong destination");
        assert!(!l4_verify(&a, &b, 6, &seg), "the wrong protocol");
    }
}
