//! What the checks parse: the grammars, an independent oracle for each language, random sentences with a few
//! edits, and the Catalan numbers.

use std::collections::HashMap;

use crate::checks::Rng;
use crate::grammar::{Grammar, Sym};
use crate::lr::{Assoc, Prec};

pub(crate) fn arith() -> Grammar {
    Grammar::parse("E->E+T|T;T->T*F|F;F->(E)|n")
}
pub(crate) fn parens() -> Grammar {
    Grammar::parse("S->(S)S|_")
}
pub(crate) fn palin() -> Grammar {
    Grammar::parse("S->aSa|bSb|a|b|_")
}
pub(crate) fn ambig() -> Grammar {
    Grammar::parse("S->SS|a")
}
pub(crate) fn dangling() -> Grammar {
    Grammar::parse("S->iS|iSeS|a")
}
pub(crate) fn ambig_expr() -> Grammar {
    Grammar::parse("E->E+E|E-E|E*E|E^E|(E)|n")
}
pub(crate) fn plain_expr() -> Grammar {
    Grammar::parse("E->E+E|E*E|(E)|n")
}
pub(crate) fn prec_full() -> Prec {
    Prec(HashMap::from([
        ('+', (1, Assoc::Left)),
        ('-', (1, Assoc::Left)),
        ('*', (2, Assoc::Left)),
        ('^', (3, Assoc::Right)),
    ]))
}

pub(crate) fn oracle_parens(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => return false,
        };
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}
/// Independent hand-written recursive descent for E = T (+ T)*, T = F (* F)*, F = ( E ) | n.
pub(crate) fn oracle_arith(s: &str) -> bool {
    fn e(b: &[u8], p: usize) -> Option<usize> {
        let mut p = t(b, p)?;
        while b.get(p) == Some(&b'+') {
            p = t(b, p + 1)?;
        }
        Some(p)
    }
    fn t(b: &[u8], p: usize) -> Option<usize> {
        let mut p = f(b, p)?;
        while b.get(p) == Some(&b'*') {
            p = f(b, p + 1)?;
        }
        Some(p)
    }
    fn f(b: &[u8], p: usize) -> Option<usize> {
        match b.get(p) {
            Some(b'n') => Some(p + 1),
            Some(b'(') => {
                let q = e(b, p + 1)?;
                (b.get(q) == Some(&b')')).then_some(q + 1)
            }
            _ => None,
        }
    }
    e(s.as_bytes(), 0) == Some(s.len())
}
pub(crate) fn oracle_palindrome(s: &str) -> bool {
    s.chars().all(|c| c == 'a' || c == 'b') && s.chars().eq(s.chars().rev())
}
pub(crate) fn oracle_anbncn(s: &str) -> bool {
    let n = s.len() / 3;
    n > 0 && s == format!("{}{}{}", "a".repeat(n), "b".repeat(n), "c".repeat(n))
}

pub(crate) fn derive(g: &Grammar, nt: usize, depth: usize, rng: &mut Rng, out: &mut String) {
    let rules = g.rules_of(nt);
    let pick = if depth > 6 {
        // Out of budget: take the rule with the fewest nonterminals so the derivation ends.
        *rules
            .iter()
            .min_by_key(|&&r| {
                g.rules[r]
                    .rhs
                    .iter()
                    .filter(|s| matches!(s, Sym::N(_)))
                    .count()
            })
            .unwrap()
    } else {
        rules[rng.below(rules.len())]
    };
    for s in &g.rules[pick].rhs {
        match s {
            Sym::T(c) => out.push(*c),
            Sym::N(n) => derive(g, *n, depth + 1, rng, out),
        }
    }
}
/// Half valid sentences (random derivations), half those with 1-2 random edits, plus pure noise.
pub(crate) fn sample_strings(
    g: &Grammar,
    alphabet: &[char],
    rng: &mut Rng,
    count: usize,
) -> Vec<String> {
    (0..count)
        .map(|i| {
            let mut s = String::new();
            if i % 4 == 3 {
                (0..rng.below(9)).for_each(|_| s.push(alphabet[rng.below(alphabet.len())]));
                return s;
            }
            derive(g, g.start, 0, rng, &mut s);
            s.truncate(40);
            if i % 4 != 0 {
                let mut cs: Vec<char> = s.chars().collect();
                for _ in 0..1 + rng.below(2) {
                    let at = rng.below(cs.len() + 1);
                    match rng.below(3) {
                        0 if at < cs.len() => cs[at] = alphabet[rng.below(alphabet.len())],
                        1 if at < cs.len() => {
                            cs.remove(at);
                        }
                        _ => cs.insert(at, alphabet[rng.below(alphabet.len())]),
                    }
                }
                s = cs.into_iter().collect();
            }
            s
        })
        .collect()
}

pub(crate) fn catalan(n: u32) -> u128 {
    (0..n).fold(1u128, |c, k| c * 2 * (2 * k as u128 + 1) / (k as u128 + 2))
}
