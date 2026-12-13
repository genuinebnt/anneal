//! (c) Earley: a chart of items `rule . dot @origin`, filled by the predictor, scanner and completer. It accepts
//! any context-free grammar. Over the finished chart we count parse trees, or enumerate them.

use std::collections::{HashMap, HashSet};

use crate::grammar::{Grammar, Sym, Tree};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct EItem {
    rule: usize,
    dot: usize,
    origin: usize,
}

/// The finished Earley chart: one item set per input position, the completed spans, and the work it took.
pub struct Chart {
    sets: Vec<Vec<EItem>>,
    pub(crate) done: HashSet<(usize, usize, usize)>, // completed (nonterminal, from, to)
    pub(crate) accepted: bool,
    pub(crate) ops: u64,
}

impl Chart {
    /// Whether the whole input derives from the start symbol.
    pub fn accepted(&self) -> bool {
        self.accepted
    }

    /// Items in the chart, over all positions. For an unambiguous grammar this grows about linearly with the input.
    pub fn items(&self) -> usize {
        self.sets.iter().map(Vec::len).sum()
    }
}

pub fn earley(g: &Grammar, input: &[char]) -> Chart {
    let n = input.len();
    let nullable = g.nullable();
    let mut sets: Vec<Vec<EItem>> = vec![vec![]; n + 1];
    let mut seen: Vec<HashSet<EItem>> = vec![HashSet::new(); n + 1];
    let mut ops = 0u64;
    let mut add = |sets: &mut Vec<Vec<EItem>>, i: usize, it: EItem| {
        if seen[i].insert(it) {
            sets[i].push(it);
        }
    };
    for r in g.rules_of(g.start) {
        add(
            &mut sets,
            0,
            EItem {
                rule: r,
                dot: 0,
                origin: 0,
            },
        );
    }
    for i in 0..=n {
        let mut k = 0;
        while k < sets[i].len() {
            let it = sets[i][k];
            k += 1;
            ops += 1;
            let rule = &g.rules[it.rule];
            let adv = EItem {
                dot: it.dot + 1,
                ..it
            };
            match rule.rhs.get(it.dot) {
                None => {
                    // COMPLETER: everything that was waiting for this nonterminal at `origin` can advance.
                    let mut j = 0;
                    while j < sets[it.origin].len() {
                        ops += 1;
                        let w = sets[it.origin][j];
                        j += 1;
                        if g.rules[w.rule].rhs.get(w.dot) == Some(&Sym::N(rule.lhs)) {
                            add(
                                &mut sets,
                                i,
                                EItem {
                                    dot: w.dot + 1,
                                    ..w
                                },
                            );
                        }
                    }
                }
                Some(Sym::N(nt)) => {
                    // PREDICTOR (with the nullable shortcut so empty derivations are not missed).
                    for r2 in g.rules_of(*nt) {
                        add(
                            &mut sets,
                            i,
                            EItem {
                                rule: r2,
                                dot: 0,
                                origin: i,
                            },
                        );
                    }
                    if nullable[*nt] {
                        add(&mut sets, i, adv);
                    }
                }
                Some(Sym::T(c)) => {
                    // SCANNER
                    if input.get(i) == Some(c) {
                        add(&mut sets, i + 1, adv);
                    }
                }
            }
        }
    }
    let mut done = HashSet::new();
    for (j, set) in sets.iter().enumerate() {
        for it in set {
            if it.dot == g.rules[it.rule].rhs.len() {
                done.insert((g.rules[it.rule].lhs, it.origin, j));
            }
        }
    }
    let accepted = done.contains(&(g.start, 0, n));
    Chart {
        sets,
        done,
        accepted,
        ops,
    }
}

