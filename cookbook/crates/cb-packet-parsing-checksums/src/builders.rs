//! Packet builders: the inverse of the views. Each one writes a header with its lengths and checksum filled in, so
//! the scenario and the tests can make valid packets of every kind.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::checksum::{checksum, l4_checksum};
use crate::headers::{ETH_VLAN, TcpOpt};

pub fn eth_frame(
    dst: [u8; 6],
    src: [u8; 6],
    vlan: Option<u16>,
    ethertype: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut f = [dst, src].concat();
    if let Some(v) = vlan {
        f.extend(ETH_VLAN.to_be_bytes());
        f.extend(v.to_be_bytes());
    }
    f.extend(ethertype.to_be_bytes());
    f.extend(payload);
    f
}

#[allow(clippy::too_many_arguments)] // one argument per header field
pub fn ipv4_packet(
    proto: u8,
    src: Ipv4Addr,
    dst: Ipv4Addr,
    id: u16,
    flags_frag: u16,
    ttl: u8,
    options: &[u8],
    payload: &[u8],
) -> Vec<u8> {
    assert!(options.len().is_multiple_of(4) && options.len() <= 40);
    let ihl = 20 + options.len();
    let mut p = vec![0x40 | (ihl / 4) as u8, 0];
    p.extend(((ihl + payload.len()) as u16).to_be_bytes());
    p.extend(id.to_be_bytes());
    p.extend(flags_frag.to_be_bytes());
    p.extend([ttl, proto, 0, 0]);
    p.extend(src.octets());
    p.extend(dst.octets());
    p.extend(options);
    let c = checksum(&[&p]);
    p[10..12].copy_from_slice(&c.to_be_bytes());
    p.extend(payload);
    p
}

pub(crate) fn ipv6_packet(
    next: u8,
    src: Ipv6Addr,
    dst: Ipv6Addr,
    hop: u8,
    payload: &[u8],
) -> Vec<u8> {
    let mut p = vec![0x60, 0, 0, 0];
    p.extend((payload.len() as u16).to_be_bytes());
    p.extend([next, hop]);
    p.extend(src.octets());
    p.extend(dst.octets());
    p.extend(payload);
    p
}

#[allow(clippy::too_many_arguments)] // one argument per header field
pub fn tcp_segment(
    src: &IpAddr,
    dst: &IpAddr,
    sport: u16,
    dport: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    win: u16,
    opts: &[TcpOpt],
    payload: &[u8],
) -> Vec<u8> {
    let mut o = Vec::new();
    for opt in opts {
        match opt {
            TcpOpt::Mss(m) => o.extend([2, 4, (m >> 8) as u8, *m as u8]),
            TcpOpt::WindowScale(s) => o.extend([3, 3, *s]),
            TcpOpt::SackPermitted => o.extend([4, 2]),
            TcpOpt::Timestamps(a, b) => {
                o.extend([8, 10]);
                o.extend(a.to_be_bytes());
                o.extend(b.to_be_bytes());
            }
            TcpOpt::Sack(blocks) => {
                o.extend([5, (2 + 8 * blocks.len()) as u8]);
                for (l, r) in blocks {
                    o.extend(l.to_be_bytes());
                    o.extend(r.to_be_bytes());
                }
            }
            TcpOpt::Nop => o.push(1),
            TcpOpt::Eol => o.push(0),
            TcpOpt::Unknown(_) => {}
        }
    }
    while o.len() % 4 != 0 {
        o.push(1);
    }
    let mut s = Vec::new();
    s.extend(sport.to_be_bytes());
    s.extend(dport.to_be_bytes());
    s.extend(seq.to_be_bytes());
    s.extend(ack.to_be_bytes());
    s.extend([(((20 + o.len()) / 4) << 4) as u8, flags]);
    s.extend(win.to_be_bytes());
    s.extend([0, 0, 0, 0]);
    s.extend(&o);
    s.extend(payload);
    let c = l4_checksum(src, dst, 6, &s);
    s[16..18].copy_from_slice(&c.to_be_bytes());
    s
}

pub fn udp_datagram(src: &IpAddr, dst: &IpAddr, sport: u16, dport: u16, payload: &[u8]) -> Vec<u8> {
    let mut s = [
        sport.to_be_bytes(),
        dport.to_be_bytes(),
        ((8 + payload.len()) as u16).to_be_bytes(),
        [0, 0],
    ]
    .concat();
    s.extend(payload);
    let c = match l4_checksum(src, dst, 17, &s) {
        0 => 0xffff, // 0 means "no checksum" in UDP, so a computed 0 is sent as all ones
        c => c,
    };
    s[6..8].copy_from_slice(&c.to_be_bytes());
    s
}

/// ICMPv4 (proto 1, no pseudo-header) or ICMPv6 (proto 58, with pseudo-header) echo request/reply.
pub(crate) fn icmp_echo(
    src: &IpAddr,
    dst: &IpAddr,
    reply: bool,
    id: u16,
    seq: u16,
    payload: &[u8],
) -> Vec<u8> {
    let ty = match (src.is_ipv4(), reply) {
        (true, false) => 8,
        (true, true) => 0,
        (false, false) => 128,
        (false, true) => 129,
    };
    let mut m = vec![ty, 0, 0, 0];
    m.extend(id.to_be_bytes());
    m.extend(seq.to_be_bytes());
    m.extend(payload);
    let c = if src.is_ipv4() {
        checksum(&[&m])
    } else {
        l4_checksum(src, dst, 58, &m)
    };
    m[2..4].copy_from_slice(&c.to_be_bytes());
    m
}

pub(crate) fn arp_packet(
    op: u16,
    sha: [u8; 6],
    spa: Ipv4Addr,
    tha: [u8; 6],
    tpa: Ipv4Addr,
) -> Vec<u8> {
    let mut p = vec![0, 1, 8, 0, 6, 4];
    p.extend(op.to_be_bytes());
    p.extend(sha);
    p.extend(spa.octets());
    p.extend(tha);
    p.extend(tpa.octets());
    p
}
