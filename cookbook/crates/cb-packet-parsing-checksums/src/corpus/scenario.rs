//! The synthetic capture both the binary and the tests use: 20 frames covering ARP, a TCP connection in VLAN 100,
//! ICMP echo, UDP with an IPv4 option, IPv6 with an extension header, ICMPv6, and a fragmented UDP datagram delivered
//! out of order with a duplicate. Also the seeded generator and the mutator the fuzz uses.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::builders::{
    arp_packet, eth_frame, icmp_echo, ipv4_packet, ipv6_packet, tcp_segment, udp_datagram,
};
use crate::headers::{ACK, ETH_ARP, ETH_IPV4, ETH_IPV6, FIN, PSH, SYN, TcpOpt};
use crate::reassembly::fragment_v4;

/// A seeded xorshift generator, so every random check is reproducible.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed`.
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub const MAC_A: [u8; 6] = [2, 0, 0, 0, 0, 1];
pub const MAC_B: [u8; 6] = [2, 0, 0, 0, 0, 2];
pub const A4: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
pub const B4: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 2);

#[allow(clippy::too_many_arguments)] // one argument per header field
pub fn tcp4(
    sport: u16,
    dport: u16,
    from_a: bool,
    seq: u32,
    ack: u32,
    flags: u8,
    opts: &[TcpOpt],
    payload: &[u8],
    id: u16,
) -> Vec<u8> {
    let (s, d, ms, md) = if from_a {
        (A4, B4, MAC_A, MAC_B)
    } else {
        (B4, A4, MAC_B, MAC_A)
    };
    let (sp, dp) = if from_a {
        (sport, dport)
    } else {
        (dport, sport)
    };
    let seg = tcp_segment(
        &IpAddr::V4(s),
        &IpAddr::V4(d),
        sp,
        dp,
        seq,
        ack,
        flags,
        64240,
        opts,
        payload,
    );
    eth_frame(
        md,
        ms,
        Some(100),
        ETH_IPV4,
        &ipv4_packet(6, s, d, id, 0x4000, 64, &[], &seg),
    )
}

