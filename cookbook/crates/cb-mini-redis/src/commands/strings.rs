//! String commands: GET, SET with its options, INCR and friends, MGET, MSET, APPEND, GETRANGE.

use crate::engine::{Engine, R, Value, fr, int, norm_range, pi64, syntax, up};
use crate::protocol::{B, Frame};

impl Engine {
    pub(crate) fn c_get(&mut self, _: u64, a: &[B]) -> R {
        fr(match self.get_str(&a[1], false)? {
            Some(v) => Frame::bulk(&v[..]),
            None => Frame::Null,
        })
    }

    fn put_str(&mut self, key: &[u8], val: B, keep_ttl: bool, exp: Option<u64>) {
        self.map.insert(key.to_vec(), Value::Str(val));
        if !keep_ttl {
            self.expires.remove(key);
        }
        if let Some(t) = exp {
            self.expires.set(key, t);
        }
        self.touch(key);
    }

    pub(crate) fn c_set(&mut self, _: u64, a: &[B]) -> R {
        let (mut nx, mut xx, mut keep, mut exp) = (false, false, false, None::<u64>);
        let mut i = 3;
        while i < a.len() {
            match up(&a[i]).as_str() {
                "NX" => nx = true,
                "XX" => xx = true,
                "KEEPTTL" => keep = true,
                o @ ("EX" | "PX" | "EXAT" | "PXAT") => {
                    i += 1;
                    let n = pi64(a.get(i).ok_or_else(syntax)?)?;
                    let bad = || Frame::err("ERR invalid expire time in 'set' command");
                    if n <= 0 {
                        return Err(bad());
                    }
                    let ms = match o {
                        "EX" => n
                            .checked_mul(1000)
                            .and_then(|x| x.checked_add(self.now as i64)),
                        "PX" => n.checked_add(self.now as i64),
                        "EXAT" => n.checked_mul(1000),
                        _ => Some(n),
                    };
                    if exp.replace(ms.ok_or_else(bad)? as u64).is_some() {
                        return Err(syntax());
                    }
                }
                _ => return Err(syntax()),
            }
            i += 1;
        }
        if (nx && xx) || (keep && exp.is_some()) {
            return Err(syntax());
        }
        self.expire_if_needed(&a[1]);
        let exists = self.map.contains_key(&a[1]);
        if (nx && exists) || (xx && !exists) {
            return fr(Frame::Null);
        }
        self.put_str(&a[1], a[2].clone(), keep, exp);
        if let Some(t) = exp {
            self.propagate(vec![
                b"SET".to_vec(),
                a[1].clone(),
                a[2].clone(),
                b"PXAT".to_vec(),
                t.to_string().into_bytes(),
            ]);
        }
        fr(Frame::ok())
    }

    pub(crate) fn c_setnx(&mut self, _: u64, a: &[B]) -> R {
        self.expire_if_needed(&a[1]);
        if self.map.contains_key(&a[1]) {
            return int(0);
        }
        self.put_str(&a[1], a[2].clone(), false, None);
        int(1)
    }

    pub(crate) fn c_setex(&mut self, _: u64, a: &[B]) -> R {
        let n = pi64(&a[2])?;
        let at = n
            .checked_mul(1000)
            .and_then(|x| x.checked_add(self.now as i64))
            .filter(|_| n > 0);
        let at = at.ok_or_else(|| Frame::err("ERR invalid expire time in 'setex' command"))? as u64;
        self.expire_if_needed(&a[1]);
        self.put_str(&a[1], a[3].clone(), false, Some(at));
        self.propagate(vec![
            b"SET".to_vec(),
            a[1].clone(),
            a[3].clone(),
            b"PXAT".to_vec(),
            at.to_string().into_bytes(),
        ]);
        fr(Frame::ok())
    }

    pub(crate) fn c_getset(&mut self, _: u64, a: &[B]) -> R {
        let old = self.get_str(&a[1], false)?.map(|v| v.clone());
        self.put_str(&a[1], a[2].clone(), false, None);
        fr(old.map_or(Frame::Null, Frame::Bulk))
    }

    pub(crate) fn c_append(&mut self, _: u64, a: &[B]) -> R {
        let v = self.get_str(&a[1], true)?.unwrap();
        v.extend_from_slice(&a[2]);
        let n = v.len();
        self.touch(&a[1]);
        int(n as i64)
    }

    pub(crate) fn c_strlen(&mut self, _: u64, a: &[B]) -> R {
        int(self.get_str(&a[1], false)?.map_or(0, |v| v.len()) as i64)
    }

    fn incr_by(&mut self, key: &[u8], d: i64) -> R {
        let cur = match self.get_str(key, false)? {
            Some(v) => pi64(v)?,
            None => 0,
        };
        let n = cur
            .checked_add(d)
            .ok_or_else(|| Frame::err("ERR increment or decrement would overflow"))?;
        self.map
            .insert(key.to_vec(), Value::Str(n.to_string().into_bytes())); // TTL is kept: only the value changes
        self.touch(key);
        int(n)
    }
    pub(crate) fn c_incr(&mut self, _: u64, a: &[B]) -> R {
        self.incr_by(&a[1], 1)
    }
    pub(crate) fn c_decr(&mut self, _: u64, a: &[B]) -> R {
        self.incr_by(&a[1], -1)
    }
    pub(crate) fn c_incrby(&mut self, _: u64, a: &[B]) -> R {
        self.incr_by(&a[1], pi64(&a[2])?)
    }
    pub(crate) fn c_decrby(&mut self, _: u64, a: &[B]) -> R {
        let d = pi64(&a[2])?
            .checked_neg()
            .ok_or_else(|| Frame::err("ERR decrement would overflow"))?;
        self.incr_by(&a[1], d)
    }

    pub(crate) fn c_mget(&mut self, _: u64, a: &[B]) -> R {
        let items = a[1..].iter().map(|k| match self.get_str(k, false) {
            Ok(Some(v)) => Frame::bulk(&v[..]),
            _ => Frame::Null, // MGET answers nil for wrong-typed keys instead of failing
        });
        fr(Frame::Array(items.collect()))
    }

    pub(crate) fn c_mset(&mut self, _: u64, a: &[B]) -> R {
        if a.len() % 2 != 1 {
            return Err(Frame::err(
                "ERR wrong number of arguments for 'mset' command",
            ));
        }
        for kv in a[1..].chunks(2) {
            self.expire_if_needed(&kv[0]);
            self.put_str(&kv[0], kv[1].clone(), false, None);
        }
        fr(Frame::ok())
    }

    pub(crate) fn c_getrange(&mut self, _: u64, a: &[B]) -> R {
        let (s, e) = (pi64(&a[2])?, pi64(&a[3])?);
        let v = self.get_str(&a[1], false)?.cloned().unwrap_or_default();
        fr(Frame::Bulk(
            norm_range(s, e, v.len()).map_or(vec![], |(s, e)| v[s..=e].to_vec()),
        ))
    }
}
