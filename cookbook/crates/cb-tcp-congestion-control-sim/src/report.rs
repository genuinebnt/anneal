//! Run one experiment and summarise it: utilisation, queue, RTT inflation, loss, per-flow throughput over the second
//! half and Jain's fairness index. Plus an ASCII plot of a cwnd trace.

use crate::flow::{Algo, Flow};
use crate::sim::{NetCfg, Sim};
use crate::{BASE_RTT, LINK_PPS};

/// The summary of one experiment. Rates are packets per second; shares are measured over the second half of the run.
pub struct Report {
    pub algo: &'static str,
    pub util: f64,
    pub avg_q: f64,
    pub max_q: usize,
    pub rtt_infl: f64,
    pub loss: f64,
    pub per_flow_pps: Vec<f64>,
    pub jain: f64,
    pub timeouts: u64,
    pub fast_rec: usize,
}

pub fn jain(x: &[f64]) -> f64 {
    let s: f64 = x.iter().sum();
    let q: f64 = x.iter().map(|v| v * v).sum();
    if q == 0.0 {
        1.0
    } else {
        s * s / (x.len() as f64 * q)
    }
}

pub fn simulate(
    algos: &[(Algo, u64, f64)],
    buffer: usize,
    loss: f64,
    secs: u64,
    seed: u64,
) -> (Sim, Report) {
    let flows = algos
        .iter()
        .map(|&(a, start, rwnd)| Flow::new(a, start, rwnd))
        .collect();
    let mut sim = Sim::new(NetCfg { buffer, loss }, flows, seed);
    sim.run(secs * 1_000_000);
    let half = secs as f64 / 2.0;
    let pps: Vec<f64> = sim
        .flows
        .iter()
        .map(|f| (f.rcv_next - f.mark) as f64 / half)
        .collect();
    let total: u64 = sim.flows.iter().map(|f| f.rcv_next).sum();
    let rtt_n: u64 = sim.flows.iter().map(|f| f.rtt_n).sum();
    let rtt_sum: f64 = sim.flows.iter().map(|f| f.rtt_sum).sum();
    let rep = Report {
        algo: algos[0].0.name(),
        util: total as f64 / (LINK_PPS * secs as f64),
        avg_q: sim.q_sum / sim.q_n.max(1) as f64,
        max_q: sim.q_max,
        rtt_infl: rtt_sum / rtt_n.max(1) as f64 / BASE_RTT,
        loss: sim.drops as f64 / sim.arrivals.max(1) as f64,
        jain: jain(&pps),
        per_flow_pps: pps,
        timeouts: sim.flows.iter().map(|f| f.timeouts).sum(),
        fast_rec: sim.flows.iter().map(|f| f.loss_events.len()).sum::<usize>()
            - sim.flows.iter().map(|f| f.timeouts as usize).sum::<usize>(),
    };
    (sim, rep)
}

/// ASCII plot of a time series: one column per time bucket (max in bucket), `height` rows.
pub fn plot(
    title: &str,
    data: &[(u64, f64)],
    t_end_us: u64,
    width: usize,
    height: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let (mut sum, mut cnt) = (vec![0.0f64; width], vec![0u32; width]);
    for &(t, v) in data {
        let c = ((t as u128 * width as u128 / t_end_us.max(1) as u128) as usize).min(width - 1);
        sum[c] += v;
        cnt[c] += 1;
    }
    let cols: Vec<Option<f64>> = (0..width)
        .map(|c| (cnt[c] > 0).then(|| sum[c] / cnt[c] as f64))
        .collect();
    let maxv = cols.iter().flatten().cloned().fold(1.0, f64::max) * 1.05;
    out.push(format!(
        "   {title}: cwnd in packets (column = mean over {:.1} s), x axis 0..{} s",
        t_end_us as f64 / 1e6 / width as f64,
        t_end_us / 1_000_000
    ));
    for row in (0..height).rev() {
        let (lo, hi) = (
            maxv * row as f64 / height as f64,
            maxv * (row + 1) as f64 / height as f64,
        );
        let line: String = cols
            .iter()
            .map(|c| {
                if c.is_some_and(|v| v > lo && v <= hi) {
                    '*'
                } else {
                    ' '
                }
            })
            .collect();
        out.push(format!("   {:>4.0} |{}", hi, line));
    }
    out.push(format!("        +{}", "-".repeat(width)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jains_index_is_one_for_equal_shares_and_one_over_n_for_a_monopoly() {
        assert_eq!(jain(&[3.0, 3.0, 3.0]), 1.0);
        assert_eq!(jain(&[9.0, 0.0, 0.0]), 1.0 / 3.0);
        assert_eq!(jain(&[0.0, 0.0]), 1.0);
    }

    #[test]
    fn the_plot_has_a_title_one_line_per_row_and_an_axis() {
        let lines = plot("t", &[(0, 1.0), (500, 2.0), (999, 3.0)], 1000, 10, 4);
        assert_eq!(lines.len(), 1 + 4 + 1);
        assert!(lines[5].ends_with(&"-".repeat(10)));
        assert_eq!(lines.iter().filter(|l| l.contains('*')).count(), 3);
    }
}
