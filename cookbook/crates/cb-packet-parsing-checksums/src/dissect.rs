//! The dissector: one frame in, a [`Pkt`] out, walking Ethernet, then IP, then the transport layer, and checking
//! every checksum on the way. `describe` prints a packet the way tcpdump does.

use std::net::{IpAddr, Ipv4Addr};

use crate::checksum::{fold, l4_verify, sum16};
use crate::headers::{
    ACK, Arp, ETH_ARP, ETH_IPV4, ETH_IPV6, Eth, FIN, Ipv4, Ipv6, PSH, R, RST, SYN, Tcp, TcpOpt,
    Udp, need, u16_at,
};

#[derive(Debug, Clone, PartialEq)]
pub enum L4 {
    Tcp {
        sport: u16,
        dport: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        win: u16,
        opts: Vec<TcpOpt>,
        payload_len: usize,
        csum_ok: bool,
    },
    Udp {
        sport: u16,
        dport: u16,
        payload_len: usize,
        csum_ok: bool,
    },
    Echo {
        reply: bool,
        id: u16,
        seq: u16,
        csum_ok: bool,
    },
    Icmp {
        ty: u8,
        code: u8,
    },
    Fragment,
    Other,
}
#[derive(Debug, Clone, PartialEq)]
pub struct IpInfo {
    pub src: IpAddr,
    pub dst: IpAddr,
    pub proto: u8,
    pub ttl: u8,
    pub id: u32,
    pub frag: Option<(usize, bool)>, // (offset bytes, more fragments)
    pub hdr_csum_ok: Option<bool>,   // IPv4 only
    pub l4: L4,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Arp {
        op: u16,
        spa: Ipv4Addr,
        tpa: Ipv4Addr,
    },
    Ip(IpInfo),
    Other(u16),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Pkt {
    /// VLAN ids, outermost first.
    pub vlans: Vec<u16>,
    pub kind: Kind,
}

fn dissect_l4(src: IpAddr, dst: IpAddr, proto: u8, b: &[u8]) -> R<L4> {
    Ok(match proto {
        6 => {
            let t = Tcp::parse(b)?;
            L4::Tcp {
                sport: t.sport(),
                dport: t.dport(),
                seq: t.seq(),
                ack: t.ack(),
                flags: t.flags(),
                win: t.window(),
                opts: t.options()?,
                payload_len: t.payload().len(),
                csum_ok: l4_verify(&src, &dst, 6, b),
            }
        }
        17 => {
            let u = Udp::parse(b)?;
            let ok = (src.is_ipv4() && u.checksum_field() == 0) || l4_verify(&src, &dst, 17, u.b);
            L4::Udp {
                sport: u.sport(),
                dport: u.dport(),
                payload_len: u.payload().len(),
                csum_ok: ok,
            }
        }
        1 | 58 => {
            need(b, 8, "icmp header")?;
            let (ty, code) = (b[0], b[1]);
            let ok = if proto == 1 {
                fold(sum16(b)) == 0xffff
            } else {
                l4_verify(&src, &dst, 58, b)
            };
            match (proto, ty) {
                (1, 0 | 8) | (58, 128 | 129) => L4::Echo {
                    reply: matches!(ty, 0 | 129),
                    id: u16_at(b, 4),
                    seq: u16_at(b, 6),
                    csum_ok: ok,
                },
                _ => L4::Icmp { ty, code },
            }
        }
        _ => L4::Other,
    })
}

pub fn dissect(frame: &[u8]) -> R<Pkt> {
    let eth = Eth::parse(frame)?;
    let kind = match eth.ethertype {
        ETH_ARP => {
            let a = Arp::parse(eth.payload)?;
            Kind::Arp {
                op: a.op,
                spa: a.spa,
                tpa: a.tpa,
            }
        }
        ETH_IPV4 => {
            let ip = Ipv4::parse(eth.payload)?;
            let (src, dst) = (IpAddr::V4(ip.src()), IpAddr::V4(ip.dst()));
            let l4 = if ip.is_fragment() {
                L4::Fragment
            } else {
                dissect_l4(src, dst, ip.proto(), ip.payload)?
            };
            Kind::Ip(IpInfo {
                src,
                dst,
                proto: ip.proto(),
                ttl: ip.ttl(),
                id: ip.id() as u32,
                frag: ip.is_fragment().then(|| (ip.frag_offset_bytes(), ip.mf())),
                hdr_csum_ok: Some(ip.checksum_ok()),
                l4,
            })
        }
        ETH_IPV6 => {
            let ip = Ipv6::parse(eth.payload)?;
            let w = ip.walk()?;
            let (src, dst) = (IpAddr::V6(ip.src()), IpAddr::V6(ip.dst()));
            let frag = w.fragment.filter(|f| f.0 != 0 || f.1);
            let l4 = if frag.is_some() {
                L4::Fragment
            } else {
                dissect_l4(src, dst, w.upper_proto, w.upper)?
            };
            Kind::Ip(IpInfo {
                src,
                dst,
                proto: w.upper_proto,
                ttl: ip.hdr[7],
                id: w.fragment.map_or(0, |f| f.2),
                frag: frag.map(|f| (f.0, f.1)),
                hdr_csum_ok: None,
                l4,
            })
        }
        other => Kind::Other(other),
    };
    Ok(Pkt {
        vlans: eth.vlans,
        kind,
    })
}

fn flags_str(f: u8) -> String {
    let mut s = String::new();
    for (bit, c) in [(SYN, 'S'), (FIN, 'F'), (RST, 'R'), (PSH, 'P')] {
        if f & bit != 0 {
            s.push(c);
        }
    }
    if f & ACK != 0 {
        s.push('.');
    }
    if s.is_empty() { "none".into() } else { s }
}

/// A tcpdump-like one-line description.
pub fn describe(p: &Pkt) -> String {
    let vlan = p
        .vlans
        .first()
        .map_or(String::new(), |v| format!("vlan {v}, "));
    match &p.kind {
        Kind::Arp { op: 1, spa, tpa } => format!("{vlan}ARP, Request who-has {tpa} tell {spa}"),
        Kind::Arp { op, spa, tpa } => format!("{vlan}ARP, op {op} {spa} -> {tpa}"),
        Kind::Other(t) => format!("{vlan}ethertype 0x{t:04x}"),
        Kind::Ip(i) => {
            let v = if i.src.is_ipv4() { "IP" } else { "IP6" };
            let (sp, dp) = match &i.l4 {
                L4::Tcp { sport, dport, .. } | L4::Udp { sport, dport, .. } => {
                    (format!(".{sport}"), format!(".{dport}"))
                }
                _ => (String::new(), String::new()),
            };
            let head = format!("{vlan}{v} {}{sp} > {}{dp}:", i.src, i.dst);
            match &i.l4 {
                L4::Tcp {
                    flags,
                    seq,
                    ack,
                    win,
                    opts,
                    payload_len,
                    csum_ok,
                    ..
                } => {
                    let o: Vec<String> = opts
                        .iter()
                        .filter(|o| **o != TcpOpt::Nop)
                        .map(|o| match o {
                            TcpOpt::Mss(m) => format!("mss {m}"),
                            TcpOpt::WindowScale(s) => format!("wscale {s}"),
                            TcpOpt::SackPermitted => "sackOK".into(),
                            TcpOpt::Timestamps(a, b) => format!("TS val {a} ecr {b}"),
                            TcpOpt::Sack(b) => format!(
                                "sack {}",
                                b.iter()
                                    .map(|(l, r)| format!("{l}:{r}"))
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            ),
                            other => format!("{other:?}"),
                        })
                        .collect();
                    let o = if o.is_empty() {
                        String::new()
                    } else {
                        format!(", options [{}]", o.join(","))
                    };
                    format!(
                        "{head} Flags [{}], seq {seq}, ack {ack}, win {win}{o}, length {payload_len}{}",
                        flags_str(*flags),
                        if *csum_ok { "" } else { " (bad cksum!)" }
                    )
                }
                L4::Udp {
                    payload_len,
                    csum_ok,
                    ..
                } => format!(
                    "{head} UDP, length {payload_len}{}",
                    if *csum_ok { "" } else { " (bad cksum!)" }
                ),
                L4::Echo {
                    reply,
                    id,
                    seq,
                    csum_ok,
                } => format!(
                    "{head} ICMP echo {}, id {id}, seq {seq}{}",
                    if *reply { "reply" } else { "request" },
                    if *csum_ok { "" } else { " (bad cksum!)" }
                ),
                L4::Icmp { ty, code } => format!("{head} ICMP type {ty} code {code}"),
                L4::Fragment => {
                    let (off, mf) = i.frag.unwrap();
                    format!(
                        "{head} frag (id {}, off {off}{})",
                        i.id,
                        if mf { ", MF" } else { "" }
                    )
                }
                L4::Other => format!("{head} proto {}", i.proto),
            }
        }
    }
}
