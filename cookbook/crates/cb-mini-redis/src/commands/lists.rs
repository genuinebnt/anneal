//! List commands, and the blocking pops. BLPOP on an empty list does not wait here: it returns `Out::Block`, and
//! the dispatcher parks the whole batch until a push serves it or its deadline passes.

use crate::engine::{BlockSpec, Engine, Out, R, fr, int, norm_range, pi64, syntax};
use crate::protocol::{B, Frame};

impl Engine {
    fn push(&mut self, a: &[B], left: bool) -> R {
        let l = self.get_list(&a[1], true)?.unwrap();
        for v in &a[2..] {
            if left {
                l.push_front(v.clone())
            } else {
                l.push_back(v.clone())
            }
        }
        let n = l.len();
        if self.waiters.contains_key(&a[1]) {
            self.ready.push_back(a[1].clone());
        }
        self.after_write(&a[1]);
        int(n as i64)
    }
    pub(crate) fn c_lpush(&mut self, _: u64, a: &[B]) -> R {
        self.push(a, true)
    }
    pub(crate) fn c_rpush(&mut self, _: u64, a: &[B]) -> R {
        self.push(a, false)
    }

    fn pop(&mut self, a: &[B], left: bool) -> R {
        if a.len() > 3 {
            return Err(syntax());
        }
        let count = match a.get(2) {
            Some(c) => Some(
                usize::try_from(pi64(c)?)
                    .map_err(|_| Frame::err("ERR value is out of range, must be positive"))?,
            ),
            None => None,
        };
        let Some(l) = self.get_list(&a[1], false)? else {
            return fr(if count.is_some() {
                Frame::NullArray
            } else {
                Frame::Null
            });
        };
        let take = count.unwrap_or(1).min(l.len());
        let out: Vec<B> = (0..take)
            .filter_map(|_| if left { l.pop_front() } else { l.pop_back() })
            .collect();
        if take > 0 {
            self.after_write(&a[1]);
        }
        fr(match count {
            None => Frame::Bulk(out.into_iter().next().unwrap()),
            Some(_) => Frame::bulks(out),
        })
    }
    pub(crate) fn c_lpop(&mut self, _: u64, a: &[B]) -> R {
        self.pop(a, true)
    }
    pub(crate) fn c_rpop(&mut self, _: u64, a: &[B]) -> R {
        self.pop(a, false)
    }

    pub(crate) fn c_llen(&mut self, _: u64, a: &[B]) -> R {
        int(self.get_list(&a[1], false)?.map_or(0, |l| l.len()) as i64)
    }

    pub(crate) fn c_lrange(&mut self, _: u64, a: &[B]) -> R {
        let (s, e) = (pi64(&a[2])?, pi64(&a[3])?);
        let Some(l) = self.get_list(&a[1], false)? else {
            return fr(Frame::Array(vec![]));
        };
        fr(Frame::bulks(
            norm_range(s, e, l.len())
                .into_iter()
                .flat_map(|(s, e)| l.range(s..=e).cloned())
                .collect::<Vec<_>>(),
        ))
    }

    pub(crate) fn c_lindex(&mut self, _: u64, a: &[B]) -> R {
        let i = pi64(&a[2])?;
        let Some(l) = self.get_list(&a[1], false)? else {
            return fr(Frame::Null);
        };
        let i = if i < 0 { l.len() as i64 + i } else { i };
        fr(usize::try_from(i)
            .ok()
            .and_then(|i| l.get(i))
            .map_or(Frame::Null, Frame::bulk))
    }

    pub(crate) fn c_ltrim(&mut self, _: u64, a: &[B]) -> R {
        let (s, e) = (pi64(&a[2])?, pi64(&a[3])?);
        let Some(l) = self.get_list(&a[1], false)? else {
            return fr(Frame::ok());
        };
        match norm_range(s, e, l.len()) {
            Some((s, e)) => {
                l.truncate(e + 1);
                l.drain(..s);
            }
            None => l.clear(),
        }
        self.after_write(&a[1]);
        fr(Frame::ok())
    }

    /// BLPOP/BRPOP: serve immediately from the first non-empty list, else park this client in the FIFO waiter queue.
    /// Inside MULTI/EXEC (and when replaying) they never block, they return nil, as in Redis.
    fn bpop(&mut self, a: &[B], left: bool) -> R {
        let t = std::str::from_utf8(&a[a.len() - 1])
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|t| t.is_finite());
        let t = t.ok_or_else(|| Frame::err("ERR timeout is not a float or out of range"))?;
        if t < 0.0 {
            return Err(Frame::err("ERR timeout is negative"));
        }
        for k in &a[1..a.len() - 1] {
            let popped = match self.get_list(k, false)? {
                Some(l) => {
                    if left {
                        l.pop_front()
                    } else {
                        l.pop_back()
                    }
                }
                None => None,
            };
            if let Some(v) = popped {
                self.after_write(k);
                let name: &[u8] = if left { b"LPOP" } else { b"RPOP" };
                self.propagate(vec![name.to_vec(), k.clone()]);
                return fr(Frame::bulks([k.clone(), v]));
            }
        }
        if self.in_exec {
            return fr(Frame::NullArray);
        }
        let mut keys = a[1..a.len() - 1].to_vec();
        keys.dedup();
        Ok(Out::Block(BlockSpec {
            keys,
            left,
            timeout_ms: (t * 1000.0).ceil() as u64,
        }))
    }
    pub(crate) fn c_blpop(&mut self, _: u64, a: &[B]) -> R {
        self.bpop(a, true)
    }
    pub(crate) fn c_brpop(&mut self, _: u64, a: &[B]) -> R {
        self.bpop(a, false)
    }
}

#[cfg(test)]
mod tests {
    use crate::checks::Direct;
    use crate::protocol::Frame;

    #[test]
    fn blpop_on_an_empty_list_waits_for_the_next_push() {
        let mut d = Direct::mem();
        let mut waiting = d.send(1, &["BLPOP q 0", "PING"]);
        assert!(d.e.commit());
        assert!(waiting.try_recv().is_err(), "parked, no reply yet");
        assert_eq!(d.ask(2, "RPUSH q job"), Frame::Int(1));
        let replies = waiting.try_recv().expect("served by the push").frames;
        assert_eq!(
            replies,
            vec![
                Frame::Array(vec![Frame::bulk("q"), Frame::bulk("job")]),
                Frame::Simple("PONG".into())
            ],
            "the pipeline resumed after the pop"
        );
        assert_eq!(d.ask(2, "LLEN q"), Frame::Int(0));
    }
}