/// Number of distinct parse trees of `nt` over input[i..j], by memoised search through the completed-span set.
pub(crate) struct Counter<'a> {
    g: &'a Grammar,
    input: &'a [char],
    done: &'a HashSet<(usize, usize, usize)>,
    memo_nt: HashMap<(usize, usize, usize), u128>,
    memo_seq: HashMap<(usize, usize, usize, usize), u128>,
}
impl Counter<'_> {
    pub(crate) fn trees(&mut self, nt: usize, i: usize, j: usize) -> u128 {
        if !self.done.contains(&(nt, i, j)) {
            return 0;
        }
        if let Some(&v) = self.memo_nt.get(&(nt, i, j)) {
            return v;
        }
        self.memo_nt.insert((nt, i, j), 0); // cycle guard: assumes no cyclic derivations (A =>+ A)
        let total = self
            .g
            .rules_of(nt)
            .into_iter()
            .map(|r| self.seq(r, 0, i, j))
            .sum();
        self.memo_nt.insert((nt, i, j), total);
        total
    }
    pub(crate) fn seq(&mut self, r: usize, d: usize, i: usize, j: usize) -> u128 {
        let g = self.g;
        match g.rules[r].rhs.get(d) {
            None => (i == j) as u128,
            Some(Sym::T(c)) => {
                (i < j && self.input[i] == *c) as u128 * self.seq(r, d + 1, i + 1, j)
            }
            Some(Sym::N(n)) => {
                if let Some(&v) = self.memo_seq.get(&(r, d, i, j)) {
                    return v;
                }
                let v = (i..=j)
                    .map(|k| match self.trees(*n, i, k) {
                        0 => 0,
                        heads => heads * self.seq(r, d + 1, k, j),
                    })
                    .sum();
                self.memo_seq.insert((r, d, i, j), v);
                v
            }
        }
    }
}
pub fn count_trees(g: &Grammar, input: &[char], chart: &Chart) -> u128 {
    let mut c = Counter {
        g,
        input,
        done: &chart.done,
        memo_nt: HashMap::new(),
        memo_seq: HashMap::new(),
    };
    c.trees(g.start, 0, input.len())
}

pub(crate) fn all_trees(
    g: &Grammar,
    input: &[char],
    done: &HashSet<(usize, usize, usize)>,
    nt: usize,
    i: usize,
    j: usize,
) -> Vec<Tree> {
    if !done.contains(&(nt, i, j)) {
        return vec![];
    }
    let mut out = vec![];
    for r in g.rules_of(nt) {
        for kids in seq_trees(g, input, done, r, 0, i, j) {
            out.push(Tree::Node(nt, kids));
        }
    }
    out
}
fn seq_trees(
    g: &Grammar,
    input: &[char],
    done: &HashSet<(usize, usize, usize)>,
    r: usize,
    d: usize,
    i: usize,
    j: usize,
) -> Vec<Vec<Tree>> {
    match g.rules[r].rhs.get(d) {
        None => {
            if i == j {
                vec![vec![]]
            } else {
                vec![]
            }
        }
        Some(Sym::T(c)) => {
            if i < j && input[i] == *c {
                seq_trees(g, input, done, r, d + 1, i + 1, j)
                    .into_iter()
                    .map(|mut t| {
                        t.insert(0, Tree::Leaf(*c));
                        t
                    })
                    .collect()
            } else {
                vec![]
            }
        }
        Some(Sym::N(n)) => {
            let mut out = vec![];
            for k in i..=j {
                // Prune with the chart, and compute tails BEFORE heads: with k == j the head would re-derive the
                // same span (S -> S S) and recurse forever, but its tail is then empty so we never get there.
                if !done.contains(&(*n, i, k)) {
                    continue;
                }
                let tails = seq_trees(g, input, done, r, d + 1, k, j);
                if tails.is_empty() {
                    continue;
                }
                for head in all_trees(g, input, done, *n, i, k) {
                    for tail in &tails {
                        let mut v = vec![head.clone()];
                        v.extend(tail.iter().cloned());
                        out.push(v);
                    }
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn a_nullable_grammar_accepts_the_empty_input() {
        let g = Grammar::parse("S->(S)S|_");
        assert!(earley(&g, &[]).accepted);
        assert!(earley(&g, &chars("(()())")).accepted);
        assert!(!earley(&g, &chars("(()")).accepted);
    }

    #[test]
    fn counting_and_enumerating_agree() {
        let g = Grammar::parse("E->E+E|n");
        let input = chars("n+n+n+n");
        let chart = earley(&g, &input);
        let trees = all_trees(&g, &input, &chart.done, g.start, 0, input.len());
        assert_eq!(count_trees(&g, &input, &chart), 5, "Catalan(3)");
        assert_eq!(trees.len(), 5);
    }
}
