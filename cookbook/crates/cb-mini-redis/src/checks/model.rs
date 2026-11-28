//! The reference model. A deliberately naive second implementation, with plain std collections and integer
//! scores. If the server and the model disagree on any of 120k random commands, one of them is wrong.

use std::collections::{BTreeMap, BTreeSet};

use crate::checks::support::{b, n};
use crate::engine::{NOT_INT, WRONGTYPE, norm_range};
use crate::glob::Glob;
use crate::protocol::Frame;

/// A deliberately naive second implementation: plain std collections, scores as integers, everything recomputed from
/// scratch. If the server and the model disagree on any of 120k random commands, one of them is wrong.
#[derive(Clone)]
pub(crate) enum M {
    S(String),
    L(Vec<String>),
    H(BTreeMap<String, String>),
    Set(BTreeSet<String>),
    Z(BTreeMap<String, i64>),
}

pub(crate) struct Model {
    pub(crate) keys: BTreeMap<String, (M, Option<u64>)>,
    pub(crate) now: u64,
}

fn mb(s: &str) -> (f64, bool) {
    let (ex, body) = s.strip_prefix('(').map_or((false, s), |r| (true, r));
    (
        match body {
            "-inf" => f64::NEG_INFINITY,
            "+inf" | "inf" => f64::INFINITY,
            x => x.parse().unwrap(),
        },
        ex,
    )
}

fn zsorted(z: &BTreeMap<String, i64>) -> Vec<(i64, String)> {
    let mut v: Vec<_> = z.iter().map(|(m, s)| (*s, m.clone())).collect();
    v.sort();
    v
}

impl Model {
    fn live(&mut self, k: &str) -> Option<&mut (M, Option<u64>)> {
        let now = self.now;
        if self
            .keys
            .get(k)
            .is_some_and(|(_, e)| e.is_some_and(|t| t <= now))
        {
            self.keys.remove(k);
        }
        self.keys.get_mut(k)
    }

