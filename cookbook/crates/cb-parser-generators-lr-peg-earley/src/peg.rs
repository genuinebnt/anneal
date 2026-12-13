//! (a) PEG with packrat memoisation. `/` is ORDERED choice, `*` is greedy, `&e` and `!e` look ahead. Memoising
//! (rule, position) makes it linear; left recursion re-enters the same pair and is reported as an error. The
//! PEG grammars the checks use are at the bottom.

/// A parsing expression.
#[derive(Clone)]
pub(crate) enum Peg {
    Eps,
    End,
    Lit(char),
    Seq(Vec<Peg>),
    Alt(Vec<Peg>),
    Star(Box<Peg>),
    // `!e`: no grammar in the checks needs it (they use `&e`), but the matcher supports it: see the unit tests.
    #[allow(dead_code)]
    Not(Box<Peg>),
    And(Box<Peg>),
    Rule(usize),
}
fn lit(c: char) -> Peg {
    Peg::Lit(c)
}
pub(crate) fn seq(v: Vec<Peg>) -> Peg {
    Peg::Seq(v)
}
pub(crate) fn alt(v: Vec<Peg>) -> Peg {
    Peg::Alt(v)
}
fn star(p: Peg) -> Peg {
    Peg::Star(Box::new(p))
}
pub(crate) fn rule(i: usize) -> Peg {
    Peg::Rule(i)
}

/// A PEG: one parsing expression per rule; rule 0 is the start.
pub struct PegGrammar {
    names: Vec<String>,
    rules: Vec<Peg>,
}

#[derive(Clone, Copy)]
pub(crate) enum Cell {
    Unknown,
    Done(Option<usize>), // end position of the match, or failure
}

pub(crate) struct Packrat<'a> {
    g: &'a PegGrammar,
    input: &'a [char],
    memo: Vec<Cell>,
    active: Vec<bool>,
    memoize: bool,
    steps: u64,
    hits: u64,
}

impl<'a> Packrat<'a> {
    pub(crate) fn new(g: &'a PegGrammar, input: &'a [char], memoize: bool) -> Self {
        let cells = g.rules.len() * (input.len() + 1);
        Packrat {
            g,
            input,
            memo: vec![Cell::Unknown; cells],
            active: vec![false; cells],
            memoize,
            steps: 0,
            hits: 0,
        }
    }
    /// Evaluates one rule at a position. The memo makes each (rule, position) pair cost its body once, ever.
    fn call(&mut self, r: usize, pos: usize) -> Result<Option<usize>, String> {
        let idx = r * (self.input.len() + 1) + pos;
        if self.memoize
            && let Cell::Done(v) = self.memo[idx]
        {
            self.hits += 1;
            return Ok(v);
        }
        if self.active[idx] {
            return Err(format!(
                "left recursion: rule `{}` re-entered at position {pos} without consuming input",
                self.g.names[r]
            ));
        }
        self.active[idx] = true;
        let res = self.eval(&self.g.rules[r], pos);
        self.active[idx] = false;
        let res = res?;
        if self.memoize {
            self.memo[idx] = Cell::Done(res);
        }
        Ok(res)
    }
    fn eval(&mut self, e: &Peg, pos: usize) -> Result<Option<usize>, String> {
        self.steps += 1;
        Ok(match e {
            Peg::Eps => Some(pos),
            Peg::End => (pos == self.input.len()).then_some(pos),
            Peg::Lit(c) => (self.input.get(pos) == Some(c)).then_some(pos + 1),
            Peg::Seq(items) => {
                let mut p = pos;
                for it in items {
                    match self.eval(it, p)? {
                        Some(n) => p = n,
                        None => return Ok(None),
                    }
                }
                Some(p)
            }
            Peg::Alt(items) => {
                // ORDERED choice: the first alternative that succeeds wins; later ones are never tried afterwards.
                for it in items {
                    if let Some(n) = self.eval(it, pos)? {
                        return Ok(Some(n));
                    }
                }
                None
            }
            Peg::Star(inner) => {
                let mut p = pos;
                while let Some(n) = self.eval(inner, p)? {
                    if n == p {
                        break; // no progress: stop instead of looping forever
                    }
                    p = n;
                }
                Some(p)
            }
            Peg::Not(inner) => self.eval(inner, pos)?.is_none().then_some(pos),
            Peg::And(inner) => self.eval(inner, pos)?.map(|_| pos),
            Peg::Rule(r) => self.call(*r, pos)?,
        })
    }
}

/// What one PEG run did: whether it matched the whole input (or why it gave up), and the work it took. A plain
/// record, so its fields are public.
pub struct PegRun {
    pub accepted: Result<bool, String>,
    pub steps: u64,
    pub hits: u64,
}
pub fn peg_run(g: &PegGrammar, input: &str, memoize: bool) -> PegRun {
    let chars: Vec<char> = input.chars().collect();
    let mut p = Packrat::new(g, &chars, memoize);
    let accepted = p.call(0, 0).map(|r| r == Some(chars.len()));
    PegRun {
        accepted,
        steps: p.steps,
        hits: p.hits,
    }
}

