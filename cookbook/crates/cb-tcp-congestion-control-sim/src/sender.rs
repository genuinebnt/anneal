//! The sender's side of loss recovery: what may be sent now (the pipe and the next hole), the retransmission timeout,
//! and every ack: SACK blocks, RTT samples (Karn), duplicate acks, fast retransmit and NewReno partial acks.

use crate::BASE_RTT;
use crate::flow::{Algo, Flow};
use crate::growth::BETA_CUBIC;
use crate::sim::{Ev, Sim};

impl Sim {
    /// Packets in the network ("pipe") and, with SACK in recovery, the lowest hole that deserves a retransmission
    /// (RFC 6675 style: an unsacked packet with >= 3 sacked packets above it is deemed lost).
    fn pipe_and_hole(fl: &Flow, now: u64) -> (f64, Option<u64>) {
        if !(fl.sack && fl.in_rec) {
            return ((fl.nxt - fl.una) as f64 - fl.dups as f64, None);
        }
        let (mut pipe, mut above, mut hole) = (0.0, 0, None);
        for q in (fl.una..fl.nxt).rev() {
            if fl.sacked.contains(&q) {
                above += 1;
            } else if above >= 3 {
                // A retransmission that has been outstanding for over 2 RTTs is presumed lost again (as RACK does).
                let fresh = fl
                    .tx
                    .get(&q)
                    .is_some_and(|i| ((now - i.t) as f64) < 2.0 * fl.srtt.max(BASE_RTT));
                if fl.rexmit.contains(&q) && fresh {
                    pipe += 1.0;
                } else {
                    hole = Some(q);
                }
            } else {
                pipe += 1.0;
            }
        }
        (pipe, hole)
    }

    pub(crate) fn try_send(&mut self, f: usize) {
        loop {
            let now = self.now;
            let fl = &self.flows[f];
            let (pipe, hole) = Self::pipe_and_hole(fl, now);
            if pipe >= fl.cwnd_eff().min(fl.rwnd) {
                break;
            }
            if fl.algo == Algo::Bbr && now < fl.next_send {
                if !fl.pace_pending {
                    let t = fl.next_send;
                    self.flows[f].pace_pending = true;
                    self.at(t, Ev::Pace(f));
                }
                break;
            }
            if let Some(h) = hole {
                self.flows[f].rexmit.insert(h);
                self.send_packet(f, h, true);
            } else {
                let seq = fl.nxt;
                self.flows[f].nxt += 1;
                let again = seq < self.flows[f].high;
                self.flows[f].high = self.flows[f].high.max(seq + 1);
                self.send_packet(f, seq, again);
            }
            let fl = &mut self.flows[f];
            if fl.algo == Algo::Bbr {
                let rate = (fl.bbr.pacing_gain * fl.bbr.btlbw).max(1e-9);
                fl.next_send = now + (1.0 / rate) as u64;
            }
        }
        let now = self.now;
        let fl = &mut self.flows[f];
        if fl.trace.last().is_none_or(|&(t, _)| now >= t + 20_000) {
            let w = fl.cwnd_eff();
            fl.trace.push((now, w));
        }
    }

    pub(crate) fn on_timeout(&mut self, f: usize) {
        let now = self.now;
        let fl = &mut self.flows[f];
        if fl.una >= fl.nxt {
            fl.timer_armed = false;
            return;
        }
        fl.timeouts += 1;
        let flight = (fl.nxt - fl.una) as f64;
        match fl.algo {
            Algo::Cubic => {
                fl.w_max = fl.cwnd;
                fl.ssthresh = (fl.cwnd * BETA_CUBIC).max(2.0);
                fl.epoch = None;
            }
            Algo::Bbr => {}
            _ => fl.ssthresh = (flight / 2.0).max(2.0),
        }
        fl.loss_events.push((now, fl.cwnd, fl.ssthresh));
        fl.cwnd = 1.0;
        fl.backoff += 1;
        fl.dups = 0;
        fl.in_rec = false;
        fl.recover = fl.nxt;
        let seq = fl.una;
        if fl.sack {
            // SACK stacks keep the scoreboard: only unsacked holes are resent, not the whole window.
            fl.rexmit.clear();
            fl.rexmit.insert(seq);
            fl.in_rec = true;
            fl.recover = fl.nxt;
        } else {
            fl.nxt = fl.una + 1; // no SACK: go back and resend from the first unacked packet, slow-starting
        }
        self.send_packet(f, seq, true);
        self.arm_timer(f);
        self.try_send(f);
    }

