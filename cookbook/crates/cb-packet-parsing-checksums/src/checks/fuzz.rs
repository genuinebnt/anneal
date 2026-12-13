//! Section 5: 30,000 random, shaped and mutated packets and 3,000 mutated pcap files. Every one ends in a result or
//! an error, never a panic.

use crate::builders::eth_frame;
use crate::corpus::{MAC_A, MAC_B, Rng, mutate};
use crate::dissect::{Kind, describe, dissect};
use crate::flows::FlowTable;
use crate::headers::{ETH_ARP, ETH_IPV4, ETH_IPV6, ETH_VLAN, Eth};
use crate::pcap::PcapReader;
use crate::reassembly::{Reasm, Reassembler};

pub fn fuzz(rng: &mut Rng, frames: &[Vec<u8>], capture: &[u8]) -> String {
    let (mut ok, mut err, mut reasm_ok) = (0u32, 0u32, 0u32);
    let mut table = FlowTable::new(5000);
    let mut re = Reassembler::new(32, 64);
    let mut feed = |buf: &[u8], table: &mut FlowTable, re: &mut Reassembler| match dissect(buf) {
        Ok(p) => {
            ok += 1;
            if let Kind::Ip(i) = &p.kind {
                table.update(i);
                if i.frag.is_some()
                    && i.src.is_ipv4()
                    && let Ok(eth) = Eth::parse(buf)
                    && matches!(re.add(eth.payload), Reasm::Complete(_))
                {
                    reasm_ok += 1;
                }
            }
            let _ = describe(&p);
        }
        Err(_) => err += 1,
    };
    for i in 0..30_000 {
        let input: Vec<u8> = match i % 3 {
            0 => (0..rng.below(120)).map(|_| rng.next() as u8).collect(),
            1 => {
                // random bytes behind a valid-looking Ethernet header so the deeper parsers get exercised
                let et = [ETH_IPV4, ETH_IPV6, ETH_ARP, ETH_VLAN][rng.below(4)];
                let mut v = eth_frame(MAC_A, MAC_B, None, et, &[]);
                v.extend((0..rng.below(100)).map(|_| rng.next() as u8));
                if v.len() > 14 && rng.below(2) == 0 {
                    v[14] = if et == ETH_IPV6 {
                        0x60
                    } else {
                        0x40 | (rng.below(16) as u8)
                    };
                }
                v
            }
            _ => {
                let k = rng.below(frames.len());
                mutate(rng, &frames[k])
            }
        };
        feed(&input, &mut table, &mut re);
    }
    let mut pcap_ok = 0;
    for _ in 0..3000 {
        let mut d = mutate(rng, &capture[..capture.len().min(400)]);
        if rng.below(2) == 0 && d.len() > 4 {
            d[..4].copy_from_slice(&0xa1b2_c3d4u32.to_le_bytes());
        }
        if let Ok(r) = PcapReader::open(&d) {
            pcap_ok += r.filter(|x| x.is_ok()).count();
        }
    }
    let line = format!(
        "-- fuzz: 30000 packets (random, shaped, mutated valid) -> {ok} dissected, {err} rejected with an error, 0 panics; {reasm_ok} random fragment sets completed; 3000 mutated pcap files -> {pcap_ok} records read, 0 panics"
    );
    assert_eq!(ok + err, 30_000);
    assert!(
        ok > 1000 && err > 1000,
        "the fuzz inputs must exercise both outcomes"
    );
    line
}
