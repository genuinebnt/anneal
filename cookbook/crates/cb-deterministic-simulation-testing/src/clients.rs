//! The clients. A client sends to its leader hint or a random node, retries on timeouts and `NotLeader`, and gives up
//! after `CLIENT_ATTEMPTS` (the liveness probe never does). Calls and replies are recorded as event numbers.

use crate::sim::Sim;
use crate::state::{Client, Ev, HOp, Msg, Res};
use crate::{N, NONE};

impl Sim {
    fn client_send(&mut self, op: usize, target: usize) {
        let hint = self.clients[&op].hint;
        let to = if target != NONE {
            target
        } else if hint != NONE && self.rng.pm(800) {
            hint // follow the last leader hint most of the time, probe a random node otherwise
        } else {
            self.rng.below(N as u64) as usize
        };
        let (att, d) = (self.clients[&op].attempt, 1 + self.rng.below(3));
        self.after(
            d,
            Ev::Deliver {
                to,
                from: NONE,
                msg: Msg::Client { op },
            },
        );
        self.after(30, Ev::ClientTimeout { op, attempt: att });
    }
    pub(crate) fn client_event(&mut self, ev: Ev) {
        match ev {
            Ev::ClientStart { op } => {
                let s = self.specs[&op].clone();
                self.history.insert(
                    op,
                    HOp {
                        key: s.key,
                        put: s.put,
                        started: self.now,
                        invoke: self.handled,
                        ret: None,
                        done_at: 0,
                        got: None,
                    },
                );
                self.clients.insert(
                    op,
                    Client {
                        hint: NONE,
                        attempt: 0,
                        done: false,
                        gave_up: false,
                    },
                );
                self.client_send(op, NONE);
            }
            Ev::ClientTimeout { op, attempt } => {
                let c = &mut self.clients.get_mut(&op).unwrap();
                if c.done || c.attempt != attempt {
                    return;
                }
                c.attempt += 1;
                if c.exhausted(op) {
                    c.gave_up = true;
                    c.done = true;
                    return;
                }
                self.client_send(op, NONE);
            }
            Ev::ClientReply { op, res } => {
                let c = self.clients.get_mut(&op).unwrap();
                if c.done {
                    return;
                }
                match res {
                    Res::NotLeader(h) => {
                        c.hint = h;
                        // back off a little (a hint can be stale, and hammering a follower burns the retry budget)
                        c.attempt += 1;
                        if c.exhausted(op) {
                            c.gave_up = true;
                            c.done = true;
                            return;
                        }
                        let att = c.attempt;
                        self.after(6, Ev::ClientTimeout { op, attempt: att });
                    }
                    Res::Ok | Res::Val(_) => {
                        c.done = true;
                        let h = self.history.get_mut(&op).unwrap();
                        h.ret = Some(self.handled);
                        h.done_at = self.now;
                        if let Res::Val(v) = res {
                            h.got = Some(v);
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
