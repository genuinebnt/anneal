//! The deterministic lock manager. Lock requests are queued per key strictly in sequence order, and a transaction is
//! ready once nothing earlier conflicts with it. One thread issues the requests, so there is no deadlock and every
//! replica grants the same locks.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::Key;

/// Per key: FIFO of (sequence number, exclusive). A transaction holds a lock when no conflicting request is ahead of it.
#[derive(Default)]
pub(crate) struct LockManager {
    queues: BTreeMap<Key, VecDeque<(usize, bool)>>,
    waiting: BTreeMap<usize, usize>, // seq -> number of locks not yet granted
    granted: BTreeSet<(Key, usize)>,
    pub(crate) ready: Vec<usize>,
    pub(crate) had_to_wait: u64,
}
impl LockManager {
    /// MUST be called in sequence order, by one thread: this is the whole source of determinism and of deadlock freedom.
    pub(crate) fn request(&mut self, seq: usize, locks: &BTreeMap<Key, bool>) {
        self.waiting.insert(seq, locks.len());
        for (&k, &x) in locks {
            self.queues.entry(k).or_default().push_back((seq, x));
            self.grant(k);
        }
        if self.waiting.contains_key(&seq) {
            self.had_to_wait += 1;
        }
    }
    /// Grant the head of the queue; if it is shared, every consecutive shared request behind it too.
    fn grant(&mut self, k: Key) {
        let Some(q) = self.queues.get(&k) else { return };
        let mut now = vec![];
        for (i, &(seq, x)) in q.iter().enumerate() {
            if x && i > 0 {
                break;
            }
            now.push(seq);
            if x {
                break;
            }
        }
        for seq in now {
            if self.granted.insert((k, seq)) {
                let n = self.waiting.get_mut(&seq).unwrap();
                *n -= 1;
                if *n == 0 {
                    self.waiting.remove(&seq);
                    self.ready.push(seq);
                }
            }
        }
    }
    pub(crate) fn release(&mut self, seq: usize, locks: &BTreeMap<Key, bool>) {
        for &k in locks.keys() {
            let q = self.queues.get_mut(&k).unwrap();
            let pos = q.iter().position(|&(s, _)| s == seq).unwrap();
            q.remove(pos);
            self.granted.remove(&(k, seq));
            self.grant(k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(locks: &[(Key, bool)]) -> BTreeMap<Key, bool> {
        locks.iter().copied().collect()
    }

    #[test]
    fn shared_locks_are_granted_together_and_an_exclusive_one_waits() {
        let mut lm = LockManager::default();
        let (read, write) = (set(&[(1, false)]), set(&[(1, true)]));
        lm.request(0, &read);
        lm.request(1, &read);
        lm.request(2, &write);
        assert_eq!(
            lm.ready,
            vec![0, 1],
            "two readers at once; the writer queues behind them"
        );
        assert_eq!(lm.had_to_wait, 1);
        lm.release(0, &read);
        assert_eq!(
            lm.ready,
            vec![0, 1],
            "one reader is still ahead of the writer"
        );
        lm.release(1, &read);
        assert_eq!(lm.ready, vec![0, 1, 2]);
    }

    #[test]
    fn a_later_transaction_never_overtakes_an_earlier_conflicting_one() {
        let mut lm = LockManager::default();
        lm.request(0, &set(&[(1, true), (2, true)]));
        lm.request(1, &set(&[(2, true), (3, true)]));
        lm.request(2, &set(&[(3, true)]));
        assert_eq!(
            lm.ready,
            vec![0],
            "1 waits for 0 on key 2, and 2 waits for 1 on key 3"
        );
    }
}
