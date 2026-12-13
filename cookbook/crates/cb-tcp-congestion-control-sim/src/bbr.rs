//! Simplified BBR: estimate the bottleneck bandwidth (a windowed max of delivery rate) and the min RTT, pace at gain x
//! bandwidth and cap inflight at a multiple of the BDP. STARTUP, DRAIN, then PROBE_BW's gain cycle.

use std::collections::VecDeque;

/// Simplified BBR state (see header for what is omitted).
pub(crate) struct Bbr {
    mode: u8,              // 0 startup, 1 drain, 2 probe_bw
    pub(crate) btlbw: f64, // packets per microsecond
    hist: VecDeque<(u64, f64)>,
    min_rtt: f64,
    round: u64,
    next_round_deliv: u64,
    full_bw: f64,
    full_cnt: u32,
    cycle: usize,
    cycle_start: u64,
    pub(crate) pacing_gain: f64,
    cwnd_gain: f64,
}

const BBR_GAINS: [f64; 8] = [1.25, 0.75, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
const STARTUP_GAIN: f64 = 2.885;

impl Bbr {
    pub(crate) fn new() -> Self {
        Bbr {
            mode: 0,
            btlbw: 100.0 / 1e6,
            hist: VecDeque::new(),
            min_rtt: f64::INFINITY,
            round: 0,
            next_round_deliv: 0,
            full_bw: 0.0,
            full_cnt: 0,
            cycle: 2,
            cycle_start: 0,
            pacing_gain: STARTUP_GAIN,
            cwnd_gain: STARTUP_GAIN,
        }
    }
    fn bdp(&self) -> f64 {
        if self.min_rtt.is_finite() {
            self.btlbw * self.min_rtt
        } else {
            0.0
        }
    }
    pub(crate) fn cwnd(&self) -> f64 {
        if self.min_rtt.is_finite() {
            (self.cwnd_gain * self.bdp()).max(4.0)
        } else {
            10.0
        }
    }

    /// Update the model on a new cumulative ack. `flight` is what is still unacked, `acked_total` what the flow has
    /// delivered so far, and `sent_deliv` / `sent_deliv_t` the delivered count and its time when the acked packet was
    /// sent: their differences give the delivery rate.
    pub(crate) fn on_ack(
        &mut self,
        now: u64,
        rtt: Option<f64>,
        flight: f64,
        acked_total: u64,
        sent_deliv: u64,
        sent_deliv_t: u64,
    ) {
        let b = self;
        if let Some(r) = rtt {
            b.min_rtt = b.min_rtt.min(r);
        }
        let dt = (now - sent_deliv_t) as f64;
        if dt > 0.0 {
            let rate = (acked_total - sent_deliv) as f64 / dt;
            if sent_deliv >= b.next_round_deliv {
                b.round += 1;
                b.next_round_deliv = acked_total;
                if b.mode == 0 {
                    // full pipe detection: bandwidth stopped growing by 25% for 3 rounds
                    if b.btlbw >= b.full_bw * 1.25 {
                        b.full_bw = b.btlbw;
                        b.full_cnt = 0;
                    } else {
                        b.full_cnt += 1;
                        if b.full_cnt >= 3 {
                            b.mode = 1;
                            b.pacing_gain = 1.0 / STARTUP_GAIN;
                            b.cwnd_gain = STARTUP_GAIN;
                        }
                    }
                }
            }
            b.hist.push_back((b.round, rate));
            while b.hist.front().is_some_and(|&(r, _)| r + 10 < b.round) {
                b.hist.pop_front();
            }
            b.btlbw = b.hist.iter().map(|&(_, r)| r).fold(0.0, f64::max);
        }
        if b.mode == 1 && flight <= b.bdp() {
            b.mode = 2;
            b.cwnd_gain = 2.0;
            b.cycle_start = now;
            b.pacing_gain = BBR_GAINS[b.cycle];
        }
        if b.mode == 2 && (now - b.cycle_start) as f64 >= b.min_rtt {
            b.cycle = (b.cycle + 1) % 8;
            b.cycle_start = now;
            b.pacing_gain = BBR_GAINS[b.cycle];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn before_any_rtt_sample_the_window_is_ten_packets() {
        let b = Bbr::new();
        assert_eq!((b.bdp(), b.cwnd()), (0.0, 10.0));
    }

    #[test]
    fn the_window_is_the_gain_times_the_bandwidth_delay_product() {
        let mut b = Bbr::new();
        b.btlbw = 1000.0 / 1e6; // 1000 packets/s
        b.min_rtt = 41_000.0;
        b.cwnd_gain = 2.0;
        assert!((b.bdp() - 41.0).abs() < 1e-9);
        assert!((b.cwnd() - 82.0).abs() < 1e-9);
    }
}
