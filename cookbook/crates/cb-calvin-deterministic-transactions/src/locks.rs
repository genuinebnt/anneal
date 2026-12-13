//! A lock manager for one partition. Requests join a per-key FIFO queue; a request is granted when it is first, or when it is shared and
//! everything ahead of it is shared and granted. Nothing here is Calvin-specific: Calvin's rule is about the *order* of `request` calls.
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    S,
    X,
}

struct Entry {
    txn: usize,
    mode: Mode,
    granted: bool,
}

#[derive(Default)]
pub struct LockManager {
    queues: HashMap<u64, VecDeque<Entry>>,
    pub max_queue: usize,
}

impl LockManager {
    /// Queue a request. Returns true when it is granted at once.
    pub fn request(&mut self, txn: usize, key: u64, mode: Mode) -> bool {
        let q = self.queues.entry(key).or_default();
        let grant = q.iter().all(|e| e.granted && e.mode == Mode::S) && (q.is_empty() || mode == Mode::S);
        q.push_back(Entry { txn, mode, granted: grant });
        self.max_queue = self.max_queue.max(q.len());
        grant
    }

    /// Drop a transaction's request and return the transactions whose requests on this key were granted because of it.
    pub fn release(&mut self, txn: usize, key: u64) -> Vec<usize> {
        let q = self.queues.get_mut(&key).expect("releasing a lock nobody asked for");
        let at = q.iter().position(|e| e.txn == txn).expect("releasing a lock this transaction does not hold");
        assert!(q[at].granted, "releasing a lock that was never granted");
        q.remove(at);
        let mut newly = Vec::new();
        let mut all_shared = true;
        for (i, e) in q.iter_mut().enumerate() {
            let eligible = i == 0 || (all_shared && e.mode == Mode::S);
            if eligible && !e.granted {
                e.granted = true;
                newly.push(e.txn);
            }
            all_shared &= e.mode == Mode::S;
        }
        if q.is_empty() {
            self.queues.remove(&key);
        }
        newly
    }

    pub fn is_idle(&self) -> bool {
        self.queues.is_empty()
    }
}
