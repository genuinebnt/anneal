//! The client's side of ABD. Phase 1 asks a majority for their timestamps and values. A write then stores its value
//! with a larger timestamp; a read stores back the newest value it saw before it returns. Phase 2 waits for a majority
//! of acknowledgements.

use crate::lin::{Op, RegIn, RegOut};
use crate::sim::{Event, Msg, Phase, Sim, Ts};

impl Sim<'_> {
    pub(crate) fn start_op(&mut self, c: usize) {
        let cl = &mut self.clients[c];
        if cl.next_op >= self.ops_for_client[c] {
            return;
        }
        let i = cl.next_op;
        cl.next_op += 1;
        cl.op_id += 1;
        cl.phase_no = 1;
        let kind = if self.tape.next(2) == 0 {
            RegIn::Write((c * 1000 + i + 1) as i64)
        } else {
            RegIn::Read
        };
        let cl = &mut self.clients[c];
        cl.kind = kind.clone();
        cl.phase = Phase::Query { replies: vec![] };
        self.history.push(Op {
            client: c,
            input: kind,
            output: None,
            call: self.count,
            ret: u64::MAX,
        });
        cl.history_index = self.history.len() - 1;
        let (op, node) = (cl.op_id, self.node_of_client(c));
        self.broadcast_query(c, node, op, 1);
    }

    fn broadcast_query(&mut self, c: usize, node: usize, op: u64, phase: u8) {
        for r in 0..self.cfg.replicas {
            self.send(
                node,
                r,
                Msg::Query {
                    op: Self::wire(c, op),
                    phase,
                },
            );
        }
        self.schedule(
            30_000,
            Event::ClientTimeout {
                client: c,
                op,
                phase,
                attempt: 1,
            },
        );
    }

    fn broadcast_store(&mut self, c: usize, ts: Ts, val: i64) {
        let (op, phase, node) = (
            self.clients[c].op_id,
            self.clients[c].phase_no,
            self.node_of_client(c),
        );
        for r in 0..self.cfg.replicas {
            self.send(
                node,
                r,
                Msg::Store {
                    op: Self::wire(c, op),
                    phase,
                    ts,
                    val,
                },
            );
        }
        self.schedule(
            30_000,
            Event::ClientTimeout {
                client: c,
                op,
                phase,
                attempt: 1,
            },
        );
    }

    fn finish_op(&mut self, c: usize, out: RegOut) {
        let i = self.clients[c].history_index;
        self.history[i].output = Some(out);
        self.history[i].ret = self.count;
        self.clients[c].phase = Phase::Idle;
        let think = self.tape.next(3000);
        self.schedule(think, Event::ClientStep { client: c });
    }

    pub(crate) fn client_receive(&mut self, c: usize, from: usize, msg: Msg) {
        let (wire_op, phase) = match &msg {
            Msg::QueryReply { op, phase, .. } | Msg::StoreAck { op, phase } => (*op, *phase),
            _ => return,
        };
        let cl = &self.clients[c];
        if wire_op != Self::wire(c, cl.op_id) || phase != cl.phase_no {
            return; // a late reply to an earlier operation or phase
        }
        let need = self.majority();
        match (&mut self.clients[c].phase, msg) {
            (Phase::Query { replies }, Msg::QueryReply { ts, val, .. }) => {
                if replies.iter().any(|(r, _, _)| *r == from) {
                    return;
                }
                replies.push((from, ts, val));
                if replies.len() < need {
                    return;
                }
                let replies = replies.clone();
                let best = if self.cfg.bugs.first_reply {
                    replies[0]
                } else {
                    *replies.iter().max_by_key(|(_, t, _)| *t).unwrap()
                };
                let kind = self.clients[c].kind.clone();
                match kind {
                    RegIn::Write(v) => {
                        if self.cfg.bugs.early_write_ack {
                            self.finish_op(c, RegOut::Ack);
                            return;
                        }
                        let seen = replies.iter().map(|(_, t, _)| t.0).max().unwrap();
                        let counter = seen.max(self.clients[c].last_counter) + 1;
                        self.clients[c].last_counter = counter;
                        let ts = if self.cfg.bugs.no_tiebreak {
                            (counter, 0)
                        } else {
                            (counter, c as u64 + 1)
                        };
                        self.clients[c].phase_no = 2;
                        self.clients[c].phase = Phase::Store {
                            acks: vec![],
                            ts,
                            val: v,
                            then_return: None,
                        };
                        self.broadcast_store(c, ts, v);
                    }
                    RegIn::Read => {
                        if self.cfg.bugs.no_write_back {
                            self.finish_op(c, RegOut::Value(best.2));
                            return;
                        }
                        self.clients[c].phase_no = 2;
                        self.clients[c].phase = Phase::Store {
                            acks: vec![],
                            ts: best.1,
                            val: best.2,
                            then_return: Some(best.2),
                        };
                        self.broadcast_store(c, best.1, best.2);
                    }
                }
            }
            (
                Phase::Store {
                    acks, then_return, ..
                },
                Msg::StoreAck { .. },
            ) => {
                if acks.contains(&from) {
                    return;
                }
                acks.push(from);
                if acks.len() < need {
                    return;
                }
                let out = match then_return {
                    Some(v) => RegOut::Value(*v),
                    None => RegOut::Ack,
                };
                self.finish_op(c, out);
            }
            _ => {}
        }
    }
}
