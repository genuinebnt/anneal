//! Linear expressions over the unknowns (`sum(c * x) + k`) and formulas in negation normal form over atoms
//! `lin <= 0`. The smart constructors fold constants away, so `True` and `False` never sit inside a formula.

use std::collections::{BTreeMap, BTreeSet};

/// sum(coef * var) + k, with zero coefficients removed so equal expressions compare equal.
#[derive(Clone, PartialEq, Eq, Debug, Default, PartialOrd, Ord)]
pub(crate) struct Lin {
    pub(crate) t: BTreeMap<usize, i64>,
    pub(crate) k: i64,
}

impl Lin {
    pub(crate) fn konst(k: i64) -> Lin {
        Lin {
            t: BTreeMap::new(),
            k,
        }
    }
    pub(crate) fn var(i: usize) -> Lin {
        Lin {
            t: BTreeMap::from([(i, 1)]),
            k: 0,
        }
    }
    pub(crate) fn add(&self, o: &Lin, sign: i64) -> Lin {
        let mut r = self.clone();
        for (&v, &c) in &o.t {
            let nv = r.t.get(&v).copied().unwrap_or(0) + sign * c;
            if nv == 0 {
                r.t.remove(&v);
            } else {
                r.t.insert(v, nv);
            }
        }
        r.k += sign * o.k;
        r
    }
    pub(crate) fn scale(&self, c: i64) -> Lin {
        if c == 0 {
            return Lin::konst(0);
        }
        Lin {
            t: self.t.iter().map(|(&v, &x)| (v, x * c)).collect(),
            k: self.k * c,
        }
    }
    fn eval(&self, p: &[i64]) -> i64 {
        self.t.iter().map(|(&v, &c)| c * p[v]).sum::<i64>() + self.k
    }
    pub(crate) fn range(&self, b: &[(i64, i64)]) -> (i64, i64) {
        let (mut lo, mut hi) = (self.k, self.k);
        for (&v, &c) in &self.t {
            let (a, z) = (c * b[v].0, c * b[v].1);
            lo += a.min(z);
            hi += a.max(z);
        }
        (lo, hi)
    }
}

/// Negation normal form over atoms `lin <= 0`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum F {
    True,
    False,
    Le(Lin),
    And(Vec<F>),
    Or(Vec<F>),
}

pub(crate) fn le(l: Lin) -> F {
    if l.t.is_empty() {
        if l.k <= 0 { F::True } else { F::False }
    } else {
        F::Le(l)
    }
}
pub(crate) fn eq0(l: &Lin) -> F {
    f_and(vec![le(l.clone()), le(l.scale(-1))])
}
pub(crate) fn f_and(v: Vec<F>) -> F {
    let mut out = vec![];
    for f in v {
        match f {
            F::True => {}
            F::False => return F::False,
            F::And(inner) => out.extend(inner),
            o => out.push(o),
        }
    }
    match out.len() {
        0 => F::True,
        1 => out.pop().unwrap(),
        _ => F::And(out),
    }
}
pub(crate) fn f_or(v: Vec<F>) -> F {
    let mut out = vec![];
    for f in v {
        match f {
            F::False => {}
            F::True => return F::True,
            F::Or(inner) => out.extend(inner),
            o => out.push(o),
        }
    }
    match out.len() {
        0 => F::False,
        1 => out.pop().unwrap(),
        _ => F::Or(out),
    }
}
/// Integer negation of `l <= 0` is `l >= 1`, i.e. `-l + 1 <= 0`; this is why atoms never need a separate `<` or `>`.
pub(crate) fn neg(f: &F) -> F {
    match f {
        F::True => F::False,
        F::False => F::True,
        F::Le(l) => le(l.scale(-1).add(&Lin::konst(1), 1)),
        F::And(v) => f_or(v.iter().map(neg).collect()),
        F::Or(v) => f_and(v.iter().map(neg).collect()),
    }
}
pub(crate) fn eval_f(f: &F, p: &[i64]) -> bool {
    match f {
        F::True => true,
        F::False => false,
        F::Le(l) => l.eval(p) <= 0,
        F::And(v) => v.iter().all(|x| eval_f(x, p)),
        F::Or(v) => v.iter().any(|x| eval_f(x, p)),
    }
}

pub(crate) fn f_size(f: &F) -> usize {
    match f {
        F::And(v) | F::Or(v) => 1 + v.iter().map(f_size).sum::<usize>(),
        _ => 1,
    }
}

pub(crate) fn f_vars(f: &F, out: &mut BTreeSet<usize>) {
    match f {
        F::Le(l) => out.extend(l.t.keys()),
        F::And(v) | F::Or(v) => v.iter().for_each(|x| f_vars(x, out)),
        F::True | F::False => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smart_constructors_fold_constants_away() {
        assert_eq!(le(Lin::konst(-1)), F::True);
        assert_eq!(le(Lin::konst(1)), F::False);
        let x = le(Lin::var(0));
        assert_eq!(f_and(vec![F::True, x.clone()]), x);
        assert_eq!(f_and(vec![x.clone(), F::False]), F::False);
        assert_eq!(f_or(vec![x.clone(), F::True]), F::True);
    }

    #[test]
    fn negation_is_integer_negation() {
        // x - 2 <= 0 is x <= 2; its negation must be x >= 3, with no integer left in between
        let f = le(Lin::var(0).add(&Lin::konst(2), -1));
        let g = neg(&f);
        for x in -5..=5 {
            assert_ne!(eval_f(&f, &[x]), eval_f(&g, &[x]), "at x = {x}");
        }
    }

    #[test]
    fn equal_expressions_compare_equal() {
        let a = Lin::var(0).add(&Lin::var(1), 1).add(&Lin::var(1), -1);
        assert_eq!(a, Lin::var(0), "a zero coefficient is removed");
    }
}
