//! The snapshot's binary format: LEB128 varints, ids, optional ids, length-prefixed strings and HLC stamps, a reader
//! that refuses truncated or overlong input, and the FNV checksum.

use crate::ids::{Id, Res};
use crate::registers::Hlc;

pub(crate) struct W(pub(crate) Vec<u8>);
impl W {
    pub(crate) fn u(&mut self, mut v: u64) {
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
    pub(crate) fn id(&mut self, i: Id) {
        self.u(i.0 as u64);
        self.u(i.1);
    }
    pub(crate) fn opt(&mut self, i: Option<Id>) {
        match i {
            Some(i) => {
                self.u(1);
                self.id(i)
            }
            None => self.u(0),
        }
    }
    pub(crate) fn s(&mut self, s: &str) {
        self.u(s.len() as u64);
        self.0.extend_from_slice(s.as_bytes());
    }
    pub(crate) fn hlc(&mut self, h: Hlc) {
        self.u(h.wall);
        self.u(h.logical as u64);
        self.u(h.rep as u64);
    }
}
pub(crate) struct R<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) p: usize,
}
impl R<'_> {
    pub(crate) fn u(&mut self) -> Res<u64> {
        let (mut v, mut sh) = (0u64, 0);
        loop {
            let b = *self.b.get(self.p).ok_or("truncated varint")?;
            self.p += 1;
            if sh > 63 {
                return Err("varint overflow".into());
            }
            v |= ((b & 0x7f) as u64) << sh;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            sh += 7;
        }
    }
    pub(crate) fn id(&mut self) -> Res<Id> {
        Ok((self.u()? as u32, self.u()?))
    }
    pub(crate) fn opt(&mut self) -> Res<Option<Id>> {
        Ok(if self.u()? == 1 {
            Some(self.id()?)
        } else {
            None
        })
    }
    pub(crate) fn s(&mut self) -> Res<String> {
        let n = self.u()? as usize;
        let end = self
            .p
            .checked_add(n)
            .filter(|e| *e <= self.b.len())
            .ok_or("truncated string")?;
        let s = std::str::from_utf8(&self.b[self.p..end])
            .map_err(|e| e.to_string())?
            .to_string();
        self.p = end;
        Ok(s)
    }
    pub(crate) fn hlc(&mut self) -> Res<Hlc> {
        Ok(Hlc {
            wall: self.u()?,
            logical: self.u()? as u32,
            rep: self.u()? as u32,
        })
    }
}
pub(crate) fn fnv(b: &[u8]) -> u32 {
    b.iter().fold(0x811c_9dc5u32, |h, x| {
        (h ^ *x as u32).wrapping_mul(16_777_619)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_through_the_format() {
        let mut w = W(vec![]);
        w.u(0);
        w.u(127);
        w.u(128);
        w.u(u64::MAX);
        w.id((7, 300));
        w.opt(None);
        w.opt(Some((1, 2)));
        w.s("grüße");
        w.hlc(Hlc {
            wall: 99,
            logical: 3,
            rep: 2,
        });
        assert_eq!(
            &w.0[1..4],
            [0x7f, 0x80, 0x01],
            "LEB128: 127 is one byte, 128 is two"
        );
        let mut r = R { b: &w.0, p: 0 };
        assert_eq!(
            [r.u(), r.u(), r.u(), r.u()],
            [Ok(0), Ok(127), Ok(128), Ok(u64::MAX)]
        );
        assert_eq!(r.id(), Ok((7, 300)));
        assert_eq!((r.opt(), r.opt()), (Ok(None), Ok(Some((1, 2)))));
        assert_eq!(r.s().as_deref(), Ok("grüße"));
        assert_eq!(
            r.hlc(),
            Ok(Hlc {
                wall: 99,
                logical: 3,
                rep: 2
            })
        );
        assert_eq!(r.p, w.0.len());
    }

    #[test]
    fn short_or_overlong_input_is_an_error_not_a_panic() {
        assert!(R { b: &[0x80], p: 0 }.u().is_err(), "a varint cut short");
        assert!(
            R {
                b: &[0xff; 11],
                p: 0
            }
            .u()
            .is_err(),
            "a varint past 64 bits"
        );
        assert!(
            R {
                b: &[5, b'a'],
                p: 0
            }
            .s()
            .is_err(),
            "a string longer than the input"
        );
        assert!(
            R {
                b: &[1, 0xff],
                p: 0
            }
            .s()
            .is_err(),
            "a string that is not UTF-8"
        );
    }

    #[test]
    fn the_checksum_sees_a_flipped_bit() {
        assert_eq!(fnv(b""), 0x811c_9dc5);
        assert_ne!(fnv(b"todo"), fnv(b"tOdo"));
    }
}
