//! The decision, the three flavours of 2PC and the write-ahead log. A flavour answers three questions: must the
//! coordinator force its decision, must a participant force it, and is an ack needed before the coordinator may
//! forget? The log counts forced and lazy writes, because forces are the cost the flavours trade.

/// The three flavours of 2PC. They differ only in what is forced to the log and what is presumed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavour {
    Basic,
    PresumedAbort,
    PresumedCommit,
}

/// The outcome of a transaction.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dec {
    Commit,
    Abort,
}

impl Flavour {
    /// Does the decision need to be force-written at the COORDINATOR?
    pub fn coord_forces(self, d: Dec) -> bool {
        !(self == Flavour::PresumedAbort && d == Dec::Abort)
    }
    /// Does the PARTICIPANT force its decision record (the other case is a lazy write)?
    pub fn part_forces(self, d: Dec) -> bool {
        match self {
            Flavour::Basic => true,
            Flavour::PresumedAbort => d == Dec::Commit,
            Flavour::PresumedCommit => d == Dec::Abort,
        }
    }
    /// Is an acknowledgement needed before the coordinator may forget the transaction?
    pub fn needs_ack(self, d: Dec) -> bool {
        self.part_forces(d)
    }
    /// What the coordinator answers when it has no memory of the transaction.
    pub fn presumption(self) -> Dec {
        if self == Flavour::PresumedCommit {
            Dec::Commit
        } else {
            Dec::Abort
        }
    }
}

/// Durable write-ahead log. `force` is a synchronous disk write (the cost we count), `lazy` is piggy-backed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Rec {
    Collecting,
    Prepared,
    Decision(Dec),
    End,
}

#[derive(Default)]
pub(crate) struct Log {
    pub(crate) recs: Vec<Rec>,
    pub(crate) forced: u32,
    pub(crate) lazy: u32,
}

impl Log {
    pub(crate) fn force(&mut self, r: Rec) {
        self.recs.push(r);
        self.forced += 1;
    }
    pub(crate) fn lazy(&mut self, r: Rec) {
        self.recs.push(r);
        self.lazy += 1;
    }
    pub(crate) fn decision(&self) -> Option<Dec> {
        self.recs.iter().find_map(|r| {
            if let Rec::Decision(d) = r {
                Some(*d)
            } else {
                None
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_decision_is_read_back_from_the_log() {
        let mut log = Log::default();
        log.force(Rec::Prepared);
        assert_eq!(log.decision(), None, "prepared but not decided: in doubt");
        log.lazy(Rec::Decision(Dec::Abort));
        log.lazy(Rec::End);
        assert_eq!(log.decision(), Some(Dec::Abort));
        assert_eq!((log.forced, log.lazy), (1, 2));
    }
}
