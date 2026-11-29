//! Zero-copy header views. Each header type is a thin view over `&[u8]`: `parse` checks the lengths ONCE (header
//! present, IHL or data offset sane, total length within the buffer), and the accessors then read fixed offsets
//! without copying. Anything inconsistent is a [`ParseError`]; nothing panics. Ethernet II with 802.1Q/QinQ tags,
//! ARP, IPv4 with options, IPv6 with its extension-header chain, TCP with its options, and UDP.

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::checksum::{fold, sum16};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Truncated(&'static str),
    Malformed(&'static str),
}
pub(crate) type R<T> = Result<T, ParseError>;

pub(crate) fn need(b: &[u8], n: usize, what: &'static str) -> R<()> {
    if b.len() < n {
        Err(ParseError::Truncated(what))
    } else {
        Ok(())
    }
}
pub(crate) fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

pub(crate) const ETH_IPV4: u16 = 0x0800;
pub(crate) const ETH_ARP: u16 = 0x0806;
pub(crate) const ETH_VLAN: u16 = 0x8100;
const ETH_QINQ: u16 = 0x88a8;
pub(crate) const ETH_IPV6: u16 = 0x86dd;

pub(crate) struct Eth<'a> {
    #[expect(
        dead_code,
        reason = "parsed for completeness; the dissector does not print it"
    )]
    dst: [u8; 6],
    #[expect(
        dead_code,
        reason = "parsed for completeness; the dissector does not print it"
    )]
    src: [u8; 6],
    pub(crate) vlans: Vec<u16>, // VLAN ids (12 bits), outermost first
    pub(crate) ethertype: u16,
    pub(crate) payload: &'a [u8],
}
impl<'a> Eth<'a> {
    pub(crate) fn parse(b: &'a [u8]) -> R<Eth<'a>> {
        need(b, 14, "ethernet header")?;
        let (dst, src) = (b[0..6].try_into().unwrap(), b[6..12].try_into().unwrap());
        let (mut et, mut pos, mut vlans) = (u16_at(b, 12), 14, Vec::new());
        while matches!(et, ETH_VLAN | ETH_QINQ | 0x9100) {
            need(&b[pos..], 4, "802.1Q tag")?;
            if vlans.len() == 2 {
                return Err(ParseError::Malformed("more than 2 vlan tags"));
            }
            vlans.push(u16_at(b, pos) & 0x0fff);
            et = u16_at(b, pos + 2);
            pos += 4;
        }
        Ok(Eth {
            dst,
            src,
            vlans,
            ethertype: et,
            payload: &b[pos..],
        })
    }
}

pub(crate) struct Arp {
    pub(crate) op: u16,
    #[expect(
        dead_code,
        reason = "parsed for completeness; the dissector does not print it"
    )]
    sha: [u8; 6],
    pub(crate) spa: Ipv4Addr,
    #[expect(
        dead_code,
        reason = "parsed for completeness; the dissector does not print it"
    )]
    tha: [u8; 6],
    pub(crate) tpa: Ipv4Addr,
}
impl Arp {
    pub(crate) fn parse(b: &[u8]) -> R<Arp> {
        need(b, 28, "arp")?;
        if u16_at(b, 0) != 1 || u16_at(b, 2) != ETH_IPV4 || b[4] != 6 || b[5] != 4 {
            return Err(ParseError::Malformed("arp: only Ethernet/IPv4 supported"));
        }
        Ok(Arp {
            op: u16_at(b, 6),
            sha: b[8..14].try_into().unwrap(),
            spa: Ipv4Addr::new(b[14], b[15], b[16], b[17]),
            tha: b[18..24].try_into().unwrap(),
            tpa: Ipv4Addr::new(b[24], b[25], b[26], b[27]),
        })
    }
}

