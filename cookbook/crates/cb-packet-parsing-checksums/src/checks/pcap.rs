//! Section 4: pcap round trips in all four variants, bad files are errors, and the synthetic capture goes to disk
//! and back, then through the dissector, the reassembler and the flow table.

use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::checksum::l4_verify;
use crate::corpus::{A4, B4};
use crate::dissect::{Kind, describe, dissect};
use crate::flows::{FlowKey, FlowTable, TcpState};
use crate::headers::{Eth, Ipv4, ParseError, R, Udp};
use crate::pcap::{PcapReader, PcapWriter};
use crate::reassembly::{Reasm, Reassembler};

pub fn pcap_round_trip(frames: &[Vec<u8>]) -> String {
    for (be, nanos) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut w = PcapWriter::new(be, nanos, 65535, 1);
        for (i, f) in frames.iter().enumerate() {
            w.packet(
                1_700_000_000 + i as u32,
                if nanos { 123_456_789 } else { 123_456 },
                f,
                f.len() as u32,
            );
        }
        let r = PcapReader::open(&w.buf).unwrap();
        assert_eq!(
            (r.be, r.nanos, r.linktype, r.snaplen),
            (be, nanos, 1, 65535)
        );
        let recs: Vec<_> = r.collect::<R<Vec<_>>>().unwrap();
        assert_eq!(recs.len(), frames.len());
        for (i, (rec, f)) in recs.iter().zip(frames).enumerate() {
            assert_eq!(rec.data, &f[..]);
            assert_eq!(
                (rec.sec, rec.nsec),
                (
                    1_700_000_000 + i as u32,
                    if nanos { 123_456_789 } else { 123_456_000 }
                )
            );
        }
    }
    let line = "-- pcap round trip OK for all four variants (little/big endian x microsecond/nanosecond magic)".to_string();
    assert!(PcapReader::open(b"not a pcap file at all, just text....").is_err());
    let mut w = PcapWriter::new(false, false, 65535, 1);
    w.packet(1, 2, &[1, 2, 3, 4], 4);
    let cut = &w.buf[..w.buf.len() - 2];
    assert_eq!(
        PcapReader::open(cut).unwrap().next().unwrap().err(),
        Some(ParseError::Truncated("pcap record body"))
    );
    line
}

/// Writes the scenario to a pcap file on disk, reads it back and prints a tcpdump-style line per packet, the
/// reassembled datagram and the flow table. Returns the lines and the capture's bytes (the fuzz mutates them).
pub fn capture_summary(frames: &[Vec<u8>]) -> (Vec<String>, Vec<u8>) {
    let mut lines = Vec::new();
    let mut w = PcapWriter::new(false, false, 65535, 1);
    for (i, f) in frames.iter().enumerate() {
        w.packet(
            1_700_000_000 + (i as u32 / 4),
            (i as u32 % 4) * 250_000 + 123,
            f,
            f.len() as u32,
        );
    }
    // One file name per call: `cargo test` runs checks on several threads of one process at once.
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("cookbook_packets_{}_{n}.pcap", std::process::id()));
    std::fs::write(&path, &w.buf).unwrap();
    let data = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(data, w.buf);
    lines.push(format!(
        "-- tcpdump-style summary of the synthetic capture ({} bytes, {} packets):",
        data.len(),
        frames.len()
    ));
    let mut table = FlowTable::new(1000);
    let mut re = Reassembler::new(64, 128);
    for rec in PcapReader::open(&data).unwrap() {
        let rec = rec.unwrap();
        let p = dissect(rec.data).unwrap();
        let t = rec.sec % 86400;
        lines.push(format!(
            "   {:02}:{:02}:{:02}.{:06} {}",
            t / 3600,
            t / 60 % 60,
            t % 60,
            rec.nsec / 1000,
            describe(&p)
        ));
        if let Kind::Ip(i) = &p.kind {
            table.update(i);
            if i.frag.is_some() && i.src.is_ipv4() {
                let eth = Eth::parse(rec.data).unwrap();
                if let Reasm::Complete(full) = re.add(eth.payload) {
                    let ip = Ipv4::parse(&full).unwrap();
                    let u = Udp::parse(ip.payload).unwrap();
                    assert!(l4_verify(
                        &IpAddr::V4(ip.src()),
                        &IpAddr::V4(ip.dst()),
                        17,
                        u.b
                    ));
                    lines.push(format!(
                        "   ... reassembled datagram id {}: UDP {} > {}, {} payload bytes, checksum OK",
                        i.id,
                        u.sport(),
                        u.dport(),
                        u.payload().len()
                    ));
                    assert_eq!(u.payload().len(), 3000);
                }
            }
        }
    }
    lines.push(format!("-- flow table ({} flows):", table.flows.len()));
    let mut keys: Vec<_> = table.flows.keys().cloned().collect();
    keys.sort();
    for k in &keys {
        let f = &table.flows[k];
        lines.push(format!(
            "   proto {:>2} {}:{} <-> {}:{}  pkts {:?} bytes {:?} state {:?}",
            k.proto, k.a.0, k.a.1, k.b.0, k.b.1, f.packets, f.bytes, f.state
        ));
    }
    let web = &table.flows[&FlowKey {
        a: (IpAddr::V4(A4), 50000),
        b: (IpAddr::V4(B4), 80),
        proto: 6,
    }];
    assert_eq!(web.state, Some(TcpState::Closed));
    assert_eq!(
        (web.packets, web.bytes),
        ([5, 3], [18, 100]),
        "both directions of the TCP connection share one flow"
    );
    assert_eq!(
        table.flows.len(),
        3,
        "tcp/v4, udp dns, tcp/v6 (ICMP and fragments carry no ports)"
    );
    (lines, w.buf)
}
