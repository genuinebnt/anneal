//! The network and the disk. A message may be dropped, delayed, duplicated or cut by a partition. A disk write gets a
//! ticket and becomes durable later, when `FsyncDone` fires; a reply that depends on it waits in the outbox until then.
//! A failed fsync crashes the node, a crash may leave a torn write, and a restart rebuilds the node from its disk.

use crate::sim::Sim;
use crate::state::{Durable, Ev, Msg, Node, Role};

impl Sim {
    pub(crate) fn linked(&self, a: usize, b: usize) -> bool {
        self.group[a] == self.group[b]
    }
    pub(crate) fn send(&mut self, from: usize, to: usize, msg: Msg) {
        if !self.linked(from, to) || (!self.reliable && self.rng.pm(60)) {
            self.tr("drop", from as u64, to as u64, 0);
            return;
        }
        let mut d = 1 + self.rng.below(4);
        if self.buggify(10) {
            d += 25; // delay spike: reorders against later messages
        }
        self.after(
            d,
            Ev::Deliver {
                to,
                from,
                msg: msg.clone(),
            },
        );
        if !self.reliable && self.rng.pm(40) {
            let d2 = 1 + self.rng.below(6);
            self.after(d2, Ev::Deliver { to, from, msg });
        }
    }
    /// Start writing the node's persistent state; it becomes durable when FsyncDone fires. Returns the ticket.
    pub(crate) fn persist(&mut self, n: usize) -> u64 {
        self.next_ticket += 1;
        let t = self.next_ticket;
        let snap = Durable {
            term: self.nodes[n].term,
            voted: self.nodes[n].voted,
            log: self.nodes[n].log.clone(),
        };
        self.nodes[n].inflight.push((t, snap));
        self.nodes[n].last_ticket = t;
        let mut d = 1 + self.rng.below(3);
        if self.buggify(50) {
            d += 15; // a slow disk widens the window between "written" and "durable"
        }
        let epoch = self.nodes[n].epoch;
        self.after(
            d,
            Ev::FsyncDone {
                node: n,
                epoch,
                ticket: t,
            },
        );
        t
    }
    /// Send `msg` once the state it depends on (`ticket`) is durable.
    pub(crate) fn reply_after(&mut self, n: usize, ticket: u64, to: usize, msg: Msg) {
        if ticket <= self.nodes[n].durable_ticket {
            self.send(n, to, msg);
        } else {
            self.nodes[n].deferred.push((ticket, to, msg));
        }
    }
    pub(crate) fn fsync_done(&mut self, n: usize, ticket: u64) {
        if self.nodes[n].durable_ticket >= ticket {
            return;
        }
        // `reliable` is set by the T_END heal. Every injected fault must respect it, or the liveness phase is not fault free.
        if !self.reliable && self.rng.pm(8) {
            self.tr("fsync-fail", n as u64, ticket, 0);
            let down = 10 + self.rng.below(20);
            self.crash(n, down); // fsyncgate: a failed fsync must be fatal, never retried as if nothing happened
            return;
        }
        let nd = &mut self.nodes[n];
        let pos = nd.inflight.iter().position(|(t, _)| *t == ticket).unwrap();
        nd.disk = nd.inflight[pos].1.clone();
        nd.inflight.drain(..=pos);
        nd.durable_ticket = ticket;
        let (ready, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut nd.deferred)
            .into_iter()
            .partition(|(t, _, _)| *t <= ticket);
        nd.deferred = rest;
        self.tr("fsync", n as u64, ticket, 0);
        let acked = ready
            .iter()
            .any(|(_, _, m)| matches!(m, Msg::AppendResp { success: true, .. }));
        for (_, to, m) in ready {
            self.send(n, to, m);
        }
        if acked && self.buggify(30) {
            // die right after a DURABLE ack: harmless when the order is right (compare AckBeforeFsync in `on_append`)
            let down = 5 + self.rng.below(30);
            self.crash(n, down);
            return;
        }
        if self.nodes[n].role == Role::Leader {
            self.leader_try_commit(n); // our own durable log grew: it may complete a quorum
        }
    }
    pub(crate) fn crash(&mut self, n: usize, down_for: u64) {
        if !self.nodes[n].up {
            return;
        }
        self.tr("crash", n as u64, down_for, 0);
        // torn writes: an in-flight append may have reached the disk as a valid prefix
        let inflight = std::mem::take(&mut self.nodes[n].inflight);
        for (_, snap) in inflight {
            if self.rng.pm(400) {
                let common = self.nodes[n]
                    .disk
                    .log
                    .iter()
                    .zip(&snap.log)
                    .take_while(|(a, b)| a == b)
                    .count();
                let keep = common + self.rng.below((snap.log.len() - common) as u64 + 1) as usize;
                let mut torn = snap.clone();
                torn.log.truncate(keep);
                if self.rng.pm(500) {
                    torn.term = self.nodes[n].disk.term;
                    torn.voted = self.nodes[n].disk.voted;
                }
                if torn.term >= self.nodes[n].disk.term {
                    self.nodes[n].disk = torn;
                }
            }
        }
        let nd = &mut self.nodes[n];
        nd.up = false;
        nd.epoch += 1;
        nd.deferred.clear();
        self.after(down_for, Ev::Restart { node: n });
    }
    pub(crate) fn restart(&mut self, n: usize) {
        let d = self.nodes[n].disk.clone();
        let ed = self.now + 30 + self.rng.below(40);
        let nd = &mut self.nodes[n];
        let epoch = nd.epoch;
        *nd = Node {
            epoch,
            disk: d.clone(),
            ..Node::new()
        };
        nd.term = d.term;
        nd.voted = d.voted;
        nd.log = d.log;
        nd.election_deadline = ed;
        self.tr("restart", n as u64, self.nodes[n].log.len() as u64, 0);
        self.after(1, Ev::Tick { node: n, epoch });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Variant;
    use crate::state::Entry;

    #[test]
    fn a_reply_waits_until_the_state_it_depends_on_is_durable() {
        let mut s = Sim::new(1, Variant::Correct, &vec![], false);
        (s.reliable, s.buggify_on) = (true, false);
        s.nodes[0].log.push(Entry { term: 1, op: None });
        let ticket = s.persist(0);
        s.reply_after(
            0,
            ticket,
            1,
            Msg::VoteResp {
                term: 1,
                granted: true,
            },
        );
        assert_eq!(
            s.nodes[0].deferred.len(),
            1,
            "not durable yet: the reply waits"
        );
        assert!(s.nodes[0].disk.log.is_empty());
        s.fsync_done(0, ticket);
        assert!(s.nodes[0].deferred.is_empty(), "durable: the reply is sent");
        assert_eq!(s.nodes[0].disk.log.len(), 1);
    }

    #[test]
    fn a_restart_rebuilds_the_node_from_its_disk_only() {
        let mut s = Sim::new(1, Variant::Correct, &vec![], false);
        s.nodes[2].disk.term = 4;
        s.nodes[2].term = 9; // never made durable
        s.nodes[2].inflight.clear();
        s.crash(2, 10);
        assert!(!s.nodes[2].up);
        s.restart(2);
        assert!(s.nodes[2].up);
        assert_eq!(s.nodes[2].term, 4);
    }
}
