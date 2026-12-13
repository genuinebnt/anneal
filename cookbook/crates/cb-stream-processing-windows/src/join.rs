//! The stream-stream interval join: pair (a, b) with equal key and `b.ts - a.ts` in `[lo, hi]`. Each side is
//! buffered, and the watermark evicts what no future record can match.

use std::collections::BTreeMap;

use crate::model::{Operator, Out, Rec};

#[derive(Clone)]
pub(crate) struct JoinOp {
    lo: i64,
    hi: i64,                                  // match iff b.ts - a.ts in [lo, hi]
    buf: [BTreeMap<(u32, i64, u32), Rec>; 2], // per side: (key, ts, id)
}
impl JoinOp {
    pub(crate) fn new(lo: i64, hi: i64) -> Self {
        assert!(lo <= hi);
        JoinOp {
            lo,
            hi,
            buf: [BTreeMap::new(), BTreeMap::new()],
        }
    }
}
impl Operator for JoinOp {
    fn on_record(&mut self, r: Rec, w: i64, out: &mut Vec<Out>) {
        if r.ts <= w {
            out.push(Out::LateRecord { id: r.id });
            return;
        }
        let side = r.stream as usize;
        // the time range on the OTHER side that matches r
        let (from, to) = if side == 0 {
            (r.ts + self.lo, r.ts + self.hi)
        } else {
            (r.ts - self.hi, r.ts - self.lo)
        };
        for (_, o) in self.buf[1 - side].range((r.key, from, 0)..=(r.key, to, u32::MAX)) {
            let (a, b) = if side == 0 {
                (r.id, o.id)
            } else {
                (o.id, r.id)
            };
            out.push(Out::Joined { a, b });
        }
        self.buf[side].insert((r.key, r.ts, r.id), r);
    }
    fn on_watermark(&mut self, w: i64, _out: &mut Vec<Out>) {
        let (lo, hi) = (self.lo, self.hi);
        self.buf[0].retain(|_, a| a.ts.saturating_add(hi) > w); // a future b has ts > w; it matches a only if ts <= a.ts+hi
        self.buf[1].retain(|_, b| b.ts.saturating_sub(lo) > w); // a future a has ts > w; it matches b only if ts <= b.ts-lo
    }
    fn state_size(&self) -> usize {
        self.buf[0].len() + self.buf[1].len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: u32, stream: u8, ts: i64) -> Rec {
        Rec {
            id,
            stream,
            key: 1,
            ts,
            val: 0,
        }
    }

    #[test]
    fn pairs_match_whichever_side_arrives_first() {
        // b.ts - a.ts must lie in [0, 5]
        let mut op = JoinOp::new(0, 5);
        let mut out = vec![];
        op.on_record(rec(1, 0, 10), i64::MIN, &mut out); // a at 10
        op.on_record(rec(2, 1, 15), i64::MIN, &mut out); // b at 15: matches a(10)
        op.on_record(rec(3, 1, 16), i64::MIN, &mut out); // b at 16: too far from a(10)
        op.on_record(rec(4, 0, 12), i64::MIN, &mut out); // a at 12: matches b(15) and b(16)
        assert_eq!(
            out,
            vec![
                Out::Joined { a: 1, b: 2 },
                Out::Joined { a: 4, b: 2 },
                Out::Joined { a: 4, b: 3 },
            ]
        );
    }

    #[test]
    fn the_watermark_evicts_what_no_future_record_can_match_and_rejects_late_ones() {
        let mut op = JoinOp::new(0, 5);
        let mut out = vec![];
        op.on_record(rec(1, 0, 10), i64::MIN, &mut out);
        op.on_watermark(14, &mut out);
        assert_eq!(op.state_size(), 1, "a b at 15 could still match a(10)");
        op.on_watermark(15, &mut out);
        assert_eq!(op.state_size(), 0, "every future b has ts > 15");
        op.on_record(rec(2, 1, 15), 15, &mut out);
        assert_eq!(out, vec![Out::LateRecord { id: 2 }]);
    }
}