    pub(crate) fn on_ack(&mut self, f: usize, cum: u64, blocks: [(u64, u64); 3]) {
        let now = self.now;
        let fl = &mut self.flows[f];
        if fl.sack {
            for &(s, e) in blocks.iter().filter(|b| b.1 > b.0) {
                for q in s.max(fl.una)..e {
                    if fl.sacked.insert(q) {
                        fl.acked_total += 1; // delivery is counted when a packet is SACKed, not when the hole below fills
                    }
                }
            }
        }
        if cum > fl.nxt {
            fl.nxt = cum;
        }
        if cum > fl.una {
            let acked = cum - fl.una;
            // The RTT sample comes from the FIRST newly acked packet: a cumulative ack that jumps over data that sat
            // in the receiver's out-of-order buffer would otherwise report the hole's repair time as RTT.
            let info = fl.tx.get(&fl.una).copied();
            fl.tx.retain(|&s, _| s >= cum);
            fl.una = cum;
            let before = fl.sacked.len();
            fl.sacked.retain(|&q| q >= cum);
            let already = (before - fl.sacked.len()) as u64; // these were counted when SACKed
            fl.rexmit.retain(|&q| q >= cum);
            fl.acked_total += acked - already;
            fl.last_deliv_t = now;
            fl.backoff = 0;
            if let Some(i) = info.filter(|i| !i.retx) {
                // Karn: only never-retransmitted packets give RTT samples. RFC 6298 estimator.
                let r = (now - i.t) as f64;
                fl.rtt_sum += r;
                fl.rtt_n += 1;
                if fl.srtt == 0.0 {
                    fl.srtt = r;
                    fl.rttvar = r / 2.0;
                } else {
                    fl.rttvar = 0.75 * fl.rttvar + 0.25 * (fl.srtt - r).abs();
                    fl.srtt = 0.875 * fl.srtt + 0.125 * r;
                }
                fl.rto_base = ((fl.srtt + 4.0 * fl.rttvar) as u64).clamp(200_000, 60_000_000);
            }
            if let (Algo::Bbr, Some(i)) = (fl.algo, info) {
                // Delivery-rate samples may use retransmitted packets (their record is rewritten on each send);
                // min RTT may not (Karn).
                let valid_rtt = (!i.retx).then(|| (now - i.t) as f64);
                fl.bbr.on_ack(
                    now,
                    valid_rtt,
                    (fl.nxt - fl.una) as f64,
                    fl.acked_total,
                    i.deliv,
                    i.deliv_t,
                );
            }
            if fl.in_rec {
                if fl.algo != Algo::Reno && cum < fl.recover {
                    // NewReno partial ack: another hole; resend it, stay in recovery.
                    fl.dups = fl.dups.saturating_sub((acked - 1) as u32);
                    if !fl.sack {
                        let seq = fl.una;
                        self.send_packet(f, seq, true);
                    }
                } else {
                    fl.in_rec = false;
                    fl.rexmit.clear();
                    fl.dups = 0;
                    if fl.algo != Algo::Bbr {
                        fl.cwnd = fl.ssthresh;
                    }
                }
            } else {
                fl.dups = 0;
                Self::grow(fl, now, acked);
            }
            let fl = &mut self.flows[f];
            if fl.una < fl.nxt {
                self.arm_timer(f);
            } else {
                fl.timer_armed = false;
                fl.rto_gen += 1;
            }
        } else if cum == fl.una && fl.nxt > fl.una {
            fl.dups += 1;
            if fl.dups >= 3 && !fl.in_rec && (fl.algo == Algo::Reno || fl.una >= fl.recover) {
                let flight = (fl.nxt - fl.una) as f64;
                let before = fl.cwnd_eff();
                match fl.algo {
                    Algo::Cubic => {
                        fl.w_max = fl.cwnd;
                        fl.ssthresh = (fl.cwnd * BETA_CUBIC).max(2.0);
                        fl.epoch = None;
                    }
                    Algo::Bbr => {}
                    _ => fl.ssthresh = (flight / 2.0).max(2.0),
                }
                fl.loss_events.push((
                    now,
                    before,
                    if fl.algo == Algo::Bbr {
                        before
                    } else {
                        fl.ssthresh
                    },
                ));
                if fl.algo != Algo::Bbr {
                    fl.cwnd = fl.ssthresh;
                }
                fl.in_rec = true;
                fl.recover = fl.nxt;
                if !fl.sack {
                    let seq = fl.una;
                    self.send_packet(f, seq, true);
                }
            }
        }
        self.try_send(f);
    }
}
