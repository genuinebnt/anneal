//! The flow table: packets grouped by a canonical 5-tuple, so both directions of a connection share one entry, with
//! a simplified TCP state machine (SYN -> SYN/ACK -> ACK -> FINs -> closed, RST). No sequence checks, no timers.

use std::collections::HashMap;
use std::net::IpAddr;

use crate::dissect::{IpInfo, L4};
use crate::headers::{ACK, FIN, RST, SYN};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TcpState {
    SynSent,
    SynRecv,
    Established,
    Closing,
    Closed,
    Reset,
}
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct FlowKey {
    pub(crate) a: (IpAddr, u16),
    pub(crate) b: (IpAddr, u16),
    pub(crate) proto: u8,
}
pub(crate) struct Flow {
    initiator: (IpAddr, u16),
    pub(crate) state: Option<TcpState>, // None for UDP
    pub(crate) packets: [u64; 2],       // [initiator -> responder, responder -> initiator]
    pub(crate) bytes: [u64; 2],
    fins: [bool; 2],
}
pub(crate) struct FlowTable {
    pub(crate) flows: HashMap<FlowKey, Flow>,
    max: usize,
    refused: usize,
}
impl FlowTable {
    pub(crate) fn new(max: usize) -> Self {
        FlowTable {
            flows: HashMap::new(),
            max,
            refused: 0,
        }
    }
    pub(crate) fn update(&mut self, i: &IpInfo) {
        let (sp, dp, flags, plen) = match &i.l4 {
            L4::Tcp {
                sport,
                dport,
                flags,
                payload_len,
                ..
            } => (*sport, *dport, Some(*flags), *payload_len),
            L4::Udp {
                sport,
                dport,
                payload_len,
                ..
            } => (*sport, *dport, None, *payload_len),
            _ => return,
        };
        let (s, d) = ((i.src, sp), (i.dst, dp));
        let key = if s <= d {
            FlowKey {
                a: s,
                b: d,
                proto: i.proto,
            }
        } else {
            FlowKey {
                a: d,
                b: s,
                proto: i.proto,
            }
        };
        if !self.flows.contains_key(&key) && self.flows.len() >= self.max {
            self.refused += 1;
            return;
        }
        let f = self.flows.entry(key).or_insert_with(|| Flow {
            initiator: s,
            state: flags.map(|_| TcpState::SynSent),
            packets: [0; 2],
            bytes: [0; 2],
            fins: [false; 2],
        });
        let dir = if s == f.initiator { 0 } else { 1 };
        f.packets[dir] += 1;
        f.bytes[dir] += plen as u64;
        let Some(fl) = flags else { return };
        let st = f.state.unwrap();
        let (syn, ack, fin, rst) = (fl & SYN != 0, fl & ACK != 0, fl & FIN != 0, fl & RST != 0);
        if fin {
            f.fins[dir] = true;
        }
        f.state = Some(match st {
            _ if rst => TcpState::Reset,
            TcpState::SynSent if syn && ack && dir == 1 => TcpState::SynRecv,
            TcpState::SynSent if !syn && ack && f.packets[0] == 1 && f.packets[1] == 0 => {
                TcpState::Established
            } // picked up midstream
            TcpState::SynRecv if ack && !syn && dir == 0 => TcpState::Established,
            TcpState::Established if fin => TcpState::Closing,
            TcpState::Closing if f.fins == [true, true] && ack && !fin => TcpState::Closed,
            other => other,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::tcp4;
    use crate::dissect::{Kind, dissect};
    use crate::headers::{ACK, SYN};

    fn ip(frame: &[u8]) -> IpInfo {
        match dissect(frame).unwrap().kind {
            Kind::Ip(i) => i,
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn both_directions_share_one_flow_and_the_handshake_moves_the_state() {
        let mut t = FlowTable::new(10);
        t.update(&ip(&tcp4(5, 80, true, 1, 0, SYN, &[], &[], 1)));
        t.update(&ip(&tcp4(5, 80, false, 9, 2, SYN | ACK, &[], &[], 1)));
        t.update(&ip(&tcp4(5, 80, true, 2, 10, ACK, &[], b"hi", 2)));
        assert_eq!(t.flows.len(), 1);
        let f = t.flows.values().next().unwrap();
        assert_eq!((f.packets, f.bytes), ([2, 1], [2, 0]));
        assert_eq!(f.state, Some(TcpState::Established));
    }
}
