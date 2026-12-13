//! Selective Repeat: a window of N, an ack per packet, a timer per packet, and only what is missing is sent again.

use crate::channel::Pkt;
use crate::protocol::{Sender, TxStats, payload_of};
use crate::rto::{Rto, new_rto};

pub(crate) struct SelectiveRepeat {
    n: u32,
    win: u32,
    base: u32,
    next: u32,
    sent_at: Vec<u64>,
    attempts: Vec<u32>, // 0 = never retransmitted
    acked: Vec<bool>,
    deadline: Vec<u64>,
    rto: Rto,
    st: TxStats,
}

impl SelectiveRepeat {
    pub(crate) fn new(n: u32, win: u32) -> Self {
        let z = n as usize;
        SelectiveRepeat {
            n,
            win,
            base: 0,
            next: 0,
            sent_at: vec![0; z],
            attempts: vec![0; z],
            acked: vec![false; z],
            deadline: vec![0; z],
            rto: new_rto(),
            st: TxStats::default(),
        }
    }
    fn slide(&mut self) {
        while self.base < self.next && self.acked[self.base as usize] {
            self.base += 1;
        }
    }
}

impl Sender for SelectiveRepeat {
    fn on_ack(&mut self, now: u64, cum: u32, sel: Option<u32>) {
        if let Some(s) = sel
            && s >= self.base
            && s < self.next
            && !self.acked[s as usize]
        {
            self.acked[s as usize] = true;
            if self.attempts[s as usize] == 0 {
                self.rto.sample((now - self.sent_at[s as usize]) as f64);
            }
        }
        // The cumulative field repairs lost selective acks: everything below `cum` is known delivered.
        for s in self.base..cum.min(self.next) {
            self.acked[s as usize] = true;
        }
        self.slide();
    }
    fn on_tick(&mut self, now: u64, out: &mut Vec<Pkt>) {
        for s in self.base..self.next {
            let i = s as usize;
            if !self.acked[i] && now >= self.deadline[i] {
                self.attempts[i] += 1;
                out.push(Pkt::Data {
                    seq: s,
                    payload: payload_of(s),
                });
                self.st.data_tx += 1;
                self.st.retx += 1;
                self.deadline[i] = now + self.rto.for_attempt(self.attempts[i]);
            }
        }
        while self.next < self.n && self.next < self.base + self.win {
            let i = self.next as usize;
            out.push(Pkt::Data {
                seq: self.next,
                payload: payload_of(self.next),
            });
            self.st.data_tx += 1;
            self.sent_at[i] = now;
            self.deadline[i] = now + self.rto.for_attempt(0);
            self.next += 1;
        }
    }
    fn done(&self) -> bool {
        self.base >= self.n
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
    fn only_the_unacked_packet_is_resent() {
        let (mut s, mut out) = (SelectiveRepeat::new(4, 4), Vec::new());
        s.on_tick(0, &mut out);
        for seq in [0, 2, 3] {
            s.on_ack(40, 1, Some(seq)); // packet 1 is lost, so the cumulative field stays at 1
        }
        out.clear();
        s.on_tick(10_000, &mut out);
        assert_eq!(
            out,
            [Pkt::Data {
                seq: 1,
                payload: payload_of(1)
            }]
        );
        s.on_ack(10_040, 4, Some(1));
        assert!(s.done());
    }
}
