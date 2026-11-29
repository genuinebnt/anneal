//! Commands on keys of any type: DEL, EXISTS, the TTL family, TYPE, KEYS, RENAME, SCAN, DBSIZE, FLUSHALL.
//! SCAN's cursor is simply the last key it returned. The keyspace is a BTreeMap, so the next call starts after it.

use std::ops::Bound;

use crate::engine::{Engine, R, fr, int, pi64, syntax, up};
use crate::glob::Glob;
use crate::protocol::{B, Frame, hex, unhex};

impl Engine {
    pub(crate) fn c_del(&mut self, _: u64, a: &[B]) -> R {
        let mut n = 0;
        for k in &a[1..] {
            self.expire_if_needed(k);
            if self.map.remove(k.as_slice()).is_some() {
                self.expires.remove(k);
                self.touch(k);
                n += 1;
            }
        }
        int(n)
    }

    pub(crate) fn c_exists(&mut self, _: u64, a: &[B]) -> R {
        let mut n = 0;
        for k in &a[1..] {
            self.expire_if_needed(k);
            n += self.map.contains_key(k.as_slice()) as i64;
        }
        int(n)
    }

    pub(crate) fn c_expire(&mut self, _: u64, a: &[B]) -> R {
        let at = pi64(&a[2])?
            .checked_mul(1000)
            .and_then(|x| x.checked_add(self.now as i64));
        self.set_expire_at(
            &a[1],
            at.ok_or_else(|| Frame::err("ERR invalid expire time in 'expire' command"))?,
        )
    }
    pub(crate) fn c_pexpire(&mut self, _: u64, a: &[B]) -> R {
        let at = pi64(&a[2])?.checked_add(self.now as i64);
        self.set_expire_at(
            &a[1],
            at.ok_or_else(|| Frame::err("ERR invalid expire time in 'pexpire' command"))?,
        )
    }
    pub(crate) fn c_pexpireat(&mut self, _: u64, a: &[B]) -> R {
        self.set_expire_at(&a[1], pi64(&a[2])?)
    }

    /// -2 no such key, -1 no TTL, else remaining milliseconds
    fn pttl(&mut self, key: &[u8]) -> i64 {
        self.expire_if_needed(key);
        match (self.map.contains_key(key), self.expires.get(key)) {
            (false, _) => -2,
            (true, None) => -1,
            (true, Some(t)) => (t - self.now) as i64,
        }
    }
    pub(crate) fn c_ttl(&mut self, _: u64, a: &[B]) -> R {
        let ms = self.pttl(&a[1]);
        int(if ms < 0 { ms } else { (ms + 500) / 1000 })
    }
    pub(crate) fn c_pttl(&mut self, _: u64, a: &[B]) -> R {
        int(self.pttl(&a[1]))
    }

    pub(crate) fn c_persist(&mut self, _: u64, a: &[B]) -> R {
        self.expire_if_needed(&a[1]);
        if self.expires.remove(&a[1]) {
            self.touch(&a[1]);
            return int(1);
        }
        int(0)
    }

    pub(crate) fn c_type(&mut self, _: u64, a: &[B]) -> R {
        self.expire_if_needed(&a[1]);
        fr(Frame::Simple(
            self.map.get(&a[1]).map_or("none", |v| v.type_name()).into(),
        ))
    }

    pub(crate) fn c_keys(&mut self, _: u64, a: &[B]) -> R {
        let g = Glob::new(&a[1]);
        let now = self.now;
        let live = |k: &B| !self.expires.get(k).is_some_and(|t| t <= now) && g.is_match(k);
        fr(Frame::bulks(self.map.keys().filter(|k| live(k)).cloned()))
    }

    pub(crate) fn c_rename(&mut self, _: u64, a: &[B]) -> R {
        self.expire_if_needed(&a[1]);
        self.expire_if_needed(&a[2]);
        let ttl = self.expires.get(&a[1]);
        let Some(v) = self.map.remove(&a[1]) else {
            return Err(Frame::err("ERR no such key"));
        };
        self.expires.remove(&a[1]);
        self.touch(&a[1]);
        self.map.insert(a[2].clone(), v);
        self.expires.remove(&a[2]);
        if let Some(t) = ttl {
            self.expires.set(&a[2], t);
        }
        self.touch(&a[2]);
        if self.waiters.contains_key(&a[2]) {
            self.ready.push_back(a[2].clone());
        }
        fr(Frame::ok())
    }

    /// SCAN: the cursor is "1" + hex(last key examined); "0" starts and ends. Because the keyspace is ordered, a key
    /// that exists for the whole iteration is returned exactly once (Redis' hash-table cursor may repeat keys).
    pub(crate) fn c_scan(&mut self, _: u64, a: &[B]) -> R {
        let after = match a[1].as_slice() {
            b"0" => None,
            [b'1', rest @ ..] => Some(unhex(rest).ok_or_else(|| Frame::err("ERR invalid cursor"))?),
            _ => return Err(Frame::err("ERR invalid cursor")),
        };
        let (mut count, mut pat, mut i) = (10usize, None, 2);
        while i < a.len() {
            let v = a.get(i + 1).ok_or_else(syntax)?;
            match up(&a[i]).as_str() {
                "COUNT" => count = pi64(v)?.clamp(1, 100_000) as usize,
                "MATCH" => pat = Some(Glob::new(v)),
                _ => return Err(syntax()),
            }
            i += 2;
        }
        let lo = after.as_deref().map_or(Bound::Unbounded, Bound::Excluded);
        let (mut out, mut last, mut seen) = (vec![], None, 0);
        for (k, _) in self.map.range::<[u8], _>((lo, Bound::Unbounded)) {
            if seen == count {
                break;
            }
            seen += 1;
            last = Some(k.clone());
            if !self.expires.get(k).is_some_and(|t| t <= self.now)
                && pat.as_ref().is_none_or(|g| g.is_match(k))
            {
                out.push(k.clone());
            }
        }
        let more = last.as_ref().is_some_and(|l| {
            self.map
                .range::<[u8], _>((Bound::Excluded(l.as_slice()), Bound::Unbounded))
                .next()
                .is_some()
        });
        let cursor = match (more, last) {
            (true, Some(l)) => format!("1{}", hex(&l)),
            _ => "0".into(),
        };
        fr(Frame::Array(vec![Frame::bulk(cursor), Frame::bulks(out)]))
    }

    pub(crate) fn c_dbsize(&mut self, _: u64, _: &[B]) -> R {
        int(self.map.len() as i64) // like Redis: counts keys that expired but were not reclaimed yet
    }

    pub(crate) fn c_flushall(&mut self, _: u64, _: &[B]) -> R {
        self.map.clear();
        self.expires.clear();
        self.dirty += 1;
        let all: Vec<u64> = self.watchers.values().flatten().copied().collect();
        self.dirty_clients.extend(all);
        fr(Frame::ok())
    }
}
