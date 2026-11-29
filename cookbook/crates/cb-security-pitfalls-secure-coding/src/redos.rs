//! Regular expressions that take exponential time. The same tiny pattern language runs on a backtracking matcher (with
//! a step budget, so the attack shows up as "gave up") and on a Thompson NFA, which is linear in the input.

use std::collections::BTreeSet;
#[derive(Debug, Clone)]
pub(crate) enum Re {
    Char(u8),
    Seq(Box<Re>, Box<Re>),
    Alt(Box<Re>, Box<Re>),
    Star(Box<Re>),
}
pub(crate) fn seq(a: Re, b: Re) -> Re {
    Re::Seq(Box::new(a), Box::new(b))
}
pub(crate) fn star(a: Re) -> Re {
    Re::Star(Box::new(a))
}
pub(crate) fn alt(a: Re, b: Re) -> Re {
    Re::Alt(Box::new(a), Box::new(b))
}
/// Backtracking full match with a step budget; `None` = gave up.
fn backtrack(
    re: &Re,
    s: &[u8],
    at: usize,
    steps: &mut u64,
    rest: &dyn Fn(usize, &mut u64) -> Option<bool>,
) -> Option<bool> {
    *steps += 1;
    if *steps > 3_000_000 {
        return None;
    }
    match re {
        Re::Char(c) => {
            if s.get(at) == Some(c) {
                rest(at + 1, steps)
            } else {
                Some(false)
            }
        }
        Re::Seq(a, b) => backtrack(a, s, at, steps, &|next, st| backtrack(b, s, next, st, rest)),
        Re::Alt(a, b) => {
            if backtrack(a, s, at, steps, rest)? {
                Some(true)
            } else {
                backtrack(b, s, at, steps, rest)
            }
        }
        Re::Star(a) => {
            let greedy = backtrack(a, s, at, steps, &|next, st| {
                if next > at {
                    backtrack(re, s, next, st, rest)
                } else {
                    Some(false)
                }
            })?;
            if greedy { Some(true) } else { rest(at, steps) }
        }
    }
}
pub(crate) fn backtrack_match(re: &Re, s: &[u8]) -> (Option<bool>, u64) {
    let mut steps = 0;
    let r = backtrack(re, s, 0, &mut steps, &|end, _| Some(end == s.len()));
    (r, steps)
}
/// Thompson construction: states are `(Some(byte), next)` or epsilon splits.
enum Op {
    Byte(u8, usize),
    Split(usize, usize),
    Accept,
}
fn compile(re: &Re, next: usize, ops: &mut Vec<Op>) -> usize {
    match re {
        Re::Char(c) => ops.push(Op::Byte(*c, next)),
        Re::Seq(a, b) => {
            let second = compile(b, next, ops);
            return compile(a, second, ops);
        }
        Re::Alt(a, b) => {
            let (x, y) = (compile(a, next, ops), compile(b, next, ops));
            ops.push(Op::Split(x, y));
        }
        Re::Star(a) => {
            let split = ops.len();
            ops.push(Op::Split(0, next)); // patched below
            let body = compile(a, split, ops);
            ops[split] = Op::Split(body, next);
            return split;
        }
    }
    ops.len() - 1
}
pub(crate) fn nfa_match(re: &Re, s: &[u8]) -> (bool, u64) {
    let mut ops = vec![Op::Accept];
    let start = compile(re, 0, &mut ops);
    let mut steps = 0;
    let closure = |from: Vec<usize>, steps: &mut u64| {
        let (mut stack, mut seen) = (from, BTreeSet::new());
        while let Some(i) = stack.pop() {
            if seen.insert(i) {
                *steps += 1;
                if let Op::Split(a, b) = ops[i] {
                    stack.extend([a, b]);
                }
            }
        }
        seen
    };
    let mut current = closure(vec![start], &mut steps);
    for &c in s {
        let moved = current
            .iter()
            .filter_map(|&i| match ops[i] {
                Op::Byte(b, n) if b == c => Some(n),
                _ => None,
            })
            .collect();
        current = closure(moved, &mut steps);
    }
    (current.contains(&0), steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_matchers_agree_on_small_patterns() {
        let a = || Re::Char(b'a');
        let b = || Re::Char(b'b');
        let cases: [(Re, &[u8], bool); 6] = [
            (star(a()), b"", true),
            (star(a()), b"aaaa", true),
            (star(a()), b"ab", false),
            (seq(a(), b()), b"ab", true),
            (alt(a(), b()), b"b", true),
            (star(alt(a(), b())), b"abba", true),
        ];
        for (re, s, want) in cases {
            assert_eq!(backtrack_match(&re, s).0, Some(want), "{re:?} {s:?}");
            assert_eq!(nfa_match(&re, s).0, want, "{re:?} {s:?}");
        }
    }
}
