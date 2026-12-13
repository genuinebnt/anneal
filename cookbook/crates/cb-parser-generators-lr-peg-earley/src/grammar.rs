//! Context-free grammars in one notation (`E->E+T|T;T->T*F|F;F->(E)|n`, uppercase = nonterminal, `_` = empty),
//! NULLABLE, FIRST and FOLLOW, and the parse tree all engines produce.

use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub(crate) enum Sym {
    T(char),
    N(usize),
}
#[derive(Clone, Debug)]
pub(crate) struct Rule {
    pub(crate) lhs: usize,
    pub(crate) rhs: Vec<Sym>,
}
/// A context-free grammar. Build one with `Grammar::parse("E->E+T|T;T->T*F|F;F->(E)|n")`.
#[derive(Clone, Debug)]
pub struct Grammar {
    pub(crate) names: Vec<char>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) start: usize,
}
pub(crate) const EOF: char = '$';

impl Grammar {
    pub fn parse(spec: &str) -> Grammar {
        let lines: Vec<String> = spec
            .split(';')
            .map(|s| s.chars().filter(|c| !c.is_whitespace()).collect::<String>())
            .filter(|s| !s.is_empty())
            .collect();
        let mut names: Vec<char> = vec![];
        for l in &lines {
            let c = l.chars().next().unwrap();
            if !names.contains(&c) {
                names.push(c);
            }
        }
        let mut rules = vec![];
        for l in &lines {
            let (lhs, rhs) = l.split_once("->").expect("rule needs ->");
            let li = names.iter().position(|&c| lhs.starts_with(c)).unwrap();
            for alt in rhs.split('|') {
                let syms = alt
                    .chars()
                    .filter(|&c| c != '_')
                    .map(|c| {
                        if c.is_ascii_uppercase() {
                            Sym::N(
                                names
                                    .iter()
                                    .position(|&x| x == c)
                                    .expect("undefined nonterminal"),
                            )
                        } else {
                            Sym::T(c)
                        }
                    })
                    .collect();
                rules.push(Rule { lhs: li, rhs: syms });
            }
        }
        Grammar {
            names,
            rules,
            start: 0,
        }
    }
    pub(crate) fn rule_text(&self, r: usize) -> String {
        let rhs: String = self.rules[r]
            .rhs
            .iter()
            .map(|s| self.sym_char(*s))
            .collect();
        format!(
            "{} -> {}",
            self.names[self.rules[r].lhs],
            if rhs.is_empty() {
                "ε".to_string()
            } else {
                rhs
            }
        )
    }
    fn sym_char(&self, s: Sym) -> char {
        match s {
            Sym::T(c) => c,
            Sym::N(n) => self.names[n],
        }
    }
    pub(crate) fn rules_of(&self, nt: usize) -> Vec<usize> {
        (0..self.rules.len())
            .filter(|&r| self.rules[r].lhs == nt)
            .collect()
    }
    pub(crate) fn nullable(&self) -> Vec<bool> {
        let mut nu = vec![false; self.names.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for r in &self.rules {
                if !nu[r.lhs] && r.rhs.iter().all(|s| matches!(s, Sym::N(n) if nu[*n])) {
                    nu[r.lhs] = true;
                    changed = true;
                }
            }
        }
        nu
    }
    /// FIRST of a symbol string, plus whether the whole string can vanish.
    fn first_seq(
        &self,
        syms: &[Sym],
        nullable: &[bool],
        first: &[BTreeSet<char>],
    ) -> (BTreeSet<char>, bool) {
        let mut out = BTreeSet::new();
        for s in syms {
            match s {
                Sym::T(c) => {
                    out.insert(*c);
                    return (out, false);
                }
                Sym::N(n) => {
                    out.extend(first[*n].iter().copied());
                    if !nullable[*n] {
                        return (out, false);
                    }
                }
            }
        }
        (out, true)
    }
    pub(crate) fn first(&self, nullable: &[bool]) -> Vec<BTreeSet<char>> {
        let mut first = vec![BTreeSet::new(); self.names.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for r in &self.rules {
                let (f, _) = self.first_seq(&r.rhs, nullable, &first);
                for c in f {
                    changed |= first[r.lhs].insert(c);
                }
            }
        }
        first
    }
    /// FOLLOW(B) gets FIRST(beta) for every `A -> alpha B beta`, and FOLLOW(A) when beta can vanish.
    pub(crate) fn follow(
        &self,
        nullable: &[bool],
        first: &[BTreeSet<char>],
    ) -> Vec<BTreeSet<char>> {
        let mut follow = vec![BTreeSet::new(); self.names.len()];
        follow[self.start].insert(EOF);
        let mut changed = true;
        while changed {
            changed = false;
            for r in &self.rules {
                for (i, s) in r.rhs.iter().enumerate() {
                    if let Sym::N(b) = s {
                        let (f, all_null) = self.first_seq(&r.rhs[i + 1..], nullable, first);
                        let mut add: BTreeSet<char> = f;
                        if all_null {
                            add.extend(follow[r.lhs].iter().copied());
                        }
                        for c in add {
                            changed |= follow[*b].insert(c);
                        }
                    }
                }
            }
        }
        follow
    }
}

/// A parse tree: every engine builds the same kind, so their trees can be compared.
#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    Leaf(char),
    Node(usize, Vec<Tree>),
}
impl Tree {
    pub fn show(&self, g: &Grammar) -> String {
        match self {
            Tree::Leaf(c) => c.to_string(),
            Tree::Node(nt, ch) => {
                let kids: Vec<String> = ch.iter().map(|c| c.show(g)).collect();
                if kids.is_empty() {
                    format!("({})", g.names[*nt])
                } else {
                    format!("({} {})", g.names[*nt], kids.join(" "))
                }
            }
        }
    }
    /// Operator-tree shape: `(l op r)`, ignoring unit rules and parentheses. Equal shapes = same parse structure.
    pub fn shape(&self) -> String {
        match self {
            Tree::Leaf(c) => c.to_string(),
            Tree::Node(_, ch) if ch.len() == 1 => ch[0].shape(),
            Tree::Node(_, ch) if ch.len() == 3 => match &ch[0] {
                Tree::Leaf('(') => ch[1].shape(),
                _ => format!("({} {} {})", ch[0].shape(), ch[1].shape(), ch[2].shape()),
            },
            Tree::Node(..) => "?".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_alternative_makes_a_rule_nullable() {
        let g = Grammar::parse("S->(S)S|_");
        let nu = g.nullable();
        assert!(nu[0]);
        let first = g.first(&nu);
        assert_eq!(first[0], BTreeSet::from(['(']));
        assert_eq!(g.follow(&nu, &first)[0], BTreeSet::from([EOF, ')']));
    }

    #[test]
    fn rules_print_back_in_the_same_notation() {
        let g = Grammar::parse("E->E+n|n");
        assert_eq!(g.rule_text(0), "E -> E+n");
        assert_eq!(g.rules_of(0), vec![0, 1]);
    }

    #[test]
    fn shape_ignores_unit_rules_and_parentheses() {
        let n = || Tree::Node(1, vec![Tree::Leaf('n')]);
        let sum = Tree::Node(0, vec![n(), Tree::Leaf('+'), n()]);
        let paren = Tree::Node(1, vec![Tree::Leaf('('), sum.clone(), Tree::Leaf(')')]);
        assert_eq!(paren.shape(), "(n + n)");
        assert_eq!(paren.shape(), sum.shape());
    }
}
