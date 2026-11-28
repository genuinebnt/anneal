//! The transactional outbox: events to publish are already in the log (one atomic write with the state change). A
//! relay delivers them AT LEAST ONCE, because acks get lost, and the consumer dedupes by event id, which gives
//! effectively-once.

use std::collections::{HashSet, VecDeque};

use crate::domain::Event;
use crate::store::EventStore;
use crate::stored::{Stored, decode};
use crate::util::Rng;

pub(crate) fn publishable(s: &Stored) -> bool {
    matches!(
        decode(s),
        Event::TransferredOut { .. } | Event::TransferredIn { .. }
    )
}

/// The relay half of the outbox: rows that still need delivery. A row leaves `pending` only after an ack, and acks get lost.
#[derive(Default)]
pub(crate) struct Outbox {
    next_pos: u64,
    pub(crate) pending: VecDeque<u64>,
    pub(crate) marked: u64,
}

#[derive(Default)]
pub(crate) struct Consumer {
    pub(crate) seen: HashSet<u64>,
    pub(crate) received: u64,
    pub(crate) applied: Vec<u64>,
}

impl Consumer {
    fn deliver(&mut self, event_id: u64) {
        self.received += 1;
        if self.seen.insert(event_id) {
            self.applied.push(event_id); // first time only: dedupe by event id
        }
    }
}

impl Outbox {
    pub(crate) fn scan<S: EventStore>(&mut self, store: &S) {
        for s in store.read_all(self.next_pos) {
            if publishable(s) {
                self.pending.push_back(s.pos);
            }
            self.next_pos = s.pos + 1;
        }
    }

    pub(crate) fn pump(&mut self, consumer: &mut Consumer, rng: &mut Rng) {
        for _ in 0..self.pending.len() {
            let Some(id) = self.pending.pop_front() else {
                break;
            };
            consumer.deliver(id);
            if rng.chance(20) {
                consumer.deliver(id); // broker redelivery
            }
            if rng.chance(70) {
                self.marked += 1; // ack received: mark published
            } else {
                self.pending.push_back(id); // ack lost: will be sent again
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_consumer_applies_each_event_once_however_often_it_arrives() {
        let mut c = Consumer::default();
        for id in [4, 4, 7, 4, 7] {
            c.deliver(id);
        }
        assert_eq!((c.received, c.applied.clone()), (5, vec![4, 7]));
    }
}
