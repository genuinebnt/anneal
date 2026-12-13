//! The record id `Rid = (page, slot)`, and the records a slot can hold: Inline data, a Forward pointer to data that
//! moved, the (len, first page) of an Overflow chain, or Moved data. Every record is at least 9 bytes, so a pointer can
//! always overwrite it.

use crate::page::MIN_REC;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Rid {
    pub(crate) page: u32,
    pub(crate) slot: u16,
}

pub(crate) enum Rec {
    Inline(Vec<u8>),
    Forward(Rid),
    Overflow { len: usize, first: u32 },
    Moved(Vec<u8>),
}

pub(crate) fn pad(mut v: Vec<u8>) -> Vec<u8> {
    if v.len() < MIN_REC {
        v.resize(MIN_REC, 0);
    }
    v
}
pub(crate) fn enc_data(tag: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    v.extend_from_slice(&(data.len() as u16).to_le_bytes());
    v.extend_from_slice(data);
    pad(v)
}
pub(crate) fn enc_forward(r: Rid) -> Vec<u8> {
    let mut v = vec![1];
    v.extend_from_slice(&r.page.to_le_bytes());
    v.extend_from_slice(&r.slot.to_le_bytes());
    pad(v)
}
pub(crate) fn enc_overflow(len: usize, first: u32) -> Vec<u8> {
    let mut v = vec![2];
    v.extend_from_slice(&(len as u32).to_le_bytes());
    v.extend_from_slice(&first.to_le_bytes());
    v
}
pub(crate) fn decode(b: &[u8]) -> Rec {
    let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let data = || {
        let n = u16::from_le_bytes([b[1], b[2]]) as usize;
        b[3..3 + n].to_vec()
    };
    match b[0] {
        0 => Rec::Inline(data()),
        1 => Rec::Forward(Rid {
            page: u32_at(1),
            slot: u16::from_le_bytes([b[5], b[6]]),
        }),
        2 => Rec::Overflow {
            len: u32_at(1) as usize,
            first: u32_at(5),
        },
        3 => Rec::Moved(data()),
        t => panic!("bad record tag {t}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_record_can_be_overwritten_by_a_pointer() {
        let small = enc_data(0, b"");
        let fwd = enc_forward(Rid { page: 7, slot: 3 });
        assert_eq!(small.len(), MIN_REC);
        assert!(fwd.len() <= small.len() && enc_overflow(1, 2).len() <= small.len());
    }

    #[test]
    fn records_decode_to_what_was_encoded() {
        assert!(matches!(decode(&enc_data(0, b"abc")), Rec::Inline(d) if d == b"abc"));
        assert!(matches!(decode(&enc_data(3, b"xy")), Rec::Moved(d) if d == b"xy"));
        let r = Rid {
            page: 70_000,
            slot: 513,
        };
        assert!(matches!(decode(&enc_forward(r)), Rec::Forward(t) if t == r));
        assert!(matches!(
            decode(&enc_overflow(1300, 9)),
            Rec::Overflow {
                len: 1300,
                first: 9
            }
        ));
    }
}
