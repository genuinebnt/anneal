//! A topic of several partition logs, the partitioner that picks a partition for a key, and the idempotent
//! producer: the broker remembers each producer's next sequence number per partition and drops a retried batch.

use std::collections::HashMap;

use crate::Record;
use crate::log::{OutOfRange, PartitionLog};

fn hash_key(k: u32) -> u32 {
    k.to_le_bytes().iter().fold(0x811c_9dc5u32, |h, &b| {
        (h ^ b as u32).wrapping_mul(16_777_619)
    }) // FNV-1a (Kafka uses murmur2)
}

pub(crate) struct Partitioner {
    parts: usize,
    rr: usize,
}

impl Partitioner {
    pub(crate) fn pick(&mut self, key: Option<u32>) -> usize {
        match key {
            Some(k) => hash_key(k) as usize % self.parts, // stable: same key, same partition (until P changes!)
            None => {
                self.rr += 1;
                (self.rr - 1) % self.parts
            }
        }
    }
}

#[derive(Clone)]
struct ProducerState {
    next_seq: u64,
    last_base: u64,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Produced {
    Appended(u64),
    Duplicate(u64),
}

#[derive(Debug, PartialEq)]
pub(crate) enum ProduceError {
    OutOfOrderSequence { expected: u64, got: u64 },
}
type Batch = Vec<(Option<u32>, Option<u64>)>;

pub(crate) struct Topic {
    pub(crate) parts: Vec<PartitionLog>,
    producers: Vec<HashMap<u64, ProducerState>>, // per partition: broker-side dedupe state
}

impl Topic {
    pub(crate) fn new(parts: usize, seg_cap: usize) -> Self {
        Topic {
            parts: (0..parts).map(|_| PartitionLog::new(seg_cap)).collect(),
            producers: vec![HashMap::new(); parts],
        }
    }
    /// single replica here, so the high watermark is the log end; the replication section models the real rule
    pub(crate) fn hw(&self, p: usize) -> u64 {
        self.parts[p].next_offset
    }
    pub(crate) fn append_batch(
        &mut self,
        p: usize,
        idem: Option<(u64, u64)>,
        batch: &Batch,
        ts: u64,
    ) -> Result<Produced, ProduceError> {
        if let Some((pid, first_seq)) = idem {
            if let Some(st) = self.producers[p].get(&pid) {
                if first_seq < st.next_seq {
                    return Ok(Produced::Duplicate(st.last_base)); // a retry of something already appended
                }
                if first_seq > st.next_seq {
                    return Err(ProduceError::OutOfOrderSequence {
                        expected: st.next_seq,
                        got: first_seq,
                    });
                }
            } else if first_seq != 0 {
                return Err(ProduceError::OutOfOrderSequence {
                    expected: 0,
                    got: first_seq,
                });
            }
        }
        let base = self.parts[p].next_offset;
        for &(k, v) in batch {
            self.parts[p].append(k, v, ts);
        }
        if let Some((pid, first_seq)) = idem {
            self.producers[p].insert(
                pid,
                ProducerState {
                    next_seq: first_seq + batch.len() as u64,
                    last_base: base,
                },
            );
        }
        Ok(Produced::Appended(base))
    }
    pub(crate) fn fetch(&self, p: usize, from: u64, max: usize) -> Result<Vec<Record>, OutOfRange> {
        let hw = self.hw(p);
        let out = self.parts[p].read(from, max, hw)?;
        assert!(
            out.iter().all(|r| r.offset < hw),
            "a consumer must never read past the high watermark"
        );
        Ok(out)
    }
}

pub(crate) struct Producer {
    pid: u64,
    idempotent: bool,
    seq: Vec<u64>,
    pub(crate) partitioner: Partitioner,
}

impl Producer {
    pub(crate) fn new(pid: u64, idempotent: bool, parts: usize) -> Self {
        Producer {
            pid,
            idempotent,
            seq: vec![0; parts],
            partitioner: Partitioner { parts, rr: 0 },
        }
    }
    /// `lost_acks` simulates the network eating the broker's response: the client cannot tell and retries the SAME batch
    pub(crate) fn send(
        &mut self,
        topic: &mut Topic,
        batch: &Batch,
        ts: u64,
        lost_acks: u32,
    ) -> usize {
        let p = self.partitioner.pick(batch[0].0);
        let idem = self.idempotent.then_some((self.pid, self.seq[p]));
        for _ in 0..=lost_acks {
            topic
                .append_batch(p, idem, batch, ts)
                .expect("sequence numbers are issued in order");
        }
        self.seq[p] += batch.len() as u64;
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sequence_gap_is_an_error_and_a_retry_is_a_duplicate() {
        let mut t = Topic::new(1, 10);
        let batch: Batch = vec![(None, Some(1)), (None, Some(2))];
        assert_eq!(
            t.append_batch(0, Some((9, 0)), &batch, 0),
            Ok(Produced::Appended(0))
        );
        assert_eq!(
            t.append_batch(0, Some((9, 0)), &batch, 0),
            Ok(Produced::Duplicate(0))
        );
        assert_eq!(
            t.append_batch(0, Some((9, 2)), &batch, 0),
            Ok(Produced::Appended(2))
        );
        assert_eq!(
            t.append_batch(0, Some((8, 3)), &batch, 0),
            Err(ProduceError::OutOfOrderSequence {
                expected: 0,
                got: 3
            }),
            "a new producer must start at 0"
        );
    }
}
