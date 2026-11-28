//! Transactions. MULTI queues commands, EXEC runs them in one go, and WATCH makes EXEC answer nil when a watched
//! key changed in between (optimistic concurrency).

use crate::engine::{Engine, Out, R, fr};
use crate::protocol::{B, Frame};

impl Engine {
    pub(crate) fn c_multi(&mut self, c: u64, _: &[B]) -> R {
        let cl = self.client(c);
        if cl.multi.is_some() {
            return Err(Frame::err("ERR MULTI calls can not be nested"));
        }
        cl.multi = Some(vec![]);
        fr(Frame::ok())
    }

    pub(crate) fn unwatch(&mut self, c: u64) -> bool {
        let keys = std::mem::take(&mut self.client(c).watched);
        for k in keys {
            if let Some(s) = self.watchers.get_mut(&k) {
                s.remove(&c);
                if s.is_empty() {
                    self.watchers.remove(&k);
                }
            }
        }
        self.dirty_clients.remove(&c)
    }

    /// WATCH is optimistic locking: any write to a watched key (even by this client's own earlier command) marks the
    /// client dirty and the next EXEC replies nil without running anything.
    pub(crate) fn c_watch(&mut self, c: u64, a: &[B]) -> R {
        if self.client(c).multi.is_some() {
            return Err(Frame::err("ERR WATCH inside MULTI is not allowed"));
        }
        for k in &a[1..] {
            self.expire_if_needed(k);
            if self.watchers.entry(k.clone()).or_default().insert(c) {
                self.client(c).watched.push(k.clone());
            }
        }
        fr(Frame::ok())
    }
    pub(crate) fn c_unwatch(&mut self, c: u64, _: &[B]) -> R {
        self.unwatch(c);
        fr(Frame::ok())
    }
    pub(crate) fn c_discard(&mut self, c: u64, _: &[B]) -> R {
        let cl = self.client(c);
        if cl.multi.take().is_none() {
            return Err(Frame::err("ERR DISCARD without MULTI"));
        }
        cl.multi_err = false;
        self.unwatch(c);
        fr(Frame::ok())
    }

    /// EXEC runs the queue on the single executor thread, so nothing can interleave: isolation for free.
    /// There is no rollback; a command that fails inside the transaction fails alone (like Redis).
    pub(crate) fn c_exec(&mut self, c: u64, _: &[B]) -> R {
        let cl = self.client(c);
        let Some(queue) = cl.multi.take() else {
            return Err(Frame::err("ERR EXEC without MULTI"));
        };
        let bad = std::mem::take(&mut cl.multi_err);
        // a watched key may have expired with nobody touching or sampling it: that is a change too
        for key in cl.watched.clone() {
            self.expire_if_needed(&key);
        }
        let was_dirty = self.unwatch(c);
        if bad {
            return Err(Frame::err(
                "EXECABORT Transaction discarded because of previous errors.",
            ));
        }
        if was_dirty {
            return fr(Frame::NullArray);
        }
        let mark = self.log.len();
        self.in_exec = true;
        let mut replies = Vec::with_capacity(queue.len());
        for cmd in &queue {
            replies.push(match self.execute(c, cmd) {
                Out::R(f) => f,
                Out::Multi(v) => Frame::Array(v),
                _ => Frame::Null,
            });
        }
        self.in_exec = false;
        if self.log.len() - mark > 1 {
            // persist the transaction as one unit: a torn tail then drops all of it (replay discards an unfinished MULTI)
            self.log.insert(mark, vec![b"MULTI".to_vec()]);
            self.log.push(vec![b"EXEC".to_vec()]);
        }
        // only now: starting a rewrite flushes the log, which would have split the transaction
        if std::mem::take(&mut self.rewrite_scheduled) {
            self.start_rewrite();
        }
        self.custom = true;
        fr(Frame::Array(replies))
    }
}

#[cfg(test)]
mod tests {
    use crate::checks::Direct;
    use crate::protocol::Frame;

    #[test]
    fn exec_answers_nil_when_a_watched_key_changed() {
        let mut d = Direct::mem();
        d.ask(1, "WATCH k");
        d.ask(2, "SET k other");
        d.ask(1, "MULTI");
        assert_eq!(d.ask(1, "SET k mine"), Frame::Simple("QUEUED".into()));
        assert_eq!(d.ask(1, "EXEC"), Frame::NullArray);
        assert_eq!(d.ask(1, "GET k"), Frame::bulk("other"));
    }
}
