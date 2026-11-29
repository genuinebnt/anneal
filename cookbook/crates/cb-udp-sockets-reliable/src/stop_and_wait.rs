//! Stop-and-wait: one packet in flight. Throughput is one packet per round trip, however fast the link.

use crate::channel::Pkt;
use crate::protocol::{Sender, TxStats, payload_of};
use crate::rto::{Rto, new_rto};

pub struct StopAndWait {
    n: u32,
    cur: u32,
    in_flight: bool,
    retx: bool,
    sent_at: u64,
    deadline: u64,
    rto: Rto,
    st: TxStats,
}

impl StopAndWait {
    pub fn new(n: u32) -> Self {
        StopAndWait {
            n,
            cur: 0,
            in_flight: false,
            retx: false,
            sent_at: 0,
            deadline: 0,
            rto: new_rto(),
            st: TxStats::default(),
        }
    }
}

impl Sender for StopAndWait {
    fn on_ack(&mut self, now: u64, cum: u32, _sel: Option<u32>) {
        if self.in_flight && cum > self.cur {
            if !self.retx {
                self.rto.sample((now - self.sent_at) as f64);
            }
            self.cur += 1;
            self.in_flight = false;
        }
    }
    fn on_tick(&mut self, now: u64, out: &mut Vec<Pkt>) {
        if self.cur >= self.n {
            return;
        }
        if !self.in_flight {
            out.push(Pkt::Data {
                seq: self.cur,
                payload: payload_of(self.cur),
            });
            self.st.data_tx += 1;
            self.in_flight = true;
            self.retx = false;
            self.sent_at = now;
            self.deadline = now + self.rto.current();
        } else if now >= self.deadline {
            self.rto.on_timeout();
            out.push(Pkt::Data {
                seq: self.cur,
                payload: payload_of(self.cur),
            });
            self.st.data_tx += 1;
            self.st.retx += 1;
            self.retx = true;
            self.deadline = now + self.rto.current();
        }
    }
    fn done(&self) -> bool {
        self.cur >= self.n
    }
    fn stats(&self) -> TxStats {
        self.st
    }
    fn rto(&self) -> &Rto {
        &self.rto
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_packet_in_flight_until_it_is_acked() {
        let (mut s, mut out) = (StopAndWait::new(2), Vec::new());
        s.on_tick(0, &mut out);
        s.on_tick(1, &mut out);
        assert_eq!(
            out,
            [Pkt::Data {
                seq: 0,
                payload: payload_of(0)
            }]
        );
        s.on_ack(40, 1, None);
        s.on_tick(41, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(s.rto().srtt, Some(40.0));
    }

    #[test]
    fn a_timeout_resends_and_karn_skips_the_sample() {
        let (mut s, mut out) = (StopAndWait::new(1), Vec::new());
        s.on_tick(0, &mut out);
        s.on_tick(200, &mut out); // the initial RTO is 200 ms
        assert_eq!((out.len(), s.stats().retx), (2, 1));
        s.on_ack(250, 1, None);
        assert!(s.done());
        assert_eq!(s.rto().srtt, None, "no sample from a retransmitted packet");
    }
}
