//! Window growth on a new ack outside recovery: slow start and AIMD for Reno and NewReno, the cubic curve with its
//! TCP-friendly floor for CUBIC. BBR's window comes from its model instead (`bbr.rs`).

use crate::flow::{Algo, Flow};
use crate::sim::Sim;

const C_CUBIC: f64 = 0.4;
pub(crate) const BETA_CUBIC: f64 = 0.7;
impl Sim {
    /// Window growth on a new ack outside recovery.
    pub(crate) fn grow(fl: &mut Flow, now: u64, acked: u64) {
        match fl.algo {
            Algo::Reno | Algo::NewReno => {
                for _ in 0..acked {
                    fl.cwnd += if fl.cwnd < fl.ssthresh {
                        1.0
                    } else {
                        1.0 / fl.cwnd
                    };
                }
            }
            Algo::Cubic => {
                for _ in 0..acked {
                    if fl.cwnd < fl.ssthresh {
                        fl.cwnd += 1.0;
                        continue;
                    }
                    let epoch = *fl.epoch.get_or_insert_with(|| {
                        if fl.cwnd < fl.w_max {
                            fl.k = ((fl.w_max - fl.cwnd) / C_CUBIC).cbrt();
                        } else {
                            fl.k = 0.0;
                            fl.w_max = fl.cwnd;
                        }
                        now
                    });
                    let t = (now - epoch) as f64 / 1e6;
                    let rtt = fl.srtt / 1e6;
                    let target = C_CUBIC * (t + rtt - fl.k).powi(3) + fl.w_max;
                    // TCP-friendly region: never grow slower than Reno would from the same loss.
                    let w_est = fl.w_max * BETA_CUBIC
                        + 3.0 * (1.0 - BETA_CUBIC) / (1.0 + BETA_CUBIC) * t / rtt.max(1e-3);
                    let target = target.max(w_est);
                    fl.cwnd += if target > fl.cwnd {
                        ((target - fl.cwnd) / fl.cwnd).min(0.5)
                    } else {
                        0.01 / fl.cwnd
                    };
                }
            }
            Algo::Bbr => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reno_adds_one_per_ack_in_slow_start_and_one_per_window_after() {
        let mut fl = Flow::new(Algo::Reno, 0, 1e9);
        Sim::grow(&mut fl, 0, 4);
        assert_eq!(fl.cwnd, 6.0); // started at 2
        fl.ssthresh = 6.0;
        Sim::grow(&mut fl, 0, 6);
        // 1/6 + 1/6.17 + ... : just under one, because cwnd grows as the acks come in
        assert!(
            (6.9..7.0).contains(&fl.cwnd),
            "a whole window of acks adds just under one: {}",
            fl.cwnd
        );
    }

    #[test]
    fn cubic_climbs_back_fast_after_a_loss_far_below_the_old_maximum() {
        let mut fl = Flow::new(Algo::Cubic, 0, 1e9);
        fl.cwnd = 20.0;
        fl.ssthresh = 20.0;
        fl.w_max = 80.0;
        fl.srtt = 41_000.0;
        Sim::grow(&mut fl, 1_000_000, 20);
        let reno_step = 1.0;
        assert!(
            fl.cwnd > 20.0 + reno_step,
            "one window of acks moved cwnd to {}",
            fl.cwnd
        );
        assert!(fl.k > 0.0, "the plateau is K seconds in the future");
    }
}
