//! The simulated system. Replicas keep a value with a timestamp (counter, writer id); clients run a read or a write in
//! two phases; messages travel through a network that drops, duplicates, delays and partitions, all decided by the tape.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::config::{Config, World};
use crate::lin::{Op, RegIn, RegOut};
use crate::tape::Tape;

pub(crate) type Ts = (u64, u64); // (counter, writer id)

#[derive(Clone, Debug)]
pub(crate) enum Msg {
    Query {
        op: u64,
        phase: u8,
    },
    QueryReply {
        op: u64,
        phase: u8,
        ts: Ts,
        val: i64,
    },
    Store {
        op: u64,
        phase: u8,
        ts: Ts,
        val: i64,
    },
    StoreAck {
        op: u64,
        phase: u8,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum Event {
    Deliver {
        to: usize,
        from: usize,
        msg: Msg,
    },
    /// A replica's disk write finished: `epoch` identifies the incarnation that issued it; a crash in between loses it.
    Persisted {
        replica: usize,
        epoch: u64,
        ts: Ts,
        val: i64,
        ack_to: Option<(usize, u64, u8)>,
    },
    ClientStep {
        client: usize,
    },
    ClientTimeout {
        client: usize,
        op: u64,
        phase: u8,
        attempt: u32,
    },
    Crash {
        replica: usize,
    },
    Restart {
        replica: usize,
    },
    Partition {
        side: u64,
        heal_after: u64,
    },
    Heal,
}

pub(crate) struct Replica {
    pub(crate) up: bool,
    pub(crate) epoch: u64,
    // durable
    pub(crate) ts: Ts,
    pub(crate) val: i64,
}

pub(crate) enum Phase {
    Idle,
    Query {
        replies: Vec<(usize, Ts, i64)>,
    },
    Store {
        acks: Vec<usize>,
        ts: Ts,
        val: i64,
        then_return: Option<i64>,
    },
}

pub(crate) struct Client {
    pub(crate) next_op: usize,
    pub(crate) op_id: u64,
    pub(crate) phase_no: u8,
    pub(crate) phase: Phase,
    pub(crate) kind: RegIn,
    pub(crate) history_index: usize,
    /// The highest counter this client has used in a write timestamp. A write it gave up on may sit on a minority of
    /// replicas, where the next query can miss it. Without this, the next write could reuse that timestamp for a new value.
    pub(crate) last_counter: u64,
}

pub struct Run {
    pub(crate) history: Vec<Op<RegIn, RegOut>>,
    pub trace_hash: u64,
    pub(crate) events: u64,
    pub(crate) virtual_time: u64,
    pub(crate) drops: u64,
    pub(crate) dups: u64,
    /// Disk writes that were lost because the replica crashed, and of those, the ones that would have finished after it restarted.
    pub(crate) lost_writes: u64,
    pub(crate) lost_after_restart: u64,
    // A run's record for a reader at a debugger: no check reads these three.
    #[expect(
        dead_code,
        reason = "kept in the run's record for debugging; no check reads it"
    )]
    pub(crate) crashes: u64,
    #[expect(
        dead_code,
        reason = "kept in the run's record for debugging; no check reads it"
    )]
    pub(crate) partitions: u64,
    #[expect(
        dead_code,
        reason = "kept in the run's record for debugging; no check reads it"
    )]
    pub(crate) tape_len: usize,
    pub tape: Vec<u64>,
}

pub(crate) struct Sim<'a> {
    pub(crate) cfg: &'a Config,
    /// How many operations each client performs: drawn from the tape, so that shrinking can remove operations.
    pub(crate) ops_for_client: Vec<usize>,
    pub(crate) tape: Tape,
    pub(crate) world: World,
    pub(crate) now: u64,
    pub(crate) seq: u64,
    pub(crate) queue: BinaryHeap<Reverse<(u64, u64, usize)>>,
    pub(crate) events: Vec<Event>,
    pub(crate) replicas: Vec<Replica>,
    pub(crate) clients: Vec<Client>,
    pub(crate) history: Vec<Op<RegIn, RegOut>>,
    pub(crate) blocked: u64, // bitmask of nodes cut off from the rest; nodes 0..replicas are replicas, the rest clients
    pub(crate) hash: u64,
    pub(crate) count: u64,
    pub(crate) drops: u64,
    pub(crate) dups: u64,
    pub(crate) lost_writes: u64,
    pub(crate) lost_after_restart: u64,
    pub(crate) crashes: u64,
    pub(crate) partitions: u64,
    pub(crate) replica_set: HashMap<usize, ()>,
}

impl<'a> Sim<'a> {
    pub(crate) fn schedule(&mut self, delay: u64, ev: Event) {
        self.seq += 1;
        self.events.push(ev);
        self.queue
            .push(Reverse((self.now + delay, self.seq, self.events.len() - 1)));
    }

    pub(crate) fn majority(&self) -> usize {
        let n = self.cfg.replicas;
        if self.cfg.bugs.small_quorum {
            n / 2
        } else {
            n / 2 + 1
        }
    }

    pub(crate) fn node_of_client(&self, c: usize) -> usize {
        self.cfg.replicas + c
    }

    /// The operation id that travels in messages: the client and its operation counter.
    pub(crate) fn wire(c: usize, op: u64) -> u64 {
        (c as u64) << 32 | op
    }

    /// True `permille` times in 1000. The HIGH draws count, so that a 0 on the tape means "no fault".
    fn chance(&mut self, permille: u64) -> bool {
        self.tape.next(1000) >= 1000 - permille
    }

    /// Send a message through the faulty network.
    pub(crate) fn send(&mut self, from: usize, to: usize, msg: Msg) {
        let cut = (self.blocked >> from & 1) != (self.blocked >> to & 1);
        if cut || self.chance(self.world.drop_permille) {
            self.drops += 1;
            return;
        }
        let spread = self.world.max_delay - self.world.min_delay + 1;
        let delay = self.world.min_delay + self.tape.next(spread);
        let dup = self.chance(self.world.dup_permille);
        if dup {
            self.dups += 1;
            let d2 = self.world.min_delay + self.tape.next(spread);
            self.schedule(
                d2,
                Event::Deliver {
                    to,
                    from,
                    msg: msg.clone(),
                },
            );
        }
        self.schedule(delay, Event::Deliver { to, from, msg });
    }

    pub(crate) fn mix(&mut self, x: u64) {
        self.hash = (self.hash ^ x).wrapping_mul(0x100000001b3);
    }
}
