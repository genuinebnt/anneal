//! The discrete-event engine and the bottleneck. Events wait in a min-heap ordered by (virtual time, insertion order),
//! so a run is deterministic. A packet at the bottleneck may be lost at random, dropped by the full drop-tail queue, or
//! serialised behind the packets ahead of it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use crate::flow::{Flow, TxInfo};
use crate::{PROP, ST};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn chance(&mut self, p: f64) -> bool {
        p > 0.0 && ((self.next() >> 11) as f64 / (1u64 << 53) as f64) < p
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Ev {
    Start(usize),
    Pace(usize),
    Deliver(usize, u64),
    Ack(usize, u64, [(u64, u64); 3]), // cumulative ack + up to 3 SACK blocks [start, end)
    Rto(usize, u64),
    Mark,
}

pub(crate) struct NetCfg {
    pub(crate) buffer: usize,
    pub(crate) loss: f64,
}

pub struct Sim {
    pub(crate) now: u64,
    heap: BinaryHeap<Reverse<(u64, u64, Ev)>>,
    order: u64,
    rng: Rng,
    cfg: NetCfg,
    pub(crate) flows: Vec<Flow>,
    dep: VecDeque<u64>,
    link_free: u64,
    pub(crate) q_sum: f64,
    pub(crate) q_n: u64,
    pub(crate) q_max: usize,
    pub(crate) arrivals: u64,
    pub(crate) drops: u64,
}

impl Sim {
    pub(crate) fn new(cfg: NetCfg, flows: Vec<Flow>, seed: u64) -> Self {
        Sim {
            now: 0,
            heap: BinaryHeap::new(),
            order: 0,
            rng: Rng(seed),
            cfg,
            flows,
            dep: VecDeque::new(),
            link_free: 0,
            q_sum: 0.0,
            q_n: 0,
            q_max: 0,
            arrivals: 0,
            drops: 0,
        }
    }
    pub(crate) fn at(&mut self, t: u64, ev: Ev) {
        self.order += 1;
        self.heap.push(Reverse((t, self.order, ev)));
    }

    pub(crate) fn run(&mut self, duration_us: u64) {
        for i in 0..self.flows.len() {
            let s = self.flows[i].start;
            self.at(s, Ev::Start(i));
        }
        self.at(duration_us / 2, Ev::Mark);
        while let Some(Reverse((t, _, ev))) = self.heap.pop() {
            if t > duration_us {
                break;
            }
            self.now = t;
            self.dispatch(ev);
        }
    }

    fn dispatch(&mut self, ev: Ev) {
        let t = self.now;
        match ev {
            Ev::Start(f) => self.try_send(f),
            Ev::Pace(f) => {
                self.flows[f].pace_pending = false;
                self.try_send(f);
            }
            Ev::Deliver(f, seq) => {
                let fl = &mut self.flows[f];
                if seq == fl.rcv_next {
                    fl.rcv_next += 1;
                    while fl.ooo.remove(&fl.rcv_next) {
                        fl.rcv_next += 1;
                    }
                } else if seq > fl.rcv_next {
                    fl.ooo.insert(seq);
                }
                let cum = fl.rcv_next;
                let mut blocks = [(0u64, 0u64); 3];
                if fl.sack && !fl.ooo.is_empty() {
                    let mut ranges: Vec<(u64, u64)> = Vec::new();
                    for &q in &fl.ooo {
                        match ranges.last_mut() {
                            Some(r) if r.1 == q => r.1 = q + 1,
                            _ => ranges.push((q, q + 1)),
                        }
                    }
                    // newest information first: the block holding the packet that triggered this ack, then highest blocks
                    ranges.sort_by_key(|r| (!(r.0 <= seq && seq < r.1), Reverse(r.0)));
                    for (i, r) in ranges.into_iter().take(3).enumerate() {
                        blocks[i] = r;
                    }
                }
                self.at(t + PROP, Ev::Ack(f, cum, blocks));
            }
            Ev::Ack(f, cum, blocks) => self.on_ack(f, cum, blocks),
            Ev::Rto(f, g) => {
                if self.flows[f].rto_gen == g && self.flows[f].timer_armed {
                    self.on_timeout(f);
                }
            }
            Ev::Mark => {
                for fl in &mut self.flows {
                    fl.mark = fl.rcv_next;
                }
            }
        }
    }

    /// A packet arrives at the bottleneck: random loss, then drop-tail, else it is serialised behind the queue.
    fn enqueue(&mut self, f: usize, seq: u64) {
        while let Some(&d) = self.dep.front() {
            if d <= self.now {
                self.dep.pop_front();
            } else {
                break;
            }
        }
        let qlen = self.dep.len();
        self.q_sum += qlen as f64;
        self.q_n += 1;
        self.q_max = self.q_max.max(qlen);
        self.arrivals += 1;
        if self.rng.chance(self.cfg.loss) || qlen >= self.cfg.buffer {
            self.drops += 1;
            self.flows[f].drops += 1;
            return;
        }
        let depart = self.now.max(self.link_free) + ST;
        self.link_free = depart;
        self.dep.push_back(depart);
        self.at(depart + PROP, Ev::Deliver(f, seq));
    }

    pub(crate) fn send_packet(&mut self, f: usize, seq: u64, retx: bool) {
        let now = self.now;
        let fl = &mut self.flows[f];
        fl.tx.insert(
            seq,
            TxInfo {
                t: now,
                retx,
                deliv: fl.acked_total,
                deliv_t: fl.last_deliv_t,
            },
        );
        fl.sent += 1;
        if retx {
            fl.retx += 1;
        }
        let arm = !fl.timer_armed;
        self.enqueue(f, seq);
        if arm {
            self.arm_timer(f);
        }
    }

    pub(crate) fn arm_timer(&mut self, f: usize) {
        let fl = &mut self.flows[f];
        fl.rto_gen += 1;
        fl.timer_armed = true;
        let d = (fl.rto_base << fl.backoff.min(6)).min(60_000_000);
        let (g, t) = (fl.rto_gen, self.now + d);
        self.at(t, Ev::Rto(f, g));
    }

    /// Run (again) up to an absolute time; used to sample state mid-flight.
    pub(crate) fn run_until(&mut self, t_end: u64) {
        if self.heap.is_empty() && self.now == 0 {
            for i in 0..self.flows.len() {
                let s = self.flows[i].start;
                self.at(s, Ev::Start(i));
            }
        }
        while let Some(&Reverse((t, _, _))) = self.heap.peek() {
            if t > t_end {
                break;
            }
            let Reverse((t, _, ev)) = self.heap.pop().unwrap();
            self.now = t;
            self.dispatch(ev);
        }
        self.now = t_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Algo;

    #[test]
    fn a_window_of_one_delivers_one_packet_per_round_trip() {
        let mut sim = Sim::new(
            NetCfg {
                buffer: 10,
                loss: 0.0,
            },
            vec![Flow::new(Algo::NewReno, 0, 1.0)],
            1,
        );
        sim.run_until(10 * (2 * PROP + ST));
        assert_eq!(sim.flows[0].rcv_next, 10);
    }

    #[test]
    fn a_full_drop_tail_queue_drops_the_arrival() {
        let mut sim = Sim::new(
            NetCfg {
                buffer: 2,
                loss: 0.0,
            },
            vec![Flow::new(Algo::Reno, 0, 1e9)],
            1,
        );
        for seq in 0..5 {
            sim.enqueue(0, seq);
        }
        assert_eq!((sim.arrivals, sim.drops, sim.q_max), (5, 3, 2));
    }

    #[test]
    fn random_loss_drops_about_the_requested_fraction() {
        let mut rng = Rng(7);
        let lost = (0..100_000).filter(|_| rng.chance(0.01)).count();
        assert!((800..1200).contains(&lost), "{lost}");
        assert!(!rng.chance(0.0));
    }
}