    pub(crate) fn apply(&mut self, c: &[String]) -> Frame {
        let name = c[0].to_ascii_uppercase();
        let k = c.get(1).map(|s| s.as_str()).unwrap_or("");
        let now = self.now;
        // peek!: the typed value if the key exists (early WRONGTYPE for another type); make!: create it if absent
        macro_rules! peek {
            ($v:ident) => {
                match self.live(k) {
                    None => None,
                    Some((M::$v(x), _)) => Some(x),
                    Some(_) => return Frame::err(WRONGTYPE),
                }
            };
        }
        macro_rules! make {
            ($v:ident, $init:expr) => {{
                self.live(k);
                if !self.keys.contains_key(k) {
                    self.keys.insert(k.to_string(), (M::$v($init), None));
                }
                match self.keys.get_mut(k) {
                    Some((M::$v(x), _)) => x,
                    _ => return Frame::err(WRONGTYPE),
                }
            }};
        }
        let num = |i: usize| c[i].parse::<i64>().unwrap();
        let prune = |m: &mut Model, k: &str| {
            if m.keys.get(k).is_some_and(|(v, _)| match v {
                M::S(_) => false,
                M::L(x) => x.is_empty(),
                M::H(x) => x.is_empty(),
                M::Set(x) => x.is_empty(),
                M::Z(x) => x.is_empty(),
            }) {
                m.keys.remove(k);
            }
        };
        let rng_idx = |len: usize, s: i64, e: i64| norm_range(s, e, len);
        let flat = |v: Vec<(i64, String)>, ws: bool| -> Frame {
            Frame::Array(
                v.into_iter()
                    .flat_map(|(s, m)| {
                        if ws {
                            vec![b(&m), b(&s.to_string())]
                        } else {
                            vec![b(&m)]
                        }
                    })
                    .collect(),
            )
        };
        match name.as_str() {
            // ---- strings
            "SET" => {
                let (mut nx, mut xx, mut keep, mut exp, mut i) = (false, false, false, None, 3);
                while i < c.len() {
                    match c[i].as_str() {
                        "NX" => nx = true,
                        "XX" => xx = true,
                        "KEEPTTL" => keep = true,
                        "EX" => {
                            i += 1;
                            exp = Some(now + num(i) as u64 * 1000)
                        }
                        "PX" => {
                            i += 1;
                            exp = Some(now + num(i) as u64)
                        }
                        _ => unreachable!(),
                    }
                    i += 1;
                }
                let exists = self.live(k).is_some();
                if (nx && exists) || (xx && !exists) {
                    return Frame::Null;
                }
                let old = self.keys.get(k).and_then(|e| e.1);
                self.keys.insert(
                    k.to_string(),
                    (M::S(c[2].clone()), if keep { old } else { exp }),
                );
                Frame::ok()
            }
            "GET" => peek!(S).map_or(Frame::Null, |s| b(s)),
            "GETSET" => {
                let old = peek!(S).cloned();
                self.keys.insert(k.to_string(), (M::S(c[2].clone()), None));
                old.map_or(Frame::Null, |s| b(&s))
            }
            "SETNX" => {
                if self.live(k).is_some() {
                    return n(0);
                }
                self.keys.insert(k.to_string(), (M::S(c[2].clone()), None));
                n(1)
            }
            "APPEND" => {
                let s = make!(S, String::new());
                s.push_str(&c[2]);
                n(s.len() as i64)
            }
            "STRLEN" => n(peek!(S).map_or(0, |s| s.len() as i64)),
            "INCR" | "DECR" | "INCRBY" | "DECRBY" => {
                let d = match name.as_str() {
                    "INCR" => 1,
                    "DECR" => -1,
                    "INCRBY" => num(2),
                    _ => -num(2),
                };
                let cur = match peek!(S) {
                    Some(s) => match s.parse::<i64>() {
                        Ok(v) => v,
                        Err(_) => return Frame::err(NOT_INT),
                    },
                    None => 0,
                };
                let Some(v) = cur.checked_add(d) else {
                    return Frame::err("ERR increment or decrement would overflow");
                };
                match self.keys.get_mut(k) {
                    Some((M::S(s), _)) => *s = v.to_string(),
                    _ => {
                        self.keys.insert(k.to_string(), (M::S(v.to_string()), None));
                    }
                }
                n(v)
            }
            "MSET" => {
                for kv in c[1..].chunks(2) {
                    self.keys.insert(kv[0].clone(), (M::S(kv[1].clone()), None));
                }
                Frame::ok()
            }
            "MGET" => Frame::Array(
                c[1..]
                    .iter()
                    .map(|k| match self.live(k) {
                        Some((M::S(s), _)) => b(s),
                        _ => Frame::Null,
                    })
                    .collect(),
            ),
            "GETRANGE" => {
                let s = peek!(S).cloned().unwrap_or_default();
                b(&rng_idx(s.len(), num(2), num(3))
                    .map_or(String::new(), |(a, e)| s[a..=e].to_string()))
            }
            // ---- generic keys
            "DEL" => n(c[1..]
                .iter()
                .filter(|k| self.live(k).is_some() && self.keys.remove(k.as_str()).is_some())
                .count() as i64),
            "EXISTS" => n(c[1..].iter().filter(|k| self.live(k).is_some()).count() as i64),
            "EXPIRE" | "PEXPIRE" => {
                let at = now as i64 + num(2) * if name == "EXPIRE" { 1000 } else { 1 };
                match self.live(k) {
                    None => n(0),
                    Some(_) if at <= now as i64 => {
                        self.keys.remove(k);
                        n(1)
                    }
                    Some(e) => {
                        e.1 = Some(at as u64);
                        n(1)
                    }
                }
            }
            "TTL" | "PTTL" => match self.live(k) {
                None => n(-2),
                Some((_, None)) => n(-1),
                Some((_, Some(t))) => {
                    let ms = (*t - now) as i64;
                    n(if name == "TTL" { (ms + 500) / 1000 } else { ms })
                }
            },
            "PERSIST" => n(self.live(k).and_then(|e| e.1.take()).is_some() as i64),
            "TYPE" => Frame::Simple(
                match self.live(k) {
                    None => "none",
                    Some((M::S(_), _)) => "string",
                    Some((M::L(_), _)) => "list",
                    Some((M::H(_), _)) => "hash",
                    Some((M::Set(_), _)) => "set",
                    Some((M::Z(_), _)) => "zset",
                }
                .into(),
            ),
            "KEYS" => {
                let g = Glob::new(k.as_bytes());
                self.keys.retain(|_, (_, e)| !e.is_some_and(|t| t <= now));
                Frame::Array(
                    self.keys
                        .keys()
                        .filter(|x| g.is_match(x.as_bytes()))
                        .map(|x| b(x))
                        .collect(),
                )
            }
            "RENAME" => {
                self.live(&c[2]);
                match self.live(k).cloned() {
                    None => Frame::err("ERR no such key"),
                    Some(e) => {
                        self.keys.remove(k);
                        self.keys.insert(c[2].clone(), e);
                        Frame::ok()
                    }
                }
            }
            // ---- lists
            "LPUSH" | "RPUSH" => {
                let l = make!(L, vec![]);
                for v in &c[2..] {
                    if name == "LPUSH" {
                        l.insert(0, v.clone())
                    } else {
                        l.push(v.clone())
                    }
                }
                n(l.len() as i64)
            }
            "LPOP" | "RPOP" => {
                let count = c.get(2).map(|_| num(2) as usize);
                let Some(l) = peek!(L) else {
                    return if count.is_some() {
                        Frame::NullArray
                    } else {
                        Frame::Null
                    };
                };
                let mut out = vec![];
                for _ in 0..count.unwrap_or(1).min(l.len()) {
                    out.push(if name == "LPOP" {
                        l.remove(0)
                    } else {
                        l.pop().unwrap()
                    });
                }
                prune(self, k);
                match count {
                    None => b(&out[0]),
                    Some(_) => Frame::Array(out.iter().map(|s| b(s)).collect()),
                }
            }
            "LLEN" => n(peek!(L).map_or(0, |l| l.len() as i64)),
            "LRANGE" => {
                let l = peek!(L).cloned().unwrap_or_default();
                Frame::Array(
                    rng_idx(l.len(), num(2), num(3))
                        .map_or(vec![], |(a, e)| l[a..=e].iter().map(|s| b(s)).collect()),
                )
            }
            "LINDEX" => {
                let l = peek!(L).cloned().unwrap_or_default();
                let i = if num(2) < 0 {
                    l.len() as i64 + num(2)
                } else {
                    num(2)
                };
                if i < 0 || i as usize >= l.len() {
                    Frame::Null
                } else {
                    b(&l[i as usize])
                }
            }
            "LTRIM" => {
                if let Some(l) = peek!(L) {
                    *l =
                        rng_idx(l.len(), num(2), num(3)).map_or(vec![], |(a, e)| l[a..=e].to_vec());
                }
                prune(self, k);
                Frame::ok()
            }
            // ---- hashes
            "HSET" => {
                let h = make!(H, BTreeMap::new());
                n(c[2..]
                    .chunks(2)
                    .filter(|kv| h.insert(kv[0].clone(), kv[1].clone()).is_none())
                    .count() as i64)
            }
            "HGET" => peek!(H)
                .and_then(|h| h.get(&c[2]).cloned())
                .map_or(Frame::Null, |s| b(&s)),
            "HDEL" => {
                let cnt = peek!(H).map_or(0, |h| {
                    c[2..]
                        .iter()
                        .filter(|f| h.remove(f.as_str()).is_some())
                        .count()
                });
                prune(self, k);
                n(cnt as i64)
            }
            "HGETALL" => Frame::Array(peek!(H).map_or(vec![], |h| {
                h.iter().flat_map(|(f, v)| [b(f), b(v)]).collect()
            })),
            "HINCRBY" => {
                let cur = match peek!(H).and_then(|h| h.get(&c[2]).cloned()) {
                    Some(s) => match s.parse::<i64>() {
                        Ok(v) => v,
                        Err(_) => return Frame::err("ERR hash value is not an integer"),
                    },
                    None => 0,
                };
                let v = cur + num(3);
                make!(H, BTreeMap::new()).insert(c[2].clone(), v.to_string());
                n(v)
            }
            "HLEN" => n(peek!(H).map_or(0, |h| h.len() as i64)),
            "HEXISTS" => n(peek!(H).is_some_and(|h| h.contains_key(&c[2])) as i64),
            // ---- sets
            "SADD" => {
                let s = make!(Set, BTreeSet::new());
                n(c[2..].iter().filter(|m| s.insert((*m).clone())).count() as i64)
            }
            "SREM" => {
                let cnt = peek!(Set).map_or(0, |s| {
                    c[2..].iter().filter(|m| s.remove(m.as_str())).count()
                });
                prune(self, k);
                n(cnt as i64)
            }
            "SMEMBERS" => {
                Frame::Array(peek!(Set).map_or(vec![], |s| s.iter().map(|m| b(m)).collect()))
            }
            "SISMEMBER" => n(peek!(Set).is_some_and(|s| s.contains(&c[2])) as i64),
            "SCARD" => n(peek!(Set).map_or(0, |s| s.len() as i64)),
            "SINTER" | "SUNION" | "SDIFF" => {
                let mut sets = vec![];
                for key in &c[1..] {
                    match self.live(key) {
                        Some((M::Set(s), _)) => sets.push(s.clone()),
                        None => sets.push(BTreeSet::new()),
                        Some(_) => return Frame::err(WRONGTYPE),
                    }
                }
                let mut acc = sets[0].clone();
                for s in &sets[1..] {
                    acc = match name.as_str() {
                        "SINTER" => acc.into_iter().filter(|x| s.contains(x)).collect(),
                        "SUNION" => acc.into_iter().chain(s.iter().cloned()).collect(),
                        _ => acc.into_iter().filter(|x| !s.contains(x)).collect(),
                    };
                }
                Frame::Array(acc.iter().map(|m| b(m)).collect())
            }
            // ---- sorted sets
            "ZADD" => {
                let z = make!(Z, BTreeMap::new());
                n(c[2..]
                    .chunks(2)
                    .filter(|p| z.insert(p[1].clone(), p[0].parse().unwrap()).is_none())
                    .count() as i64)
            }
            "ZREM" => {
                let cnt = peek!(Z).map_or(0, |z| {
                    c[2..]
                        .iter()
                        .filter(|m| z.remove(m.as_str()).is_some())
                        .count()
                });
                prune(self, k);
                n(cnt as i64)
            }
            "ZRANGE" | "ZREVRANGE" => {
                let mut v = peek!(Z).map_or(vec![], |z| zsorted(z));
                if name == "ZREVRANGE" {
                    v.reverse();
                }
                flat(
                    rng_idx(v.len(), num(2), num(3)).map_or(vec![], |(a, e)| v[a..=e].to_vec()),
                    c.len() == 5,
                )
            }
            "ZRANGEBYSCORE" => {
                let (lo, hi) = (mb(&c[2]), mb(&c[3]));
                let (mut ws, mut off, mut cnt) = (false, 0usize, usize::MAX);
                if let Some(p) = c.iter().position(|x| x == "LIMIT") {
                    (off, cnt) = (
                        num(p + 1) as usize,
                        if num(p + 2) < 0 {
                            usize::MAX
                        } else {
                            num(p + 2) as usize
                        },
                    );
                }
                ws |= c.iter().any(|x| x == "WITHSCORES");
                let v = peek!(Z).map_or(vec![], |z| zsorted(z));
                let sel = v.into_iter().filter(|(s, _)| {
                    let s = *s as f64;
                    (if lo.1 { s > lo.0 } else { s >= lo.0 })
                        && (if hi.1 { s < hi.0 } else { s <= hi.0 })
                });
                flat(sel.skip(off).take(cnt).collect(), ws)
            }
            "ZCOUNT" => {
                let (lo, hi) = (mb(&c[2]), mb(&c[3]));
                let v = peek!(Z).map_or(vec![], |z| zsorted(z));
                n(v.iter()
                    .filter(|(s, _)| {
                        let s = *s as f64;
                        (if lo.1 { s > lo.0 } else { s >= lo.0 })
                            && (if hi.1 { s < hi.0 } else { s <= hi.0 })
                    })
                    .count() as i64)
            }
            "ZRANK" | "ZREVRANK" => {
                let mut v = peek!(Z).map_or(vec![], |z| zsorted(z));
                if name == "ZREVRANK" {
                    v.reverse();
                }
                v.iter()
                    .position(|(_, m)| *m == c[2])
                    .map_or(Frame::Null, |p| n(p as i64))
            }
            "ZSCORE" => peek!(Z)
                .and_then(|z| z.get(&c[2]).copied())
                .map_or(Frame::Null, |s| b(&s.to_string())),
            "ZINCRBY" => {
                let z = make!(Z, BTreeMap::new());
                let v = z.entry(c[3].clone()).or_insert(0);
                *v += num(2);
                b(&v.to_string())
            }
            "ZCARD" => n(peek!(Z).map_or(0, |z| z.len() as i64)),
            other => panic!("model has no command {other}"),
        }
    }
}
