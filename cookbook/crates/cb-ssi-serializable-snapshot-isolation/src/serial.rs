//! A brute-force serializability oracle for small histories: is there ANY order of the committed transactions that, run one
//! after another against an empty database, returns exactly what each read returned? It is exponential, so it is the
//! referee for the checker on small histories, not a tool.

use std::collections::BTreeMap;

use crate::history::{Key, Op, TxnRecord, Val};

pub fn serializable(history: &[TxnRecord]) -> bool {
    let txns: Vec<&TxnRecord> = history.iter().filter(|t| t.ok).collect();
    assert!(txns.len() <= 12, "brute force is for small histories");
    fn go(txns: &[&TxnRecord], used: u32, state: &BTreeMap<Key, Vec<Val>>) -> bool {
        if used.count_ones() as usize == txns.len() {
            return true;
        }
        'next: for (i, t) in txns.iter().enumerate() {
            if used & (1 << i) != 0 {
                continue;
            }
            let mut s = state.clone();
            for op in &t.ops {
                match op {
                    Op::Append(k, v) => s.entry(*k).or_default().push(*v),
                    Op::Read(k, l) => {
                        if s.get(k).map(|x| x.as_slice()).unwrap_or(&[]) != l.as_slice() {
                            continue 'next;
                        }
                    }
                }
            }
            if go(txns, used | 1 << i, &s) {
                return true;
            }
        }
        false
    }
    go(&txns, 0, &BTreeMap::new())
}
