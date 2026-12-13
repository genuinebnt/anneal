//! The sequencing layer. Clients submit to a sequencer; at the end of each epoch the sequencers' batches are merged into the global log.
//! Replicating that log is the one place Calvin needs consensus (Paxos in the paper); here the log is a vector every replica reads, and the
//! recipe does not implement the agreement protocol.
use crate::txn::Txn;

#[derive(Default)]
pub struct Calvin {
    /// the transactions each sequencer has accepted in the open epoch, in arrival order
    pub sequencers: Vec<Vec<Txn>>,
    /// the global order: epoch 0's transactions, then epoch 1's, and so on
    pub log: Vec<Txn>,
    /// where each sealed epoch ends in `log`
    pub ends: Vec<usize>,
}

impl Calvin {
    pub fn new(sequencers: usize) -> Calvin {
        Calvin { sequencers: vec![Vec::new(); sequencers], log: Vec::new(), ends: Vec::new() }
    }

    pub fn submit(&mut self, sequencer: usize, t: Txn) {
        self.sequencers[sequencer].push(t);
    }

    /// Close the epoch: concatenate the sequencers' batches in sequencer order. Any fixed rule works; what matters is that it is one rule
    /// and that it is written down once, in the log.
    pub fn seal_epoch(&mut self) -> usize {
        let mut n = 0;
        for s in &mut self.sequencers {
            n += s.len();
            self.log.append(s);
        }
        self.ends.push(self.log.len());
        n
    }

    pub fn epochs(&self) -> usize {
        self.ends.len()
    }

    pub fn epoch(&self, i: usize) -> &[Txn] {
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.log[from..self.ends[i]]
    }
}
