//! The main loop: take the next event, check log matching every 20 ticks, dispatch. External events from the plan land
//! here too; the heal at T_END turns every fault off and restarts every node. `liveness` asks for a completed probe and
//! converged replicas.

use crate::plan::Ext;
use crate::sim::Sim;
use crate::state::Ev;
use crate::{N, PROBE, T_END, T_STOP};

impl Sim {
    fn check_log_matching(&mut self) {
        for a in 0..N {
            for b in a + 1..N {
                let (la, lb) = (&self.nodes[a].log, &self.nodes[b].log);
                let m = la.len().min(lb.len());
                let mut agree_from_top = None;
                for i in (0..m).rev() {
                    if la[i].term == lb[i].term {
                        agree_from_top = Some(i);
                        break;
                    }
                }
                if let Some(top) = agree_from_top
                    && la[..=top] != lb[..=top]
                {
                    self.violate(format!(
                        "LOG MATCHING: nodes {a} and {b} share term at #{} but differ before",
                        top + 1
                    ));
                }
            }
        }
    }
    fn ext(&mut self, e: Ext) {
        match e {
            Ext::Crash { node, down_for } => self.crash(node, down_for),
            Ext::Partition { group } => {
                self.group = group;
                self.tr(
                    "partition",
                    group[0] as u64,
                    group[1] as u64,
                    group[2] as u64,
                );
            }
            Ext::Heal => {
                self.group = [0; N];
                self.tr("heal", 0, 0, 0);
                if self.now >= T_END {
                    self.reliable = true;
                    self.buggify_on = false;
                    for n in 0..N {
                        if !self.nodes[n].up {
                            self.queue
                                .retain(|_, ev| !matches!(ev, Ev::Restart { node } if *node == n));
                            self.restart(n);
                        }
                    }
                }
            }
            Ext::Op(_) => unreachable!(),
        }
    }
    pub(crate) fn run(&mut self) {
        let mut next_check = 20;
        while let Some((&(t, k), _)) = self.queue.iter().next() {
            if t > T_STOP || self.violation.is_some() {
                break;
            }
            let ev = self.queue.remove(&(t, k)).unwrap();
            self.now = t;
            self.handled += 1;
            if self.now >= next_check {
                next_check += 20;
                self.check_log_matching();
            }
            match ev {
                Ev::Deliver { to, from, msg } => {
                    self.tr("deliver", from as u64, to as u64, 0);
                    self.handle(to, from, msg);
                }
                Ev::Tick { node, epoch } => {
                    if self.nodes[node].up && self.nodes[node].epoch == epoch {
                        self.tick(node);
                    }
                }
                Ev::FsyncDone {
                    node,
                    epoch,
                    ticket,
                } => {
                    if self.nodes[node].up && self.nodes[node].epoch == epoch {
                        self.fsync_done(node, ticket);
                    }
                }
                Ev::Ext(e) => self.ext(e),
                Ev::Restart { node } => self.restart(node), // Node::new() inside sets `up`
                other => self.client_event(other),
            }
        }
    }
    pub(crate) fn probe_latency(&self) -> Option<u64> {
        self.history
            .get(&PROBE)
            .and_then(|h| h.ret.map(|_| h.done_at - h.started))
    }
    pub(crate) fn liveness(&self) -> bool {
        let probe_ok = self.probe_latency().is_some();
        let up = self.nodes.iter().all(|n| n.up);
        let same = self
            .nodes
            .iter()
            .all(|n| n.kv == self.nodes[0].kv && n.commit == self.nodes[0].commit);
        probe_ok && up && same
    }
}
