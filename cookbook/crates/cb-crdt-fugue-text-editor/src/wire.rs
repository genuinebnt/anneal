//! The wire form: one op per character against run-length runs and delete ranges, with varint encoding to count the
//! bytes. Run batching is lossless (`expand_run` gives the ops back).

use crate::engine::{Id, Op, Rep};

struct Wb(Vec<u8>);
impl Wb {
    fn u(&mut self, mut v: u64) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.0.push(b);
                return;
            }
            self.0.push(b | 0x80);
        }
    }
    fn id(&mut self, i: Id) {
        self.u(if i.0 == u32::MAX { 0 } else { i.0 as u64 + 1 });
        self.u(i.1);
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    id: Id,
    a: Id,
    b: Id,
    side: u8,
    text: String,
}
/// Merge consecutive inserts by one author into runs: each char i+1 must be the right child of char i with the next counter.
pub(crate) fn batch_runs(ops: &[Op]) -> Vec<Run> {
    let mut runs: Vec<Run> = vec![];
    for op in ops {
        if let Op::Ins { id, a, b, side, ch } = op {
            if let Some(r) = runs.last_mut() {
                let prev = (r.id.0, r.id.1 + r.text.chars().count() as u64 - 1);
                if *id == (prev.0, prev.1 + 1) && *a == prev && *side == 1 && *b == r.b {
                    r.text.push(*ch);
                    continue;
                }
            }
            runs.push(Run {
                id: *id,
                a: *a,
                b: *b,
                side: *side,
                text: ch.to_string(),
            });
        }
    }
    runs
}
pub(crate) fn expand_run(r: &Run) -> Vec<Op> {
    r.text
        .chars()
        .enumerate()
        .map(|(k, ch)| {
            let id = (r.id.0, r.id.1 + k as u64);
            if k == 0 {
                Op::Ins {
                    id,
                    a: r.a,
                    b: r.b,
                    side: r.side,
                    ch,
                }
            } else {
                Op::Ins {
                    id,
                    a: (r.id.0, id.1 - 1),
                    b: r.b,
                    side: 1,
                    ch,
                }
            }
        })
        .collect()
}
/// Deleted ids -> (replica, first counter, length) ranges.
pub(crate) fn compact_deletes(ids: &[Id]) -> Vec<(Rep, u64, u64)> {
    let mut v = ids.to_vec();
    v.sort();
    let mut out: Vec<(Rep, u64, u64)> = vec![];
    for (r, c) in v {
        match out.last_mut() {
            Some(l) if l.0 == r && l.1 + l.2 == c => l.2 += 1,
            _ => out.push((r, c, 1)),
        }
    }
    out
}
pub(crate) fn naive_bytes(ops: &[Op]) -> usize {
    let mut w = Wb(vec![]);
    for op in ops {
        match op {
            Op::Ins {
                id, a, side, ch, ..
            } => {
                w.0.push(1);
                w.id(*id);
                w.id(*a);
                w.0.push(*side);
                w.0.extend_from_slice(ch.to_string().as_bytes());
            }
            Op::Del { target } => {
                w.0.push(2);
                w.id(*target);
            }
        }
    }
    w.0.len()
}
pub(crate) fn rle_bytes(ops: &[Op]) -> usize {
    let mut w = Wb(vec![]);
    // inserts and deletes are batched separately; deletes as ranges
    for r in batch_runs(ops) {
        w.0.push(1);
        w.id(r.id);
        w.id(r.a);
        w.0.push(r.side);
        w.u(r.text.len() as u64);
        w.0.extend_from_slice(r.text.as_bytes());
    }
    let dels: Vec<Id> = ops
        .iter()
        .filter_map(|o| {
            if let Op::Del { target } = o {
                Some(*target)
            } else {
                None
            }
        })
        .collect();
    for (r, c, l) in compact_deletes(&dels) {
        w.0.push(2);
        w.id((r, c));
        w.u(l);
    }
    w.0.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::fugue::FugueDoc;

    #[test]
    fn a_typed_word_is_one_run_and_expands_back_to_the_same_ops() {
        let mut d = FugueDoc::default();
        let ops: Vec<Op> = "hello"
            .chars()
            .enumerate()
            .map(|(k, ch)| d.local_insert((1, k as u64 + 1), k, ch))
            .collect();
        let runs = batch_runs(&ops);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "hello");
        assert_eq!(expand_run(&runs[0]), ops);
        assert!(rle_bytes(&ops) < naive_bytes(&ops));
    }

    #[test]
    fn deletes_compact_into_ranges_per_replica() {
        assert_eq!(
            compact_deletes(&[(2, 3), (1, 1), (1, 2), (2, 4)]),
            vec![(1, 1, 2), (2, 3, 2)]
        );
        assert_eq!(compact_deletes(&[]), vec![]);
    }
}
