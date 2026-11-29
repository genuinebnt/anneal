//! Set commands: SADD, SREM, SMEMBERS, SISMEMBER, SCARD, and SINTER, SUNION and SDIFF over several keys.

use crate::engine::{Engine, R, fr, int};
use crate::protocol::{B, Frame};

impl Engine {
    pub(crate) fn c_sadd(&mut self, _: u64, a: &[B]) -> R {
        let s = self.get_set(&a[1], true)?.unwrap();
        let n = a[2..].iter().filter(|m| s.insert((*m).clone())).count();
        self.after_write(&a[1]);
        int(n as i64)
    }
    pub(crate) fn c_srem(&mut self, _: u64, a: &[B]) -> R {
        let Some(s) = self.get_set(&a[1], false)? else {
            return int(0);
        };
        let n = a[2..].iter().filter(|m| s.remove(m.as_slice())).count();
        if n > 0 {
            self.after_write(&a[1]);
        }
        int(n as i64)
    }
    pub(crate) fn c_smembers(&mut self, _: u64, a: &[B]) -> R {
        fr(Frame::bulks(
            self.get_set(&a[1], false)?
                .map(|s| s.iter().cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
        ))
    }
    pub(crate) fn c_sismember(&mut self, _: u64, a: &[B]) -> R {
        int(self
            .get_set(&a[1], false)?
            .is_some_and(|s| s.contains(&a[2])) as i64)
    }
    pub(crate) fn c_scard(&mut self, _: u64, a: &[B]) -> R {
        int(self.get_set(&a[1], false)?.map_or(0, |s| s.len()) as i64)
    }
    fn set_op(&mut self, a: &[B], op: u8) -> R {
        let mut sets = Vec::new();
        for k in &a[1..] {
            sets.push(self.get_set(k, false)?.cloned().unwrap_or_default());
        }
        let mut it = sets.into_iter();
        let first = it.next().unwrap();
        let res = it.fold(first, |acc, s| match op {
            b'i' => acc.intersection(&s).cloned().collect(),
            b'u' => acc.union(&s).cloned().collect(),
            _ => acc.difference(&s).cloned().collect(),
        });
        fr(Frame::bulks(res))
    }
    pub(crate) fn c_sinter(&mut self, _: u64, a: &[B]) -> R {
        self.set_op(a, b'i')
    }
    pub(crate) fn c_sunion(&mut self, _: u64, a: &[B]) -> R {
        self.set_op(a, b'u')
    }
    pub(crate) fn c_sdiff(&mut self, _: u64, a: &[B]) -> R {
        self.set_op(a, b'd')
    }
}