pub fn scenario() -> (Vec<Vec<u8>>, Vec<u8>) {
    let mut f: Vec<Vec<u8>> = Vec::new();
    let (a, b) = (IpAddr::V4(A4), IpAddr::V4(B4));
    // ARP
    f.push(eth_frame(
        [0xff; 6],
        MAC_A,
        None,
        ETH_ARP,
        &arp_packet(1, MAC_A, A4, [0; 6], B4),
    ));
    f.push(eth_frame(
        MAC_A,
        MAC_B,
        None,
        ETH_ARP,
        &arp_packet(2, MAC_B, B4, MAC_A, A4),
    ));
    // TCP in VLAN 100: handshake, request, response, close
    let syn_opts = [
        TcpOpt::Mss(1460),
        TcpOpt::SackPermitted,
        TcpOpt::Timestamps(1000, 0),
        TcpOpt::Nop,
        TcpOpt::WindowScale(7),
    ];
    let req = b"GET / HTTP/1.0\r\n\r\n";
    let resp = vec![b'x'; 100];
    f.push(tcp4(50000, 80, true, 1000, 0, SYN, &syn_opts, &[], 1));
    f.push(tcp4(
        50000,
        80,
        false,
        7000,
        1001,
        SYN | ACK,
        &[
            TcpOpt::Mss(1460),
            TcpOpt::SackPermitted,
            TcpOpt::Timestamps(2000, 1000),
            TcpOpt::Nop,
            TcpOpt::WindowScale(8),
        ],
        &[],
        1,
    ));
    f.push(tcp4(50000, 80, true, 1001, 7001, ACK, &[], &[], 2));
    f.push(tcp4(50000, 80, true, 1001, 7001, PSH | ACK, &[], req, 3));
    f.push(tcp4(
        50000,
        80,
        false,
        7001,
        1001 + req.len() as u32,
        PSH | ACK,
        &[TcpOpt::Sack(vec![(5, 9)])],
        &resp,
        2,
    ));
    f.push(tcp4(
        50000,
        80,
        true,
        1001 + req.len() as u32,
        7101,
        FIN | ACK,
        &[],
        &[],
        4,
    ));
    f.push(tcp4(
        50000,
        80,
        false,
        7101,
        1002 + req.len() as u32,
        FIN | ACK,
        &[],
        &[],
        3,
    ));
    f.push(tcp4(
        50000,
        80,
        true,
        1002 + req.len() as u32,
        7102,
        ACK,
        &[],
        &[],
        5,
    ));
    // ICMP echo
    for (reply, seq) in [(false, 1), (true, 1)] {
        let (s, d, ms, md) = if reply {
            (B4, A4, MAC_B, MAC_A)
        } else {
            (A4, B4, MAC_A, MAC_B)
        };
        let m = icmp_echo(
            &IpAddr::V4(s),
            &IpAddr::V4(d),
            reply,
            0x1234,
            seq,
            b"abcdefgh",
        );
        f.push(eth_frame(
            md,
            ms,
            None,
            ETH_IPV4,
            &ipv4_packet(1, s, d, 100 + seq, 0, 64, &[], &m),
        ));
    }
    // UDP query and response (with an IPv4 option: 4 NOPs-equivalent padding, to exercise IHL > 5)
    let q = udp_datagram(&a, &b, 40000, 53, b"\x12\x34\x01\x00\x00\x01example");
    f.push(eth_frame(
        MAC_B,
        MAC_A,
        None,
        ETH_IPV4,
        &ipv4_packet(17, A4, B4, 200, 0, 64, &[1, 1, 1, 0], &q),
    ));
    let r = udp_datagram(&b, &a, 53, 40000, b"\x12\x34\x81\x80reply-bytes");
    f.push(eth_frame(
        MAC_A,
        MAC_B,
        None,
        ETH_IPV4,
        &ipv4_packet(17, B4, A4, 201, 0, 64, &[], &r),
    ));
    // IPv6: TCP SYN behind a destination-options header, then ICMPv6 echo
    let (a6, b6) = (
        Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1),
        Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 2),
    );
    let syn6 = tcp_segment(
        &IpAddr::V6(a6),
        &IpAddr::V6(b6),
        51000,
        443,
        42,
        0,
        SYN,
        65535,
        &[TcpOpt::Mss(1440), TcpOpt::SackPermitted],
        &[],
    );
    let dstopts = [&[6u8, 0, 1, 4, 0, 0, 0, 0][..], &syn6].concat(); // next=TCP, hdr ext len 0, PadN option
    f.push(eth_frame(
        MAC_B,
        MAC_A,
        None,
        ETH_IPV6,
        &ipv6_packet(60, a6, b6, 64, &dstopts),
    ));
    let e6 = icmp_echo(&IpAddr::V6(a6), &IpAddr::V6(b6), false, 7, 1, b"ping6");
    f.push(eth_frame(
        MAC_B,
        MAC_A,
        None,
        ETH_IPV6,
        &ipv6_packet(58, a6, b6, 64, &e6),
    ));
    // A 3000-byte UDP datagram fragmented at MTU 1500, delivered out of order with a duplicate
    let big: Vec<u8> = (0..3000u32).map(|i| (i * 7 + 3) as u8).collect();
    let udp = udp_datagram(&a, &b, 6000, 7000, &big);
    let whole = ipv4_packet(17, A4, B4, 777, 0, 64, &[], &udp);
    let fr = fragment_v4(&whole, 1500);
    assert_eq!(fr.len(), 3);
    for i in [2usize, 0, 1, 0] {
        f.push(eth_frame(MAC_B, MAC_A, None, ETH_IPV4, &fr[i]));
    }
    (f, whole)
}

pub fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut v = base.to_vec();
    match rng.below(5) {
        0 => {
            for _ in 0..1 + rng.below(4) {
                if !v.is_empty() {
                    let i = rng.below(v.len());
                    v[i] ^= 1 << rng.below(8);
                }
            }
        }
        1 => v.truncate(rng.below(v.len() + 1)),
        2 => {
            for _ in 0..rng.below(20) {
                v.push(rng.next() as u8);
            }
        }
        3 => {
            if !v.is_empty() {
                let i = rng.below(v.len());
                v[i] = rng.next() as u8;
                let j = rng.below(v.len());
                v[j] = [0, 0xff, 0x80][rng.below(3)];
            }
        }
        _ => {
            let i = rng.below(v.len() + 1);
            let n = rng.below(8);
            v.splice(i..i, (0..n).map(|_| rng.next() as u8));
        }
    }
    v
}
