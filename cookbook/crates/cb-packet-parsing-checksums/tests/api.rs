//! The public API, used the way a reader would: build a frame, dissect it, write it to a pcap file, read it back.

use std::net::{IpAddr, Ipv4Addr};

use packet_parsing_checksums::{
    Kind, L4, ParseError, PcapReader, PcapWriter, describe, dissect, eth_frame, ipv4_packet,
    udp_datagram,
};

fn dns_query() -> Vec<u8> {
    let (a, b) = (Ipv4Addr::new(192, 0, 2, 1), Ipv4Addr::new(192, 0, 2, 53));
    let udp = udp_datagram(&IpAddr::V4(a), &IpAddr::V4(b), 3333, 53, b"query");
    eth_frame(
        [2; 6],
        [4; 6],
        None,
        0x0800,
        &ipv4_packet(17, a, b, 1, 0, 64, &[], &udp),
    )
}

#[test]
fn a_built_frame_dissects_with_its_checksums_verified() {
    let p = dissect(&dns_query()).unwrap();
    let Kind::Ip(ip) = &p.kind else {
        panic!("{:?}", p.kind)
    };
    assert_eq!((ip.proto, ip.ttl, ip.hdr_csum_ok), (17, 64, Some(true)));
    assert!(matches!(ip.l4, L4::Udp { csum_ok: true, .. }));
    assert_eq!(
        describe(&p),
        "IP 192.0.2.1.3333 > 192.0.2.53.53: UDP, length 5"
    );
}

#[test]
fn a_frame_cut_short_is_an_error() {
    let f = dns_query();
    for n in [0, 13, 20, 33] {
        assert!(dissect(&f[..n]).is_err(), "{n} bytes");
    }
    assert!(matches!(dissect(&f[..10]), Err(ParseError::Truncated(_))));
}

#[test]
fn frames_survive_a_pcap_round_trip() {
    let mut w = PcapWriter::new(false, true, 65535, 1);
    w.packet(1_700_000_000, 42, &dns_query(), 47);
    let recs: Vec<_> = PcapReader::open(w.bytes())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(
        (recs[0].sec, recs[0].nsec, recs[0].data),
        (1_700_000_000, 42, &dns_query()[..])
    );
}
