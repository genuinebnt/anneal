//! Sorted-set commands on top of [`ZSet`](crate::zset::ZSet): ZADD, ZRANGE by rank or by score, ZRANK, ZINCRBY.

use crate::engine::{Engine, R, fr, int, norm_range, pbound, pf64, pi64, syntax, up};
use crate::protocol::{B, Frame};
use crate::zset::fmt_score;

impl Engine {
    pub(crate) fn c_zadd(&mut self, _: u64, a: &[B]) -> R {
        if !a.len().is_multiple_of(2) {
            return Err(syntax());
        }
        let pairs = a[2..]
            .chunks(2)
            .map(|p| Ok((pf64(&p[0])?, &p[1])))
            .collect::<Result<Vec<_>, Frame>>()?;
        let z = self.get_zset(&a[1], true)?.unwrap();
        let added = pairs.iter().filter(|(s, m)| z.add(m, *s)).count();
        self.after_write(&a[1]);
        int(added as i64)
    }
    pub(crate) fn c_zrem(&mut self, _: u64, a: &[B]) -> R {
        let Some(z) = self.get_zset(&a[1], false)? else {
            return int(0);
        };
        let n = a[2..].iter().filter(|m| z.remove(m)).count();
        if n > 0 {
            self.after_write(&a[1]);
        }
        int(n as i64)
    }
    fn zrange(&mut self, a: &[B], rev: bool) -> R {
        let (s, e) = (pi64(&a[2])?, pi64(&a[3])?);
        let withscores = match a.get(4).map(|x| up(x)) {
            None => false,
            Some(w) if w == "WITHSCORES" && a.len() == 5 => true,
            _ => return Err(syntax()),
        };
        let Some(z) = self.get_zset(&a[1], false)? else {
            return fr(Frame::Array(vec![]));
        };
        let items = norm_range(s, e, z.len())
            .map(|(s, e)| z.range(s, e, rev))
            .unwrap_or_default();
        fr(Frame::bulks(items.into_iter().flat_map(|(m, sc)| {
            if withscores {
                vec![m, fmt_score(sc).into_bytes()]
            } else {
                vec![m]
            }
        })))
    }
    pub(crate) fn c_zrange(&mut self, _: u64, a: &[B]) -> R {
        self.zrange(a, false)
    }
    pub(crate) fn c_zrevrange(&mut self, _: u64, a: &[B]) -> R {
        self.zrange(a, true)
    }
    pub(crate) fn c_zrangebyscore(&mut self, _: u64, a: &[B]) -> R {
        let (min, max) = (pbound(&a[2])?, pbound(&a[3])?);
        let (mut withscores, mut limit, mut i) = (false, (0usize, usize::MAX), 4);
        while i < a.len() {
            match up(&a[i]).as_str() {
                "WITHSCORES" => withscores = true,
                "LIMIT" if i + 2 < a.len() => {
                    let (off, cnt) = (pi64(&a[i + 1])?, pi64(&a[i + 2])?);
                    limit = (
                        off.max(0) as usize,
                        if cnt < 0 { usize::MAX } else { cnt as usize },
                    );
                    i += 2;
                }
                _ => return Err(syntax()),
            }
            i += 1;
        }
        let Some(z) = self.get_zset(&a[1], false)? else {
            return fr(Frame::Array(vec![]));
        };
        let items = z
            .range_by_score(min, max)
            .into_iter()
            .skip(limit.0)
            .take(limit.1);
        fr(Frame::bulks(items.flat_map(|(m, sc)| {
            if withscores {
                vec![m, fmt_score(sc).into_bytes()]
            } else {
                vec![m]
            }
        })))
    }
    pub(crate) fn c_zcount(&mut self, _: u64, a: &[B]) -> R {
        let (min, max) = (pbound(&a[2])?, pbound(&a[3])?);
        int(self
            .get_zset(&a[1], false)?
            .map_or(0, |z| z.range_by_score(min, max).len()) as i64)
    }
    pub(crate) fn c_zrank(&mut self, _: u64, a: &[B]) -> R {
        fr(self
            .get_zset(&a[1], false)?
            .and_then(|z| z.rank(&a[2], false))
            .map_or(Frame::Null, |r| Frame::Int(r as i64)))
    }
    pub(crate) fn c_zrevrank(&mut self, _: u64, a: &[B]) -> R {
        fr(self
            .get_zset(&a[1], false)?
            .and_then(|z| z.rank(&a[2], true))
            .map_or(Frame::Null, |r| Frame::Int(r as i64)))
    }
    pub(crate) fn c_zscore(&mut self, _: u64, a: &[B]) -> R {
        fr(self
            .get_zset(&a[1], false)?
            .and_then(|z| z.dict.get(&a[2]).copied())
            .map_or(Frame::Null, |s| Frame::bulk(fmt_score(s))))
    }
    pub(crate) fn c_zincrby(&mut self, _: u64, a: &[B]) -> R {
        let d = pf64(&a[2])?;
        let old = self
            .get_zset(&a[1], false)?
            .and_then(|z| z.dict.get(&a[3]).copied())
            .unwrap_or(0.0);
        let n = old + d;
        if n.is_nan() {
            return Err(Frame::err("ERR resulting score is not a number (NaN)"));
        }
        self.get_zset(&a[1], true)?.unwrap().add(&a[3], n);
        self.after_write(&a[1]);
        fr(Frame::bulk(fmt_score(n)))
    }
    pub(crate) fn c_zcard(&mut self, _: u64, a: &[B]) -> R {
        int(self.get_zset(&a[1], false)?.map_or(0, |z| z.len()) as i64)
    }
}
