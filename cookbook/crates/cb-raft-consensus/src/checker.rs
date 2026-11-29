//! The invariant checker: a global observer that runs after every single event. It sees every node's persistent log
//! (even a crashed node's disk) and keeps the history no single node has: who led each term, and the committed prefix.

use std::collections::BTreeMap;

use crate::N;
use crate::protocol::{Entry, Node, Role};

/// Global observer. It sees every node's persistent log (even a crashed node's disk) and checks the paper's Figure 3 after
/// every event. It keeps the history that no single node has: leaders per term and the globally committed prefix.
pub(crate) struct Checker {
    leader_of_term: BTreeMap<u64, usize>,
    pub(crate) committed: Vec<Entry>,
    seen_commit: Vec<(u32, usize)>,
    pub(crate) checks: u64,
}

impl Checker {
    pub(crate) fn new() -> Checker {
        Checker {
            leader_of_term: BTreeMap::new(),
            committed: Vec::new(),
            seen_commit: vec![(0, 0); N],
            checks: 0,
        }
    }

    pub(crate) fn check(&mut self, nodes: &[Node]) -> Result<(), String> {
        self.checks += 1;
        self.election_safety(nodes)?;
        self.commit_rules(nodes)?;
        self.state_machine_safety(nodes)?;
        self.leader_completeness(nodes)?;
        self.log_matching(nodes)
    }

    fn election_safety(&mut self, nodes: &[Node]) -> Result<(), String> {
        for (i, n) in nodes.iter().enumerate() {
            if n.up && n.role == Role::Leader {
                let prev = *self.leader_of_term.entry(n.p.term).or_insert(i);
                if prev != i {
                    return Err(format!(
                        "ELECTION SAFETY: nodes {prev} and {i} both lead term {}",
                        n.p.term
                    ));
                }
            }
        }
        Ok(())
    }

    /// Commit index is monotonic within an incarnation and never beyond the log; the global committed prefix only grows
    /// and every node's committed entries agree with it.
    fn commit_rules(&mut self, nodes: &[Node]) -> Result<(), String> {
        for (i, n) in nodes.iter().enumerate() {
            let (inc, seen) = self.seen_commit[i];
            let base = if inc == n.incarnation { seen } else { 0 };
            if n.commit < base {
                return Err(format!(
                    "COMMIT MONOTONIC: node {i} commit went {base} -> {}",
                    n.commit
                ));
            }
            if n.commit > n.last_index() || n.applied.len() != n.commit {
                return Err(format!(
                    "node {i}: commit {} beyond log {} or unapplied",
                    n.commit,
                    n.last_index()
                ));
            }
            self.seen_commit[i] = (n.incarnation, n.commit);
            for idx in 0..n.commit {
                let e = &n.p.log[idx];
                match self.committed.get(idx) {
                    Some(c) if c != e => {
                        return Err(format!(
                            "STATE MACHINE SAFETY: index {} committed as {c:?} and as {e:?}",
                            idx + 1
                        ));
                    }
                    Some(_) => {}
                    None => self.committed.push(e.clone()),
                }
            }
        }
        Ok(())
    }

    fn state_machine_safety(&self, nodes: &[Node]) -> Result<(), String> {
        let longest = nodes
            .iter()
            .map(|n| &n.applied)
            .max_by_key(|a| a.len())
            .unwrap();
        for (i, n) in nodes.iter().enumerate() {
            if n.applied[..] != longest[..n.applied.len()] {
                return Err(format!(
                    "STATE MACHINE SAFETY: node {i} applied sequence is not a prefix of the longest"
                ));
            }
        }
        Ok(())
    }

    /// Every leader of term T holds every entry committed in a term <= T.
    fn leader_completeness(&self, nodes: &[Node]) -> Result<(), String> {
        for (i, n) in nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.up && n.role == Role::Leader)
        {
            for (idx, c) in self.committed.iter().enumerate() {
                if c.term > n.p.term {
                    break;
                }
                if n.p.log.get(idx) != Some(c) {
                    return Err(format!(
                        "LEADER COMPLETENESS: leader {i} (term {}) lacks committed entry {} {c:?}",
                        n.p.term,
                        idx + 1
                    ));
                }
            }
        }
        Ok(())
    }

    /// Same (index, term) in two logs => identical prefixes. The highest agreeing index covers all lower ones.
    fn log_matching(&self, nodes: &[Node]) -> Result<(), String> {
        for a in 0..N {
            for b in a + 1..N {
                let (la, lb) = (&nodes[a].p.log, &nodes[b].p.log);
                let top = (0..la.len().min(lb.len()))
                    .rev()
                    .find(|&i| la[i].term == lb[i].term);
                if let Some(i) = top
                    && la[..=i] != lb[..=i]
                {
                    return Err(format!(
                        "LOG MATCHING: nodes {a} and {b} agree on term at index {} but differ before",
                        i + 1
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Cmd;

    fn nodes() -> Vec<Node> {
        (0..N).map(|_| Node::new()).collect()
    }

    #[test]
    fn two_leaders_in_one_term_are_caught() {
        let mut ns = nodes();
        for i in [1, 3] {
            ns[i].role = Role::Leader;
            ns[i].p.term = 4;
        }
        let err = Checker::new().check(&ns).unwrap_err();
        assert!(err.starts_with("ELECTION SAFETY"), "{err}");
    }

    #[test]
    fn logs_that_agree_on_a_term_but_differ_before_it_are_caught() {
        let mut ns = nodes();
        let e = |term, k| Entry {
            term,
            cmd: Cmd::Put(k, k),
        };
        ns[0].p.log = vec![e(1, 1), e(2, 2)];
        ns[1].p.log = vec![e(1, 9), e(2, 2)];
        let err = Checker::new().check(&ns).unwrap_err();
        assert!(err.starts_with("LOG MATCHING"), "{err}");
    }

    #[test]
    fn a_fresh_cluster_passes_every_check() {
        let mut chk = Checker::new();
        assert_eq!(chk.check(&nodes()), Ok(()));
        assert_eq!(chk.checks, 1);
    }
}
