//! What a test client observed: the only input the anomaly checker gets. Values are lists that transactions append to
//! ("list-append" workload, as in Jepsen's Elle): a read returns the whole list, so the read reveals which appends came before.

pub type Key = u64;
pub type Val = u64;
pub type TxId = usize;

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Append(Key, Val),
    Read(Key, Vec<Val>),
}

#[derive(Clone, Debug)]
pub struct TxnRecord {
    pub id: TxId,
    /// Committed (`true`) or aborted (`false`). Aborted transactions matter: reading their writes is anomaly G1a.
    pub ok: bool,
    pub ops: Vec<Op>,
}