fn peg_names(n: &[&str]) -> Vec<String> {
    n.iter().map(|s| s.to_string()).collect()
}
pub fn peg_parens() -> PegGrammar {
    PegGrammar {
        names: peg_names(&["S"]),
        rules: vec![alt(vec![
            seq(vec![lit('('), rule(0), lit(')'), rule(0)]),
            Peg::Eps,
        ])],
    }
}
/// E <- T ('+' T)* ; T <- F ('*' F)* ; F <- '(' E ')' / 'n'   (repetition instead of left recursion)
pub fn peg_arith() -> PegGrammar {
    PegGrammar {
        names: peg_names(&["E", "T", "F"]),
        rules: vec![
            seq(vec![rule(1), star(seq(vec![lit('+'), rule(1)]))]),
            seq(vec![rule(2), star(seq(vec![lit('*'), rule(2)]))]),
            alt(vec![seq(vec![lit('('), rule(0), lit(')')]), lit('n')]),
        ],
    }
}
/// The textbook CFG transcribed literally: E <- E '+' T / T. Left recursive, so PEG cannot run it.
pub(crate) fn peg_arith_left_recursive() -> PegGrammar {
    PegGrammar {
        names: peg_names(&["E", "T", "F"]),
        rules: vec![
            alt(vec![seq(vec![rule(0), lit('+'), rule(1)]), rule(1)]),
            alt(vec![seq(vec![rule(1), lit('*'), rule(2)]), rule(2)]),
            alt(vec![seq(vec![lit('('), rule(0), lit(')')]), lit('n')]),
        ],
    }
}
/// S <- a S a / b S b / a / b / ε : ordered choice commits to `a` too early for some palindromes.
pub(crate) fn peg_palindrome() -> PegGrammar {
    PegGrammar {
        names: peg_names(&["S"]),
        rules: vec![alt(vec![
            seq(vec![lit('a'), rule(0), lit('a')]),
            seq(vec![lit('b'), rule(0), lit('b')]),
            lit('a'),
            lit('b'),
            Peg::Eps,
        ])],
    }
}
/// a^n b^n c^n via lookahead: S <- &(A 'c') a* B !.   A <- a A b / a b   B <- b B c / b c (n >= 1). Not context-free!
pub fn peg_anbncn() -> PegGrammar {
    PegGrammar {
        names: peg_names(&["S", "A", "B"]),
        rules: vec![
            seq(vec![
                Peg::And(Box::new(seq(vec![rule(1), lit('c')]))),
                star(lit('a')),
                rule(2),
                Peg::End,
            ]),
            alt(vec![
                seq(vec![lit('a'), rule(1), lit('b')]),
                seq(vec![lit('a'), lit('b')]),
            ]),
            alt(vec![
                seq(vec![lit('b'), rule(2), lit('c')]),
                seq(vec![lit('b'), lit('c')]),
            ]),
        ],
    }
}
/// R_i <- R_{i+1} 'a' / R_{i+1} 'b' ; R_n <- 'z'. Input `z b^n`: naive parsing re-parses R_{i+1} twice per level = 2^n.
pub(crate) fn peg_chain(n: usize) -> PegGrammar {
    let mut rules: Vec<Peg> = (0..n)
        .map(|i| {
            alt(vec![
                seq(vec![rule(i + 1), lit('a')]),
                seq(vec![rule(i + 1), lit('b')]),
            ])
        })
        .collect();
    rules.push(lit('z'));
    PegGrammar {
        names: (0..=n).map(|i| format!("R{i}")).collect(),
        rules,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_rule(e: Peg) -> PegGrammar {
        PegGrammar {
            names: peg_names(&["S"]),
            rules: vec![e],
        }
    }

    #[test]
    fn ordered_choice_commits_to_the_first_success() {
        // S <- 'a' / 'a' 'b': the first branch matches "a" and wins, so "ab" is left with a 'b' over
        let g = one_rule(alt(vec![lit('a'), seq(vec![lit('a'), lit('b')])]));
        assert_eq!(peg_run(&g, "a", true).accepted, Ok(true));
        assert_eq!(peg_run(&g, "ab", true).accepted, Ok(false));
    }

    #[test]
    fn not_lookahead_consumes_nothing() {
        // S <- !'a' . : any one character except `a`
        let any = alt(vec![lit('a'), lit('b'), lit('c')]);
        let g = one_rule(seq(vec![Peg::Not(Box::new(lit('a'))), any]));
        assert_eq!(peg_run(&g, "b", true).accepted, Ok(true));
        assert_eq!(peg_run(&g, "a", true).accepted, Ok(false));
    }

    #[test]
    fn memoising_never_changes_the_answer() {
        for s in ["", "n", "n+n*(n+n)", "n+", "(n", "n**n"] {
            let g = peg_arith();
            assert_eq!(
                peg_run(&g, s, false).accepted,
                peg_run(&g, s, true).accepted,
                "{s:?}"
            );
        }
    }
}
