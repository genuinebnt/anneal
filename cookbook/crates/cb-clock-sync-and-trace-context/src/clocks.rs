//! Clock synchronisation, the four algorithms the checks measure: Cristian's one-shot request, NTP's four
//! timestamps, the Berkeley average with outlier rejection, and a software clock that a correction can step or slew.
//!
//! All times are integer microseconds, so the algebra is exact and the checks can use `assert_eq!` on it.

use crate::Rng;

/// One NTP-style exchange. `co`/`so` are client/server clock offsets from true time, `d1`/`d2` the one-way
/// delays, `p` the server's processing time. Returns (2*theta, delta) so there is no halving.
pub fn ntp_exchange(co: i64, so: i64, d1: i64, d2: i64, p: i64) -> (i64, i64) {
    let t0 = 1_000_000_000; // true time of the request
    let t1 = t0 + co;
    let t2 = t0 + d1 + so;
    let t3 = t2 + p;
    let t4 = t0 + d1 + p + d2 + co;
    ((t2 - t1) + (t3 - t4), (t4 - t1) - (t3 - t2))
}

/// Cristian: server stamps its reply immediately (p = 0). Returns 2*estimated offset.
pub fn cristian_exchange(co: i64, so: i64, d1: i64, d2: i64) -> i64 {
    let t0 = 1_000_000_000;
    let t1 = t0 + co;
    let server_ts = t0 + d1 + so;
    let t4 = t0 + d1 + d2 + co;
    // estimate of the server clock when the reply lands = server_ts + RTT/2; offset = that - t4
    2 * server_ts + (t4 - t1) - 2 * t4
}

/// Berkeley algorithm. offsets[0] is the coordinator (0 by definition: everyone is measured relative to it).
/// Returns (robust_avg, naive_avg, max spread of clocks after adjustment).
pub(crate) fn berkeley_round(
    true_offsets: &[i64],
    rng: &mut Rng,
    reject_us: i64,
) -> (i64, i64, i64, Vec<i64>) {
    // 1. Poll: measured difference = truth + half-asymmetry error (|e| <= 1 ms).
    let measured: Vec<i64> = true_offsets
        .iter()
        .enumerate()
        .map(|(i, &o)| {
            if i == 0 {
                0
            } else {
                o + (rng.irange(200, 2200) - rng.irange(200, 2200)) / 2
            }
        })
        .collect();
    // 2. Outlier rejection around the median.
    let mut sorted = measured.clone();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2];
    let good: Vec<i64> = measured
        .iter()
        .copied()
        .filter(|m| (m - median).abs() <= reject_us)
        .collect();
    let robust = good.iter().sum::<i64>() / good.len() as i64;
    let naive = measured.iter().sum::<i64>() / measured.len() as i64;
    // 3. Send each node a RELATIVE adjustment: robust_avg - its measured difference.
    let after: Vec<i64> = true_offsets
        .iter()
        .zip(&measured)
        .map(|(&o, &m)| o + (robust - m))
        .collect();
    let spread = after.iter().max().unwrap() - after.iter().min().unwrap();
    (robust, naive, spread, after)
}

/// A software clock ticking in true-time steps. `pending` is correction still to be slewed in.
pub(crate) struct SoftClock {
    pub(crate) local: f64, // microseconds
    pub(crate) drift_ppm: f64,
    pub(crate) pending: f64,
}

const SLEW_MAX: f64 = 500e-6; // NTP slews at most 500 ppm

impl SoftClock {
    pub(crate) fn tick(&mut self, dt: f64) {
        let max = dt * SLEW_MAX;
        let applied = self.pending.clamp(-max, max);
        self.pending -= applied;
        self.local += dt * (1.0 + self.drift_ppm * 1e-6) + applied;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntp_error_is_invisible_in_the_timestamps() {
        // a 2 ms offset on a symmetric path and no offset on a path that is 4 ms slower going out look the same
        assert_eq!(
            ntp_exchange(0, 2_000, 3_000, 3_000, 0),
            ntp_exchange(0, 0, 5_000, 1_000, 0)
        );
    }

    #[test]
    fn slewing_is_capped_at_500_ppm() {
        let mut c = SoftClock {
            local: 0.0,
            drift_ppm: 0.0,
            pending: -10_000.0,
        };
        c.tick(1_000.0);
        assert_eq!(
            c.local,
            1_000.0 - 0.5,
            "1 ms of true time moves at most 0.5 us of correction"
        );
        assert_eq!(c.pending, -10_000.0 + 0.5);
    }

    #[test]
    fn berkeley_tells_each_node_a_relative_adjustment() {
        let (robust, _, spread, after) =
            berkeley_round(&[0, 1_000, -1_000, 4_000_000], &mut Rng::new(1), 200_000);
        assert!(
            robust.abs() <= 2_200,
            "the +4 s clock is dropped, got {robust}"
        );
        assert!(
            spread <= 4_500 && after.len() == 4,
            "even the bad clock is pulled in"
        );
    }
}
