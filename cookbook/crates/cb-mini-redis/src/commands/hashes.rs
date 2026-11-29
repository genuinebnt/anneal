//! Hash commands: HSET, HGET, HDEL, HGETALL, HINCRBY and the rest. Replies are sorted by field (Redis: unspecified).

use crate::engine::{Engine, R, fr, int, pi64};
use crate::protocol::{B, Frame, parse_dec};

impl Engine {
    pub(crate) fn c_hset(&mut self, _: u64, a: &[B]) -> R {
        if !a.len().is_multiple_of(2) {
            return Err(Frame::err(
                "ERR wrong number of arguments for 'hset' command",
            ));
        }
        let h = self.get_hash(&a[1], true)?.unwrap();
        let added = a[2..]
            .chunks(2)
            .filter(|kv| h.insert(kv[0].clone(), kv[1].clone()).is_none())
            .count();
        self.after_write(&a[1]);
        int(added as i64)
    }
    pub(crate) fn c_hget(&mut self, _: u64, a: &[B]) -> R {
        fr(self
            .get_hash(&a[1], false)?
            .and_then(|h| h.get(&a[2]))
            .map_or(Frame::Null, Frame::bulk))
    }
    pub(crate) fn c_hdel(&mut self, _: u64, a: &[B]) -> R {
        let Some(h) = self.get_hash(&a[1], false)? else {
            return int(0);
        };
        let n = a[2..]
            .iter()
            .filter(|f| h.remove(f.as_slice()).is_some())
            .count();
        if n > 0 {
            self.after_write(&a[1]);
        }
        int(n as i64)
    }
    pub(crate) fn c_hgetall(&mut self, _: u64, a: &[B]) -> R {
        let Some(h) = self.get_hash(&a[1], false)? else {
            return fr(Frame::Array(vec![]));
        };
        fr(Frame::bulks(
            h.iter()
                .flat_map(|(k, v)| [k.clone(), v.clone()])
                .collect::<Vec<_>>(),
        ))
    }
    pub(crate) fn c_hincrby(&mut self, _: u64, a: &[B]) -> R {
        let d = pi64(&a[3])?;
        let cur = match self.get_hash(&a[1], false)?.and_then(|h| h.get(&a[2])) {
            Some(v) => {
                parse_dec(v).ok_or_else(|| Frame::err("ERR hash value is not an integer"))?
            }
            None => 0,
        };
        let n = cur
            .checked_add(d)
            .ok_or_else(|| Frame::err("ERR increment or decrement would overflow"))?;
        self.get_hash(&a[1], true)?
            .unwrap()
            .insert(a[2].clone(), n.to_string().into_bytes());
        self.after_write(&a[1]);
        int(n)
    }
    pub(crate) fn c_hlen(&mut self, _: u64, a: &[B]) -> R {
        int(self.get_hash(&a[1], false)?.map_or(0, |h| h.len()) as i64)
    }
    pub(crate) fn c_hexists(&mut self, _: u64, a: &[B]) -> R {
        int(self
            .get_hash(&a[1], false)?
            .is_some_and(|h| h.contains_key(&a[2])) as i64)
    }
    pub(crate) fn c_hkeys(&mut self, _: u64, a: &[B]) -> R {
        fr(Frame::bulks(
            self.get_hash(&a[1], false)?
                .map(|h| h.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
        ))
    }
    pub(crate) fn c_hvals(&mut self, _: u64, a: &[B]) -> R {
        fr(Frame::bulks(
            self.get_hash(&a[1], false)?
                .map(|h| h.values().cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
        ))
    }
}
