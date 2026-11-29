//! What every ARQ protocol shares: the payload each message carries, the sender and receiver traits, the counters, and
//! the two receivers (in order only, or a selective-repeat window that buffers out-of-order packets).

use crate::channel::Pkt;
use crate::rto::Rto;

pub fn payload_of(i: u32) -> u64 {
    let mut z = (i as u64)
        .wrapping_add(0x9E3779B97F4A7C15)
        .wrapping_mul(0xBF58476D1CE4E5B9);
    z ^= z >> 31;
    z.wrapping_mul(0x94D049BB133111EB)
}

#[derive(Default, Clone, Copy)]
pub struct TxStats {
    pub data_tx: u64,
    pub retx: u64,
}

pub trait Sender {
    fn on_ack(&mut self, now: u64, cum: u32, sel: Option<u32>);
    fn on_tick(&mut self, now: u64, out: &mut Vec<Pkt>);
    fn done(&self) -> bool;
    fn stats(&self) -> TxStats;
    fn rto(&self) -> &Rto;
}

pub(crate) trait Receiver {
    fn on_data(&mut self, seq: u32, payload: u64, delivered: &mut Vec<u64>) -> Option<Pkt>;
}

// ---- receivers --------------------------------------------------------------------------------------------
/// Stop-and-wait and Go-Back-N receiver: accepts only the next expected packet, always acks "next expected".
pub(crate) struct InOrderReceiver {
    pub(crate) expected: u32,
}

impl Receiver for InOrderReceiver {
    fn on_data(&mut self, seq: u32, payload: u64, delivered: &mut Vec<u64>) -> Option<Pkt> {
        if seq == self.expected {
            delivered.push(payload);
            self.expected += 1;
        }
        Some(Pkt::Ack {
            cum: self.expected,
            sel: None,
        })
    }
}

/// Selective-repeat receiver: buffers out-of-order packets inside its window.
pub(crate) struct SrReceiver {
    pub(crate) base: u32,
    pub(crate) win: u32,
    pub(crate) buf: Vec<Option<u64>>,
}

impl Receiver for SrReceiver {
    fn on_data(&mut self, seq: u32, payload: u64, delivered: &mut Vec<u64>) -> Option<Pkt> {
        if seq >= self.base + self.win {
            return None; // beyond the window: a well-behaved sender never does this; do not buffer
        }
        if seq >= self.base {
            self.buf[seq as usize].get_or_insert(payload);
            while let Some(Some(p)) = self.buf.get(self.base as usize) {
                delivered.push(*p);
                self.base += 1;
            }
        }
        // Old duplicates (seq < base) are re-acked too, otherwise a lost ack would wedge the sender.
        Some(Pkt::Ack {
            cum: self.base,
            sel: Some(seq),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_in_order_receiver_drops_a_gap_and_acks_what_it_expects_next() {
        let (mut rx, mut got) = (InOrderReceiver { expected: 0 }, Vec::new());
        assert_eq!(
            rx.on_data(1, 11, &mut got),
            Some(Pkt::Ack { cum: 0, sel: None })
        );
        assert_eq!(
            rx.on_data(0, 10, &mut got),
            Some(Pkt::Ack { cum: 1, sel: None })
        );
        assert_eq!(got, [10]);
    }

    #[test]
    fn the_sr_receiver_buffers_out_of_order_and_delivers_in_order() {
        let mut rx = SrReceiver {
            base: 0,
            win: 4,
            buf: vec![None; 10],
        };
        let mut got = Vec::new();
        assert_eq!(
            rx.on_data(2, 12, &mut got),
            Some(Pkt::Ack {
                cum: 0,
                sel: Some(2)
            })
        );
        assert_eq!(
            rx.on_data(1, 11, &mut got),
            Some(Pkt::Ack {
                cum: 0,
                sel: Some(1)
            })
        );
        assert!(got.is_empty());
        assert_eq!(
            rx.on_data(0, 10, &mut got),
            Some(Pkt::Ack {
                cum: 3,
                sel: Some(0)
            })
        );
        assert_eq!(got, [10, 11, 12]);
        assert_eq!(rx.on_data(9, 19, &mut got), None, "beyond the window");
        assert_eq!(
            rx.on_data(0, 10, &mut got),
            Some(Pkt::Ack {
                cum: 3,
                sel: Some(0)
            }),
            "an old duplicate is re-acked"
        );
    }

    #[test]
    fn payloads_differ_per_message() {
        assert_ne!(payload_of(0), payload_of(1));
    }
}
