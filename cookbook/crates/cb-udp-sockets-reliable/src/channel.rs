//! Part 2's simulated datagram channel: one direction of a lossy link in virtual 1 ms ticks. It drops, duplicates and
//! delays packets (extra delay reorders them) from a seeded generator, and serialises one packet per tick.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// What travels on the wire. Data carries a payload; Ack carries a cumulative field (next expected) and an
/// optional selective field (the sequence number just received).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Pkt {
    Data { seq: u32, payload: u64 },
    Ack { cum: u32, sel: Option<u32> },
}

#[derive(Clone, Copy)]
pub struct ChanCfg {
    pub loss: f64,
    pub dup: f64,
    pub base_delay: u64, // ms one way
    pub reorder: f64, // chance a packet gets 1..=5 ms of extra delay: it then arrives AFTER its successors
}
// The link serialises one packet per ms (a 1000 packets/s bottleneck), so a burst is spread over time.

/// One direction of the simulated channel: a priority queue ordered by arrival time.
pub(crate) struct Channel {
    cfg: ChanCfg,
    heap: BinaryHeap<Reverse<(u64, u64, Pkt)>>,
    order: u64,
    next_free: u64,
    pub(crate) sent: u64,
    pub(crate) dropped: u64,
    duplicated: u64,
}

impl Channel {
    pub(crate) fn new(cfg: ChanCfg) -> Self {
        Channel {
            cfg,
            heap: BinaryHeap::new(),
            order: 0,
            next_free: 0,
            sent: 0,
            dropped: 0,
            duplicated: 0,
        }
    }
    pub(crate) fn send(&mut self, now: u64, p: Pkt, rng: &mut Rng) {
        self.sent += 1;
        if rng.chance(self.cfg.loss) {
            self.dropped += 1;
            return;
        }
        let copies = if rng.chance(self.cfg.dup) {
            self.duplicated += 1;
            2
        } else {
            1
        };
        for _ in 0..copies {
            let depart = now.max(self.next_free);
            self.next_free = depart + 1;
            let extra = if rng.chance(self.cfg.reorder) {
                1 + rng.below(5)
            } else {
                0
            };
            let at = depart + self.cfg.base_delay + extra;
            self.order += 1;
            self.heap.push(Reverse((at, self.order, p)));
        }
    }
    pub(crate) fn recv(&mut self, now: u64) -> Option<Pkt> {
        match self.heap.peek() {
            Some(Reverse((t, _, _))) if *t <= now => self.heap.pop().map(|Reverse((_, _, p))| p),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(loss: f64, dup: f64) -> ChanCfg {
        ChanCfg {
            loss,
            dup,
            base_delay: 20,
            reorder: 0.0,
        }
    }

    #[test]
    fn a_packet_arrives_after_the_base_delay_and_one_per_tick() {
        let (mut ch, mut rng) = (Channel::new(cfg(0.0, 0.0)), Rng::new(1));
        for seq in 0..3 {
            ch.send(0, Pkt::Data { seq, payload: 0 }, &mut rng);
        }
        assert_eq!(ch.recv(19), None);
        assert_eq!(ch.recv(20), Some(Pkt::Data { seq: 0, payload: 0 }));
        assert_eq!(ch.recv(20), None, "the next one left a tick later");
        assert!(ch.recv(22).is_some() && ch.recv(22).is_some());
    }

    #[test]
    fn a_lost_packet_is_counted_and_never_arrives() {
        let (mut ch, mut rng) = (Channel::new(cfg(1.0, 0.0)), Rng::new(1));
        ch.send(0, Pkt::Ack { cum: 1, sel: None }, &mut rng);
        assert_eq!((ch.sent, ch.dropped), (1, 1));
        assert_eq!(ch.recv(1_000), None);
    }

    #[test]
    fn a_duplicated_packet_arrives_twice() {
        let (mut ch, mut rng) = (Channel::new(cfg(0.0, 1.0)), Rng::new(1));
        ch.send(0, Pkt::Ack { cum: 7, sel: None }, &mut rng);
        assert_eq!(ch.recv(100), Some(Pkt::Ack { cum: 7, sel: None }));
        assert_eq!(ch.recv(100), Some(Pkt::Ack { cum: 7, sel: None }));
        assert_eq!(ch.duplicated, 1);
    }
}
