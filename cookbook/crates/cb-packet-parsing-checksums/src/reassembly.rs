//! IPv4 fragmentation and reassembly. Fragments carry payload offsets in multiples of 8 and share (src, dst, id,
//! protocol); the last has MF=0. Reassembly is attack surface: out-of-order and duplicate fragments must work, but an
//! OVERLAP with different bytes (teardrop) drops the whole datagram, and sizes past 65535 (ping of death), too many
//! fragments and an unbounded table are all capped.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::Ipv4Addr;

use crate::builders::ipv4_packet;
use crate::headers::{Ipv4, u16_at};

pub fn fragment_v4(packet: &[u8], mtu: usize) -> Vec<Vec<u8>> {
    let ip = Ipv4::parse(packet).unwrap();
    assert!(
        ip.hdr.len() == 20 && mtu >= 28,
        "this demo fragments option-less packets"
    );
    let per = (mtu - 20) / 8 * 8;
    let mut out = Vec::new();
    for (i, chunk) in ip.payload.chunks(per).enumerate() {
        let last = (i + 1) * per >= ip.payload.len();
        let ff = ((i * per / 8) as u16) | if last { 0 } else { 0x2000 };
        out.push(ipv4_packet(
            ip.proto(),
            ip.src(),
            ip.dst(),
            ip.id(),
            ff,
            ip.ttl(),
            &[],
            chunk,
        ));
    }
    out
}

#[derive(Debug, PartialEq)]
pub enum Reasm {
    Pending,
    Complete(Vec<u8>), // a full IPv4 packet, fragment fields cleared, checksum recomputed
    Rejected(&'static str),
}

#[derive(Default)]
pub(crate) struct Datagram {
    frags: BTreeMap<usize, Vec<u8>>,
    total: Option<usize>,
    first_hdr: Option<Vec<u8>>,
}

pub struct Reassembler {
    pub(crate) table: HashMap<(Ipv4Addr, Ipv4Addr, u16, u8), Datagram>,
    order: VecDeque<(Ipv4Addr, Ipv4Addr, u16, u8)>,
    max_datagrams: usize,
    max_frags: usize,
    pub(crate) evicted: usize,
}

impl Reassembler {
    pub fn new(max_datagrams: usize, max_frags: usize) -> Self {
        Reassembler {
            table: HashMap::new(),
            order: VecDeque::new(),
            max_datagrams,
            max_frags,
            evicted: 0,
        }
    }
    fn drop_key(&mut self, k: &(Ipv4Addr, Ipv4Addr, u16, u8)) {
        self.table.remove(k);
        self.order.retain(|x| x != k);
    }
    /// Feed one IPv4 packet that is a fragment. Policy: exact duplicates are ignored; ANY other overlap, an
    /// inconsistent end, or a size over 65535 drops the whole datagram (so the attacker's overlap cannot pick
    /// which bytes win, and nothing is ever corrupted).
    pub fn add(&mut self, packet: &[u8]) -> Reasm {
        let ip = match Ipv4::parse(packet) {
            Ok(ip) => ip,
            Err(_) => return Reasm::Rejected("unparseable"),
        };
        let (off, data) = (ip.frag_offset_bytes(), ip.payload);
        let end = off + data.len();
        if data.is_empty() {
            return Reasm::Rejected("empty fragment");
        }
        if end > 65535 - 20 {
            return Reasm::Rejected("reassembled size over 65535 (ping of death)");
        }
        if ip.mf() && data.len() % 8 != 0 {
            return Reasm::Rejected("non-final fragment not a multiple of 8");
        }
        let key = (ip.src(), ip.dst(), ip.id(), ip.proto());
        if !self.table.contains_key(&key) {
            if self.table.len() >= self.max_datagrams
                && let Some(old) = self.order.pop_front()
            {
                self.table.remove(&old);
                self.evicted += 1;
            }
            self.order.push_back(key);
            self.table.insert(key, Datagram::default());
        }
        let d = self.table.get_mut(&key).unwrap();
        // Only the last stored fragment that starts before `end` can overlap: stored fragments never overlap each
        // other, so nothing further left can.
        if let Some((&o, existing)) = d.frags.range(..end).next_back() {
            let o_end = o + existing.len();
            if o_end > off {
                if off >= o && end <= o_end && existing[off - o..end - o] == *data {
                    return Reasm::Pending; // exact duplicate (or sub-range of one): ignore
                }
                self.drop_key(&key);
                return Reasm::Rejected("overlapping fragments (teardrop-style): datagram dropped");
            }
        }
        if !ip.mf() {
            if d.total.is_some_and(|t| t != end)
                || d.frags
                    .keys()
                    .next_back()
                    .is_some_and(|&o| o + d.frags[&o].len() > end)
            {
                self.drop_key(&key);
                return Reasm::Rejected("conflicting end of datagram");
            }
            d.total = Some(end);
        } else if d.total.is_some_and(|t| end > t) {
            self.drop_key(&key);
            return Reasm::Rejected("fragment beyond declared end");
        }
        if d.frags.len() >= self.max_frags {
            self.drop_key(&key);
            return Reasm::Rejected("too many fragments");
        }
        if off == 0 {
            d.first_hdr = Some(ip.hdr.to_vec());
        }
        d.frags.insert(off, data.to_vec());
        let Some(total) = d.total else {
            return Reasm::Pending;
        };
        let mut next = 0;
        for (&o, f) in &d.frags {
            if o != next {
                return Reasm::Pending;
            }
            next = o + f.len();
        }
        if next != total || d.first_hdr.is_none() {
            return Reasm::Pending;
        }
        let payload: Vec<u8> = d.frags.values().flatten().copied().collect();
        let h = d.first_hdr.clone().unwrap();
        let out = ipv4_packet(
            h[9],
            Ipv4Addr::new(h[12], h[13], h[14], h[15]),
            Ipv4Addr::new(h[16], h[17], h[18], h[19]),
            u16_at(&h, 4),
            0,
            h[8],
            &h[20..],
            &payload,
        );
        self.drop_key(&key);
        Reasm::Complete(out)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;
    use crate::builders::ipv4_packet;

    #[test]
    fn fragments_start_on_eight_byte_boundaries_and_only_the_last_has_mf_clear() {
        let whole = ipv4_packet(
            17,
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::LOCALHOST,
            9,
            0,
            64,
            &[],
            &[7; 1000],
        );
        let frags = fragment_v4(&whole, 300);
        assert!(frags.len() > 1 && frags.iter().all(|f| f.len() <= 300));
        for (i, f) in frags.iter().enumerate() {
            let ip = Ipv4::parse(f).unwrap();
            assert_eq!(ip.frag_offset_bytes() % 8, 0);
            assert_eq!(ip.mf(), i + 1 < frags.len());
            assert!(ip.checksum_ok());
        }
    }

    #[test]
    fn the_table_never_holds_more_than_its_limit() {
        let mut re = Reassembler::new(2, 8);
        for id in 0..5 {
            let p = ipv4_packet(
                17,
                Ipv4Addr::LOCALHOST,
                Ipv4Addr::LOCALHOST,
                id,
                0x2000,
                64,
                &[],
                &[0; 8],
            );
            assert_eq!(re.add(&p), Reasm::Pending);
        }
        assert_eq!(
            (re.table.len(), re.evicted),
            (2, 3),
            "the oldest datagrams are evicted first"
        );
    }
}