pub(crate) struct Ipv4<'a> {
    pub(crate) hdr: &'a [u8],
    pub(crate) payload: &'a [u8],
}
impl<'a> Ipv4<'a> {
    pub(crate) fn parse(b: &'a [u8]) -> R<Ipv4<'a>> {
        need(b, 20, "ipv4 header")?;
        if b[0] >> 4 != 4 {
            return Err(ParseError::Malformed("not ipv4"));
        }
        let ihl = (b[0] & 15) as usize * 4;
        if ihl < 20 {
            return Err(ParseError::Malformed("ihl < 5"));
        }
        need(b, ihl, "ipv4 options")?;
        let total = u16_at(b, 2) as usize;
        if total < ihl {
            return Err(ParseError::Malformed("total length < header length"));
        }
        need(b, total, "ipv4 total length")?; // bytes beyond `total` are Ethernet padding: ignored
        Ok(Ipv4 {
            hdr: &b[..ihl],
            payload: &b[ihl..total],
        })
    }
    pub(crate) fn src(&self) -> Ipv4Addr {
        Ipv4Addr::new(self.hdr[12], self.hdr[13], self.hdr[14], self.hdr[15])
    }
    pub(crate) fn dst(&self) -> Ipv4Addr {
        Ipv4Addr::new(self.hdr[16], self.hdr[17], self.hdr[18], self.hdr[19])
    }
    pub(crate) fn proto(&self) -> u8 {
        self.hdr[9]
    }
    pub(crate) fn ttl(&self) -> u8 {
        self.hdr[8]
    }
    pub(crate) fn id(&self) -> u16 {
        u16_at(self.hdr, 4)
    }
    #[expect(
        dead_code,
        reason = "the dissector never asks; reassembly needs only MF"
    )]
    fn df(&self) -> bool {
        self.hdr[6] & 0x40 != 0
    }
    pub(crate) fn mf(&self) -> bool {
        self.hdr[6] & 0x20 != 0
    }
    pub(crate) fn frag_offset_bytes(&self) -> usize {
        (u16_at(self.hdr, 6) & 0x1fff) as usize * 8
    }
    pub(crate) fn is_fragment(&self) -> bool {
        self.mf() || self.frag_offset_bytes() != 0
    }
    pub(crate) fn options(&self) -> &[u8] {
        &self.hdr[20..]
    }
    pub(crate) fn checksum_ok(&self) -> bool {
        fold(sum16(self.hdr)) == 0xffff
    }
}

