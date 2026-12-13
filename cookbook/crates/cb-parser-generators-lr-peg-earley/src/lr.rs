//! (b) LR: the LR(0) item-set automaton, SLR(1) ACTION/GOTO tables that reduce on FOLLOW, conflicts reported (not
//! hidden), yacc-style precedence and associativity, and the shift-reduce driver that builds a tree.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::grammar::{EOF, Grammar, Rule, Sym, Tree};

type Item = (usize, usize); // (rule, dot)

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Act {
    Shift(usize),
    Reduce(usize),
    Accept,
}
/// How operators of equal precedence group: `a-b-c` is `(a-b)-c` (left), `a^b^c` is `a^(b^c)` (right).
#[derive(Clone, Copy, PartialEq)]
pub enum Assoc {
    Left,
    Right,
}
/// Yacc-style precedence: operator -> (level, associativity). A higher level binds tighter.
pub struct Prec(pub(crate) HashMap<char, (u8, Assoc)>);

impl Prec {
    /// A precedence table from `(operator, level, associativity)` triples.
    pub fn new(table: &[(char, u8, Assoc)]) -> Prec {
        Prec(table.iter().map(|&(c, l, a)| (c, (l, a))).collect())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Conflict {
    pub(crate) state: usize,
    pub(crate) token: char,
    pub(crate) kind: &'static str,
    pub(crate) acts: Vec<Act>,
}

/// An SLR(1) parser: the ACTION and GOTO tables and every conflict found while building them.
pub struct Lr {
    pub(crate) g: Grammar, // augmented with S' -> S as the last rule
    pub(crate) action: Vec<BTreeMap<char, Act>>,
    goto: Vec<BTreeMap<usize, usize>>,
    pub(crate) conflicts: Vec<Conflict>,
    pub(crate) resolved_by_precedence: usize,
}

fn closure(g: &Grammar, items: &BTreeSet<Item>) -> BTreeSet<Item> {
    let mut set = items.clone();
    let mut work: Vec<Item> = set.iter().copied().collect();
    while let Some((r, d)) = work.pop() {
        if let Some(Sym::N(n)) = g.rules[r].rhs.get(d) {
            for r2 in g.rules_of(*n) {
                if set.insert((r2, 0)) {
                    work.push((r2, 0));
                }
            }
        }
    }
    set
}

fn goto_set(g: &Grammar, items: &BTreeSet<Item>, s: Sym) -> BTreeSet<Item> {
    let moved: BTreeSet<Item> = items
        .iter()
        .filter(|&&(r, d)| g.rules[r].rhs.get(d) == Some(&s))
        .map(|&(r, d)| (r, d + 1))
        .collect();
    closure(g, &moved)
}

/// The LR(0) automaton: states are closed item sets, edges are grammar symbols.
/// (state, symbol) -> next state: the edges of the LR(0) automaton.
type Transitions = BTreeMap<(usize, Sym), usize>;

fn build_states(g: &Grammar) -> (Vec<BTreeSet<Item>>, Transitions) {
    let aug = g.rules.len() - 1;
    let mut states = vec![closure(g, &BTreeSet::from([(aug, 0)]))];
    let mut index: HashMap<BTreeSet<Item>, usize> = HashMap::from([(states[0].clone(), 0)]);
    let mut edges = BTreeMap::new();
    let mut i = 0;
    while i < states.len() {
        let syms: BTreeSet<Sym> = states[i]
            .iter()
            .filter_map(|&(r, d)| g.rules[r].rhs.get(d).copied())
            .collect();
        for s in syms {
            let target = goto_set(g, &states[i], s);
            let next = states.len();
            let id = *index.entry(target.clone()).or_insert(next);
            if id == next {
                states.push(target);
            }
            edges.insert((i, s), id);
        }
        i += 1;
    }
    (states, edges)
}

impl Lr {
    /// Table cells that hold two actions and were not resolved by precedence.
    pub fn conflict_count(&self) -> usize {
        self.conflicts.len()
    }

    /// States of the LR(0) automaton.
    pub fn states(&self) -> usize {
        self.action.len()
    }
}

pub fn build_slr(user: &Grammar, prec: Option<&Prec>) -> Lr {
    let mut g = user.clone();
    let aug_nt = g.names.len();
    g.names.push('\'');
    g.rules.push(Rule {
        lhs: aug_nt,
        rhs: vec![Sym::N(user.start)],
    });
    g.start = aug_nt;
    let aug = g.rules.len() - 1;
    let nullable = g.nullable();
    let first = g.first(&nullable);
    let follow = g.follow(&nullable, &first);
    let (states, edges) = build_states(&g);

    let mut action = vec![];
    let mut goto = vec![BTreeMap::new(); states.len()];
    let (mut conflicts, mut resolved) = (vec![], 0);
    for (&(s, sym), &t) in &edges {
        if let Sym::N(n) = sym {
            goto[s].insert(n, t);
        }
    }
    for (s, items) in states.iter().enumerate() {
        let mut cells: BTreeMap<char, BTreeSet<Act>> = BTreeMap::new();
        for &(r, d) in items {
            match g.rules[r].rhs.get(d) {
                Some(Sym::T(c)) => {
                    cells
                        .entry(*c)
                        .or_default()
                        .insert(Act::Shift(edges[&(s, Sym::T(*c))]));
                }
                Some(Sym::N(_)) => {}
                None if r == aug => {
                    cells.entry(EOF).or_default().insert(Act::Accept);
                }
                None => {
                    for &c in &follow[g.rules[r].lhs] {
                        cells.entry(c).or_default().insert(Act::Reduce(r));
                    }
                }
            }
        }
        let mut row = BTreeMap::new();
        for (tok, acts) in cells {
            if acts.len() == 1 {
                row.insert(tok, *acts.iter().next().unwrap());
                continue;
            }
            let shift = acts.iter().find(|a| matches!(a, Act::Shift(_))).copied();
            let reduces: Vec<Act> = acts
                .iter()
                .filter(|a| matches!(a, Act::Reduce(_)))
                .copied()
                .collect();
            // Yacc rule: a shift/reduce conflict is resolved by comparing the rule's precedence (its last terminal) with the token's.
            if let (Some(sh), [Act::Reduce(r)], Some(p)) = (shift, reduces.as_slice(), prec) {
                let rule_tok = g.rules[*r]
                    .rhs
                    .iter()
                    .rev()
                    .find_map(|s| if let Sym::T(c) = s { Some(*c) } else { None });
                if let (Some((rp, ra)), Some((tp, _))) =
                    (rule_tok.and_then(|c| p.0.get(&c)), p.0.get(&tok))
                {
                    let reduce_wins = rp > tp || (rp == tp && *ra == Assoc::Left);
                    row.insert(tok, if reduce_wins { Act::Reduce(*r) } else { sh });
                    resolved += 1;
                    continue;
                }
            }
            let kind = if shift.is_some() {
                "shift/reduce"
            } else {
                "reduce/reduce"
            };
            conflicts.push(Conflict {
                state: s,
                token: tok,
                kind,
                acts: acts.iter().copied().collect(),
            });
            row.insert(tok, shift.unwrap_or(reduces[0])); // yacc defaults: prefer shift, else the earlier rule
        }
        action.push(row);
    }
    Lr {
        g,
        action,
        goto,
        conflicts,
        resolved_by_precedence: resolved,
    }
}

pub fn lr_parse(lr: &Lr, input: &str) -> Result<Tree, String> {
    let chars: Vec<char> = input.chars().chain([EOF]).collect();
    let mut stack: Vec<(usize, Option<Tree>)> = vec![(0, None)];
    let mut pos = 0;
    loop {
        let state = stack.last().unwrap().0;
        match lr.action[state].get(&chars[pos]) {
            None => {
                return Err(format!(
                    "syntax error at position {pos} (unexpected `{}`)",
                    chars[pos]
                ));
            }
            Some(Act::Shift(t)) => {
                stack.push((*t, Some(Tree::Leaf(chars[pos]))));
                pos += 1;
            }
            Some(Act::Reduce(r)) => {
                let rule = &lr.g.rules[*r];
                let kids: Vec<Tree> = stack
                    .split_off(stack.len() - rule.rhs.len())
                    .into_iter()
                    .map(|(_, t)| t.unwrap())
                    .collect();
                let top = stack.last().unwrap().0;
                stack.push((lr.goto[top][&rule.lhs], Some(Tree::Node(rule.lhs, kids))));
            }
            Some(Act::Accept) => return Ok(stack.pop().unwrap().1.unwrap()),
        }
    }
}

pub(crate) fn print_table(lr: &Lr) {
    let mut terms: BTreeSet<char> = lr.action.iter().flat_map(|r| r.keys().copied()).collect();
    terms.remove(&EOF);
    let cols: Vec<char> = terms.into_iter().chain([EOF]).collect();
    let nts: Vec<usize> = (0..lr.g.names.len() - 1).collect();
    print!("      ACTION:");
    cols.iter().for_each(|c| print!("{c:>5}"));
    print!("  | GOTO:");
    nts.iter().for_each(|&n| print!("{:>4}", lr.g.names[n]));
    println!();
    for s in 0..lr.action.len() {
        print!("      state {s:>2}:");
        for c in &cols {
            let cell = match lr.action[s].get(c) {
                Some(Act::Shift(t)) => format!("s{t}"),
                Some(Act::Reduce(r)) => format!("r{r}"),
                Some(Act::Accept) => "acc".into(),
                None => ".".into(),
            };
            print!("{cell:>5}");
        }
        print!("  |       ");
        for n in &nts {
            print!(
                "{:>4}",
                lr.goto[s]
                    .get(n)
                    .map(|t| t.to_string())
                    .unwrap_or(".".into())
            );
        }
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_left_recursive_grammar_is_fine_for_lr() {
        let lr = build_slr(&Grammar::parse("E->E+n|n"), None);
        assert_eq!((lr.states(), lr.conflict_count()), (5, 0));
        assert_eq!(lr_parse(&lr, "n+n+n").unwrap().shape(), "((n + n) + n)");
    }

    #[test]
    fn a_bad_input_is_an_error_not_a_panic() {
        let lr = build_slr(&Grammar::parse("E->E+n|n"), None);
        for bad in ["", "+", "n+", "nn", "n+x"] {
            assert!(lr_parse(&lr, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn right_associativity_groups_to_the_right() {
        let g = Grammar::parse("E->E^E|n");
        let left = build_slr(&g, Some(&Prec::new(&[('^', 1, Assoc::Left)])));
        let right = build_slr(&g, Some(&Prec::new(&[('^', 1, Assoc::Right)])));
        assert_eq!(lr_parse(&left, "n^n^n").unwrap().shape(), "((n ^ n) ^ n)");
        assert_eq!(lr_parse(&right, "n^n^n").unwrap().shape(), "(n ^ (n ^ n))");
    }
}
