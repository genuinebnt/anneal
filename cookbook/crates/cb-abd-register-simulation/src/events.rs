//! What each event does: a client's next step, a delivery, a disk write that finished (or was lost to a crash), a
//! timeout and its resends, crashes, restarts and partitions. The replica's side is here too: answer a query, and
//! acknowledge a store only once it is on disk.

use crate::sim::{Event, Msg, Phase, Sim};

impl Sim<'_> {
    pub(crate) fn handle(&mut self, ev: Event) {
        match ev {
            Event::ClientStep { client } => self.start_op(client),
            Event::Deliver { to, from, msg } => {
                self.mix(to as u64 * 31 + from as u64);
                if to < self.cfg.replicas {
                    self.replica_receive(to, from, msg);
                } else {
                    self.client_receive(to - self.cfg.replicas, from, msg);
                }
            }
            Event::Persisted {
                replica,
                epoch,
                ts,
                val,
                ack_to,
            } => {
                let r = &mut self.replicas[replica];
                if !r.up || r.epoch != epoch {
                    // the replica crashed before the write reached the disk
                    self.lost_writes += 1;
                    self.lost_after_restart += (r.up && r.epoch != epoch) as u64;
                    return;
                }
                if ts > r.ts || self.cfg.bugs.stale_overwrite {
                    r.ts = ts;
                    r.val = val;
                }
                if let Some((client_node, op, phase)) = ack_to {
                    self.send(replica, client_node, Msg::StoreAck { op, phase });
                }
            }
            Event::ClientTimeout {
                client,
                op,
                phase,
                attempt,
            } => {
                let cl = &self.clients[client];
                if cl.op_id != op || cl.phase_no != phase || matches!(cl.phase, Phase::Idle) {
                    return;
                }
                if attempt >= 12 {
                    // give up: the operation never returns (its history entry stays pending)
                    self.clients[client].phase = Phase::Idle;
                    let think = self.tape.next(3000);
                    self.schedule(think, Event::ClientStep { client });
                    return;
                }
                let node = self.node_of_client(client);
                let wire_op = Self::wire(client, op);
                // resend to every replica. The order of the sends decides which random choices each message gets, so it must not depend on
                // anything but the seed: the hazard variant takes it from a HashMap, whose iteration order differs from one map to the next
                let order: Vec<usize> = if self.cfg.hazard_hash_order {
                    self.replica_set.keys().copied().collect()
                } else {
                    (0..self.cfg.replicas).collect()
                };
                match &self.clients[client].phase {
                    Phase::Query { .. } => {
                        for &r in &order {
                            self.send(node, r, Msg::Query { op: wire_op, phase });
                        }
                    }
                    Phase::Store { ts, val, .. } => {
                        let (ts, val) = (*ts, *val);
                        for &r in &order {
                            self.send(
                                node,
                                r,
                                Msg::Store {
                                    op: wire_op,
                                    phase,
                                    ts,
                                    val,
                                },
                            );
                        }
                    }
                    Phase::Idle => {}
                }
                self.schedule(
                    30_000,
                    Event::ClientTimeout {
                        client,
                        op,
                        phase,
                        attempt: attempt + 1,
                    },
                );
            }
            Event::Crash { replica } => {
                self.mix(1000 + replica as u64);
                let r = &mut self.replicas[replica];
                if r.up {
                    r.up = false;
                    r.epoch += 1;
                    self.crashes += 1;
                    let down = 500 + self.tape.next(40_000);
                    self.schedule(down, Event::Restart { replica });
                }
            }
            Event::Restart { replica } => {
                self.mix(2000 + replica as u64);
                self.replicas[replica].up = true;
            }
            Event::Partition { side, heal_after } => {
                self.mix(3000 + side);
                self.blocked = side;
                self.partitions += 1;
                self.schedule(heal_after, Event::Heal);
            }
            Event::Heal => {
                self.mix(4000);
                self.blocked = 0;
            }
        }
    }

    fn replica_receive(&mut self, r: usize, from: usize, msg: Msg) {
        if !self.replicas[r].up {
            return;
        }
        match msg {
            Msg::Query { op, phase } => {
                let (ts, val) = (self.replicas[r].ts, self.replicas[r].val);
                self.send(r, from, Msg::QueryReply { op, phase, ts, val });
            }
            Msg::Store { op, phase, ts, val } => {
                let epoch = self.replicas[r].epoch;
                let delay = 1 + self.tape.next(self.world.disk_delay);
                if self.cfg.bugs.ack_before_persist {
                    self.send(r, from, Msg::StoreAck { op, phase });
                    self.schedule(
                        delay,
                        Event::Persisted {
                            replica: r,
                            epoch,
                            ts,
                            val,
                            ack_to: None,
                        },
                    );
                } else {
                    self.schedule(
                        delay,
                        Event::Persisted {
                            replica: r,
                            epoch,
                            ts,
                            val,
                            ack_to: Some((from, op, phase)),
                        },
                    );
                }
            }
            _ => {}
        }
    }
}
