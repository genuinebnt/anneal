//! Go-Back-N: a window of N, cumulative acks, and on timeout the whole outstanding window is sent again.

use crate::channel::Pkt;
use crate::protocol::{Sender, TxStats, payload_of};
use crate::rto::{Rto, new_rto};

pub struct GoBackN {
    n: u32,
    win: u32,
    base: u32,
    next: u32,
    sent_at: Vec<u64>,
    retx: Vec<bool>,
    deadline: Option<u64>,
    rto: Rto,
    st: TxStats,
}

impl GoBackN {
    pub fn new(n: u32, win: u32) -> Self {
        GoBackN {
            n,
            win,
            base: 0,
            next: 0,
            sent_at: vec![0; n as usize],
            retx: vec![false; n as usize],
            deadline: None,
            rto: new_rto(),
            st: TxStats::default(),
        }
    }
}

impl Sender for GoBackN {
    fn on_ack(&mut self, now: u64, cum: u32, _sel: Option<u32>) {
        if cum > self.base && cum <= self.next {
            let top = (cum - 1) as usize;
            if !self.retx[top] {
                self.rto.sample((now - self.sent_at[top]) as f64);
            }
            self.rto.backoff = 0; // forward progress: new data was acked, so clear the backoff (as Linux does)
            self.base = cum;
            self.deadline = if self.base < self.next {
                Some(now + self.rto.current())
            } else {
                None
            };
        }
    }
    fn on_tick(&mut self, now: u64, out: &mut Vec<Pkt>) {
        if let Some(d) = self.deadline
            && now >= d
        {
            // Timeout: go back and resend EVERYTHING outstanding.
            self.rto.on_timeout();
            for s in self.base..self.next {
                out.push(Pkt::Data {
                    seq: s,
                    payload: payload_of(s),
                });
                self.st.data_tx += 1;
                self.st.retx += 1;
                self.retx[s as usize] = true;
                self.sent_at[s as usize] = now;
            }
            self.deadline = Some(now + self.rto.current());
        }
        while self.next < self.n && self.next < self.base + self.win {
            let s = self.next;
            out.push(Pkt::Data {
                seq: s,
                payload: payload_of(s),
            });
            self.st.data_tx += 1;
            self.sent_at[s as usize] = now;
            if self.deadline.is_none() {
                self.deadline = Some(now + self.rto.current());
            }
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
    fn a_timeout_resends_the_whole_outstanding_window() {
        let (mut g, mut out) = (GoBackN::new(10, 4), Vec::new());
        g.on_tick(0, &mut out);
        assert_eq!(out.len(), 4, "the window fills at once");
        g.on_ack(40, 2, None);
        g.on_tick(41, &mut out);
        assert_eq!(out.len(), 6, "two acked, two more sent");
        out.clear();
        g.on_tick(10_000, &mut out);
        let seqs: Vec<u32> = out
            .iter()
            .map(|p| match p {
                Pkt::Data { seq, .. } => *seq,
                _ => 99,
            })
            .collect();
        assert_eq!(seqs, [2, 3, 4, 5]);
    }
}