/// What the IPv6 extension-header walk found.
pub(crate) struct Ipv6Walk<'a> {
    pub(crate) upper_proto: u8,
    pub(crate) upper: &'a [u8],
    pub(crate) fragment: Option<(usize, bool, u32)>, // (offset bytes, more fragments, id)
    pub(crate) ext_headers: usize,
}
pub(crate) struct Ipv6<'a> {
    pub(crate) hdr: &'a [u8],
    payload: &'a [u8],
}
impl<'a> Ipv6<'a> {
    pub(crate) fn parse(b: &'a [u8]) -> R<Ipv6<'a>> {
        need(b, 40, "ipv6 header")?;
        if b[0] >> 4 != 6 {
            return Err(ParseError::Malformed("not ipv6"));
        }
        let plen = u16_at(b, 4) as usize;
        need(b, 40 + plen, "ipv6 payload length")?;
        Ok(Ipv6 {
            hdr: &b[..40],
            payload: &b[40..40 + plen],
        })
    }
    pub(crate) fn src(&self) -> Ipv6Addr {
        Ipv6Addr::from(<[u8; 16]>::try_from(&self.hdr[8..24]).unwrap())
    }
    pub(crate) fn dst(&self) -> Ipv6Addr {
        Ipv6Addr::from(<[u8; 16]>::try_from(&self.hdr[24..40]).unwrap())
    }
    /// Walk hop-by-hop (0), routing (43), fragment (44), AH (51) and destination options (60) headers.
    pub(crate) fn walk(&self) -> R<Ipv6Walk<'a>> {
        let (mut nh, mut p, mut fragment, mut n) = (self.hdr[6], self.payload, None, 0);
        loop {
            match nh {
                0 | 43 | 60 | 51 => {
                    need(p, 8, "ipv6 extension header")?;
                    let len = if nh == 51 {
                        (p[1] as usize + 2) * 4
                    } else {
                        (p[1] as usize + 1) * 8
                    };
                    need(p, len, "ipv6 extension header body")?;
                    nh = p[0];
                    p = &p[len..];
                }
                44 => {
                    need(p, 8, "ipv6 fragment header")?;
                    fragment = Some((
                        (u16_at(p, 2) >> 3) as usize * 8,
                        p[3] & 1 != 0,
                        u32_at(p, 4),
                    ));
                    nh = p[0];
                    p = &p[8..];
                }
                _ => break,
            }
            n += 1;
            if n > 8 {
                return Err(ParseError::Malformed("too many ipv6 extension headers"));
            }
        }
        Ok(Ipv6Walk {
            upper_proto: nh,
            upper: p,
            fragment,
            ext_headers: n,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TcpOpt {
    Eol,
    Nop,
    Mss(u16),
    WindowScale(u8),
    SackPermitted,
    Sack(Vec<(u32, u32)>),
    Timestamps(u32, u32),
    Unknown(u8),
}
pub(crate) const FIN: u8 = 1;
pub(crate) const SYN: u8 = 2;
pub(crate) const RST: u8 = 4;
pub(crate) const PSH: u8 = 8;
pub(crate) const ACK: u8 = 0x10;

pub(crate) struct Tcp<'a> {
    b: &'a [u8],
    off: usize,
}
impl<'a> Tcp<'a> {
    pub(crate) fn parse(b: &'a [u8]) -> R<Tcp<'a>> {
        need(b, 20, "tcp header")?;
        let off = (b[12] >> 4) as usize * 4;
        if off < 20 {
            return Err(ParseError::Malformed("tcp data offset < 5"));
        }
        need(b, off, "tcp options")?;
        Ok(Tcp { b, off })
    }
    pub(crate) fn sport(&self) -> u16 {
        u16_at(self.b, 0)
    }
    pub(crate) fn dport(&self) -> u16 {
        u16_at(self.b, 2)
    }
    pub(crate) fn seq(&self) -> u32 {
        u32_at(self.b, 4)
    }
    pub(crate) fn ack(&self) -> u32 {
        u32_at(self.b, 8)
    }
    pub(crate) fn flags(&self) -> u8 {
        self.b[13]
    }
    pub(crate) fn window(&self) -> u16 {
        u16_at(self.b, 14)
    }
    pub(crate) fn payload(&self) -> &'a [u8] {
        &self.b[self.off..]
    }
    pub(crate) fn options(&self) -> R<Vec<TcpOpt>> {
        let (mut o, mut out) = (&self.b[20..self.off], Vec::new());
        while let Some(&kind) = o.first() {
            match kind {
                0 => {
                    out.push(TcpOpt::Eol);
                    break;
                }
                1 => {
                    out.push(TcpOpt::Nop);
                    o = &o[1..];
                }
                _ => {
                    need(o, 2, "tcp option length")?;
                    let len = o[1] as usize;
                    if len < 2 || len > o.len() {
                        return Err(ParseError::Malformed("bad tcp option length"));
                    }
                    let body = &o[2..len];
                    out.push(match (kind, len) {
                        (2, 4) => TcpOpt::Mss(u16_at(body, 0)),
                        (3, 3) => TcpOpt::WindowScale(body[0]),
                        (4, 2) => TcpOpt::SackPermitted,
                        (5, l) if (l - 2) % 8 == 0 => TcpOpt::Sack(
                            body.as_chunks::<8>()
                                .0
                                .iter()
                                .map(|c| (u32_at(c, 0), u32_at(c, 4)))
                                .collect(),
                        ),
                        (8, 10) => TcpOpt::Timestamps(u32_at(body, 0), u32_at(body, 4)),
                        _ => TcpOpt::Unknown(kind),
                    });
                    o = &o[len..];
                }
            }
        }
        Ok(out)
    }
}

pub(crate) struct Udp<'a> {
    pub(crate) b: &'a [u8],
}
impl<'a> Udp<'a> {
    pub(crate) fn parse(b: &'a [u8]) -> R<Udp<'a>> {
        need(b, 8, "udp header")?;
        let len = u16_at(b, 4) as usize;
        if len < 8 {
            return Err(ParseError::Malformed("udp length < 8"));
        }
        need(b, len, "udp length")?;
        Ok(Udp { b: &b[..len] })
    }
    pub(crate) fn sport(&self) -> u16 {
        u16_at(self.b, 0)
    }
    pub(crate) fn dport(&self) -> u16 {
        u16_at(self.b, 2)
    }
    pub(crate) fn payload(&self) -> &'a [u8] {
        &self.b[8..]
    }
    pub(crate) fn checksum_field(&self) -> u16 {
        u16_at(self.b, 6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_input_is_truncated_not_a_panic() {
        assert!(matches!(
            Eth::parse(&[0; 13]),
            Err(ParseError::Truncated(_))
        ));
        assert!(matches!(
            Ipv4::parse(&[0x45; 19]),
            Err(ParseError::Truncated(_))
        ));
    }

    #[test]
    fn an_ipv4_header_length_below_five_words_is_malformed() {
        let mut h = [0u8; 20];
        h[0] = 0x44;
        assert_eq!(
            Ipv4::parse(&h).err(),
            Some(ParseError::Malformed("ihl < 5"))
        );
    }

    #[test]
    fn a_vlan_tag_is_peeled_off_before_the_ethertype() {
        let mut f = vec![0u8; 12];
        f.extend([0x81, 0x00, 0x00, 0x64, 0x08, 0x00, 0xaa]);
        let e = Eth::parse(&f).unwrap();
        assert_eq!(
            (e.vlans, e.ethertype, e.payload),
            (vec![100], ETH_IPV4, &[0xaa][..])
        );
    }
}
