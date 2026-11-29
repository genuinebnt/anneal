//! Pub/sub. Subscribing puts a connection in subscriber mode. PUBLISH uses `try_send` into each subscriber's
//! bounded queue, and a subscriber whose queue is full is disconnected, so a slow reader cannot stall the server.

use crate::engine::{Engine, Out, R, int};
use crate::glob::Glob;
use crate::protocol::{B, Frame};

impl Engine {
    pub(crate) fn sub_count(&mut self, c: u64) -> i64 {
        let s = self.client(c);
        (s.subs.len() + s.psubs.len()) as i64
    }

    pub(crate) fn c_subscribe(&mut self, c: u64, a: &[B]) -> R {
        let mut out = vec![];
        for ch in &a[1..] {
            self.client(c).subs.insert(ch.clone());
            self.channels.entry(ch.clone()).or_default().insert(c);
            let n = self.sub_count(c);
            out.push(Frame::Array(vec![
                Frame::bulk("subscribe"),
                Frame::bulk(ch),
                Frame::Int(n),
            ]));
        }
        Ok(Out::Multi(out))
    }
    pub(crate) fn c_psubscribe(&mut self, c: u64, a: &[B]) -> R {
        let mut out = vec![];
        for p in &a[1..] {
            self.client(c).psubs.insert(p.clone());
            self.patterns.entry(p.clone()).or_default().insert(c);
            let n = self.sub_count(c);
            out.push(Frame::Array(vec![
                Frame::bulk("psubscribe"),
                Frame::bulk(p),
                Frame::Int(n),
            ]));
        }
        Ok(Out::Multi(out))
    }
    fn unsub(&mut self, c: u64, a: &[B], pattern: bool) -> R {
        let held = if pattern {
            self.client(c).psubs.clone()
        } else {
            self.client(c).subs.clone()
        };
        let targets: Vec<B> = if a.len() > 1 {
            a[1..].to_vec()
        } else {
            held.into_iter().collect()
        };
        let kind = if pattern {
            "punsubscribe"
        } else {
            "unsubscribe"
        };
        let mut out = vec![];
        for t in &targets {
            let cs = self.clients.entry(c).or_default();
            let (set, idx) = if pattern {
                (&mut cs.psubs, &mut self.patterns)
            } else {
                (&mut cs.subs, &mut self.channels)
            };
            set.remove(t);
            if let Some(m) = idx.get_mut(t) {
                m.remove(&c);
                if m.is_empty() {
                    idx.remove(t);
                }
            }
            let n = self.sub_count(c);
            out.push(Frame::Array(vec![
                Frame::bulk(kind),
                Frame::bulk(t),
                Frame::Int(n),
            ]));
        }
        if targets.is_empty() {
            // nothing of this kind to leave, but subscriptions of the other kind still count
            out.push(Frame::Array(vec![
                Frame::bulk(kind),
                Frame::Null,
                Frame::Int(self.sub_count(c)),
            ]));
        }
        Ok(Out::Multi(out))
    }
    pub(crate) fn c_unsubscribe(&mut self, c: u64, a: &[B]) -> R {
        self.unsub(c, a, false)
    }
    pub(crate) fn c_punsubscribe(&mut self, c: u64, a: &[B]) -> R {
        self.unsub(c, a, true)
    }
    pub(crate) fn unsubscribe_all(&mut self, c: u64) {
        for idx in [&mut self.channels, &mut self.patterns] {
            idx.retain(|_, set| {
                set.remove(&c);
                !set.is_empty()
            });
        }
        if let Some(cl) = self.clients.get_mut(&c) {
            cl.subs.clear();
            cl.psubs.clear();
        }
    }

    /// Fan out. `try_send` into each subscriber's BOUNDED queue never blocks the executor; a full queue means the
    /// subscriber (or its socket) cannot keep up, so it is disconnected instead of letting memory grow without bound.
    pub(crate) fn c_publish(&mut self, _: u64, a: &[B]) -> R {
        let mut targets: Vec<(u64, Frame)> = vec![];
        for c in self.channels.get(&a[1]).into_iter().flatten() {
            targets.push((
                *c,
                Frame::Array(vec![
                    Frame::bulk("message"),
                    Frame::bulk(&a[1]),
                    Frame::bulk(&a[2]),
                ]),
            ));
        }
        for (pat, cs) in &self.patterns {
            if Glob::new(pat).is_match(&a[1]) {
                for c in cs {
                    let m = Frame::Array(vec![
                        Frame::bulk("pmessage"),
                        Frame::bulk(pat),
                        Frame::bulk(&a[1]),
                        Frame::bulk(&a[2]),
                    ]);
                    targets.push((*c, m));
                }
            }
        }
        let (mut delivered, mut kill) = (0, vec![]);
        for (c, msg) in targets {
            match self
                .clients
                .get(&c)
                .and_then(|s| s.push.as_ref())
                .map(|p| p.try_send(msg))
            {
                Some(Ok(())) => delivered += 1,
                Some(Err(_)) => kill.push(c),
                None => {}
            }
        }
        for c in kill {
            self.kill_client(c);
        }
        int(delivered)
    }

    fn kill_client(&mut self, c: u64) {
        self.unsubscribe_all(c);
        if let Some(cl) = self.clients.get_mut(&c) {
            cl.push = None;
            // one message can match a client twice; it is disconnected once
            if let Some(k) = cl.kill.take() {
                k.notify_one();
                self.stats.slow_kills += 1;
            }
        }
    }
}
