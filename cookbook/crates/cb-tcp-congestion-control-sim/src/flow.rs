//! One TCP connection's state: the algorithm it runs, the sender's window and timers, the receiver's reassembly, the
//! SACK scoreboard, the CUBIC and BBR state, and the counters the report reads.

use std::collections::{BTreeMap, BTreeSet};

use crate::bbr::Bbr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Algo {
    Reno,
    NewReno,
    Cubic,
    Bbr,
}

impl Algo {
    pub fn name(self) -> &'static str {
        match self {
            Algo::Reno => "Reno",
            Algo::NewReno => "NewReno",
            Algo::Cubic => "CUBIC",
            Algo::Bbr => "BBR",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TxInfo {
    pub(crate) t: u64,
    pub(crate) retx: bool,
    pub(crate) deliv: u64,   // BBR: packets acked when this one was sent
    pub(crate) deliv_t: u64, // BBR: time of the latest delivery when this one was sent
}

pub(crate) struct Flow {
    pub(crate) algo: Algo,
    pub(crate) start: u64,
    pub(crate) rwnd: f64,
    // sender
    pub(crate) una: u64,
    pub(crate) nxt: u64,
    pub(crate) high: u64, // highest sequence ever sent + 1 (below it a send is a retransmission)
    pub(crate) cwnd: f64,
    pub(crate) ssthresh: f64,
    pub(crate) dups: u32,
    pub(crate) in_rec: bool,
    pub(crate) recover: u64,
    pub(crate) srtt: f64,
    pub(crate) rttvar: f64,
    pub(crate) rto_base: u64,
    pub(crate) backoff: u32,
    pub(crate) rto_gen: u64,
    pub(crate) timer_armed: bool,
    pub(crate) tx: BTreeMap<u64, TxInfo>,
    pub(crate) next_send: u64,
    pub(crate) pace_pending: bool,
    // receiver
    pub(crate) rcv_next: u64,
    pub(crate) ooo: BTreeSet<u64>,
    // SACK scoreboard (every algorithm except classic Reno, like modern stacks; Reno shows the no-SACK crawl)
    pub(crate) sack: bool,
    pub(crate) sacked: BTreeSet<u64>,
    pub(crate) rexmit: BTreeSet<u64>,
    // cubic
    pub(crate) w_max: f64,
    pub(crate) epoch: Option<u64>,
    pub(crate) k: f64,
    // bbr / delivery accounting
    pub(crate) bbr: Bbr,
    pub(crate) acked_total: u64,
    pub(crate) last_deliv_t: u64,
    // stats
    pub(crate) mark: u64,
    pub(crate) rtt_sum: f64,
    pub(crate) rtt_n: u64,
    pub(crate) retx: u64,
    pub(crate) timeouts: u64,
    pub(crate) drops: u64,
    pub(crate) sent: u64,
    pub(crate) loss_events: Vec<(u64, f64, f64)>, // (time, cwnd before, ssthresh after)
    pub(crate) trace: Vec<(u64, f64)>,
}

impl Flow {
    pub(crate) fn new(algo: Algo, start: u64, rwnd: f64) -> Self {
        Flow {
            algo,
            start,
            rwnd,
            una: 0,
            nxt: 0,
            high: 0,
            cwnd: 2.0,
            ssthresh: f64::INFINITY,
            dups: 0,
            in_rec: false,
            recover: 0,
            srtt: 0.0,
            rttvar: 0.0,
            rto_base: 1_000_000,
            backoff: 0,
            rto_gen: 0,
            timer_armed: false,
            tx: BTreeMap::new(),
            next_send: 0,
            pace_pending: false,
            rcv_next: 0,
            ooo: BTreeSet::new(),
            sack: algo != Algo::Reno,
            sacked: BTreeSet::new(),
            rexmit: BTreeSet::new(),
            w_max: 0.0,
            epoch: None,
            k: 0.0,
            bbr: Bbr::new(),
            acked_total: 0,
            last_deliv_t: 0,
            mark: 0,
            rtt_sum: 0.0,
            rtt_n: 0,
            retx: 0,
            timeouts: 0,
            drops: 0,
            sent: 0,
            loss_events: Vec::new(),
            trace: Vec::new(),
        }
    }
    pub(crate) fn cwnd_eff(&self) -> f64 {
        if self.algo == Algo::Bbr {
            self.bbr.cwnd()
        } else {
            self.cwnd
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_algorithm_but_classic_reno_uses_sack() {
        assert!(!Flow::new(Algo::Reno, 0, 1e9).sack);
        for a in [Algo::NewReno, Algo::Cubic, Algo::Bbr] {
            assert!(Flow::new(a, 0, 1e9).sack, "{}", a.name());
        }
    }

    #[test]
    fn a_new_flow_starts_with_two_packets_and_no_threshold() {
        let fl = Flow::new(Algo::NewReno, 0, 1e9);
        assert_eq!((fl.cwnd, fl.ssthresh), (2.0, f64::INFINITY));
        assert_eq!(Flow::new(Algo::Bbr, 0, 1e9).cwnd_eff(), 10.0);
    }
}
