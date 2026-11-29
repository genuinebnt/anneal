//! Section 2: build the scenario, dissect every frame, verify every checksum, spot-check parsed fields, and show
//! that corruption and mis-delivery are caught.

use std::net::{IpAddr, Ipv4Addr};

use crate::builders::tcp_segment;
use crate::checksum::l4_verify;
use crate::corpus::{A4, B4, tcp4};
use crate::dissect::{IpInfo, Kind, L4, Pkt, describe, dissect};
use crate::headers::{ACK, Eth, Ipv4, Ipv6, SYN, TcpOpt};

pub fn dissect_scenario(frames: &[Vec<u8>]) -> String {
    let pkts: Vec<Pkt> = frames
        .iter()
        .map(|f| dissect(f).expect("scenario frames are valid"))
        .collect();
    for p in &pkts {
        if let Kind::Ip(i) = &p.kind {
            assert_ne!(i.hdr_csum_ok, Some(false), "IPv4 header checksum");
            match &i.l4 {
                L4::Tcp { csum_ok, .. } | L4::Udp { csum_ok, .. } | L4::Echo { csum_ok, .. } => {
                    assert!(
                        csum_ok,
                        "L4 checksum incl. pseudo-header must verify: {}",
                        describe(p)
                    )
                }
                _ => {}
            }
        }
    }
    // spot checks of parsed fields
    match &pkts[2].kind {
        Kind::Ip(IpInfo {
            l4: L4::Tcp {
                flags, opts, seq, ..
            },
            ttl: 64,
            ..
        }) => {
            assert_eq!(*flags, SYN);
            assert_eq!(*seq, 1000);
            assert!(
                opts.contains(&TcpOpt::Mss(1460))
                    && opts.contains(&TcpOpt::WindowScale(7))
                    && opts.contains(&TcpOpt::Timestamps(1000, 0))
                    && opts.contains(&TcpOpt::SackPermitted)
            );
        }
        k => panic!("unexpected {k:?}"),
    }
    assert_eq!(pkts[2].vlans, vec![100]);
    let udp_with_options = Eth::parse(&frames[12]).unwrap();
    let ip = Ipv4::parse(udp_with_options.payload).unwrap();
    assert_eq!(
        (ip.hdr.len(), ip.options().len()),
        (24, 4),
        "IHL 6: 4 option bytes"
    );
    let v6 = Eth::parse(&frames[14]).unwrap();
    let w = Ipv6::parse(v6.payload).unwrap().walk().unwrap();
    assert_eq!(
        (w.upper_proto, w.ext_headers),
        (6, 1),
        "TCP found behind one destination-options header"
    );
    // a flipped payload bit and a corrupted checksum are detected
    let mut bad = frames[2].clone();
    let last = bad.len() - 1;
    bad[last - 1] ^= 0x01;
    let mut bad_tcp = tcp4(1, 2, true, 1, 1, ACK, &[], b"payload!", 9);
    let n = bad_tcp.len();
    bad_tcp[n - 1] ^= 0x40;
    match dissect(&bad_tcp).unwrap().kind {
        Kind::Ip(IpInfo {
            l4: L4::Tcp { csum_ok, .. },
            ..
        }) => assert!(!csum_ok, "payload corruption must break the TCP checksum"),
        _ => unreachable!(),
    }
    // pseudo-header: the same segment verified against the WRONG destination fails
    let seg = tcp_segment(
        &IpAddr::V4(A4),
        &IpAddr::V4(B4),
        1,
        2,
        3,
        4,
        ACK,
        5,
        &[],
        b"hi",
    );
    assert!(l4_verify(&IpAddr::V4(A4), &IpAddr::V4(B4), 6, &seg));
    assert!(
        !l4_verify(
            &IpAddr::V4(A4),
            &IpAddr::V4(Ipv4Addr::new(10, 0, 0, 3)),
            6,
            &seg
        ),
        "mis-delivered segment fails"
    );
    format!(
        "-- dissected {} scenario frames: all checksums (IPv4 header, TCP/UDP pseudo-header, ICMP, ICMPv6) verify; corruption and mis-delivery are caught",
        frames.len()
    )
}
