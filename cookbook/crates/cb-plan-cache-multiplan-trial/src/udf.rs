//! Scalar UDFs: a tiny expression language for the UDF body, inlining (substitute the argument, then constant-fold),
//! and a scan that evaluates `udf(c) = 1` opaquely, inlined, in batches of 1024 or memoised, in a given conjunct order.

use std::collections::HashMap;

use crate::catalog::{Db, NT, T};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum E {
    Arg,
    Const(i64),
    Add(Box<E>, Box<E>),
    Mul(Box<E>, Box<E>),
    Mod(Box<E>, i64), // modulus is a nonzero constant
    Lt(Box<E>, Box<E>),
}

pub(crate) fn eval(e: &E, arg: i64) -> i64 {
    match e {
        E::Arg => arg,
        E::Const(c) => *c,
        E::Add(a, b) => eval(a, arg).wrapping_add(eval(b, arg)),
        E::Mul(a, b) => eval(a, arg).wrapping_mul(eval(b, arg)),
        E::Mod(a, m) => eval(a, arg).rem_euclid(*m),
        E::Lt(a, b) => (eval(a, arg) < eval(b, arg)) as i64,
    }
}

pub(crate) fn size(e: &E) -> usize {
    match e {
        E::Arg | E::Const(_) => 1,
        E::Add(a, b) | E::Mul(a, b) | E::Lt(a, b) => 1 + size(a) + size(b),
        E::Mod(a, _) => 1 + size(a),
    }
}

/// Inline: substitute the call argument for the UDF parameter, then constant-fold. The result mentions only the caller's expression.
pub(crate) fn substitute(body: &E, with: &E) -> E {
    match body {
        E::Arg => with.clone(),
        E::Const(c) => E::Const(*c),
        E::Add(a, b) => E::Add(Box::new(substitute(a, with)), Box::new(substitute(b, with))),
        E::Mul(a, b) => E::Mul(Box::new(substitute(a, with)), Box::new(substitute(b, with))),
        E::Mod(a, m) => E::Mod(Box::new(substitute(a, with)), *m),
        E::Lt(a, b) => E::Lt(Box::new(substitute(a, with)), Box::new(substitute(b, with))),
    }
}

pub(crate) fn fold(e: &E) -> E {
    let c = |x: &E| if let E::Const(v) = x { Some(*v) } else { None };
    match e {
        E::Add(a, b) => {
            let (a, b) = (fold(a), fold(b));
            match (c(&a), c(&b)) {
                (Some(x), Some(y)) => E::Const(x.wrapping_add(y)),
                (Some(0), _) => b,
                (_, Some(0)) => a,
                _ => E::Add(Box::new(a), Box::new(b)),
            }
        }
        E::Mul(a, b) => {
            let (a, b) = (fold(a), fold(b));
            match (c(&a), c(&b)) {
                (Some(x), Some(y)) => E::Const(x.wrapping_mul(y)),
                (Some(1), _) => b,
                (_, Some(1)) => a,
                (Some(0), _) | (_, Some(0)) => E::Const(0),
                _ => E::Mul(Box::new(a), Box::new(b)),
            }
        }
        E::Mod(a, m) => {
            let a = fold(a);
            match c(&a) {
                Some(x) => E::Const(x.rem_euclid(*m)),
                None => E::Mod(Box::new(a), *m),
            }
        }
        E::Lt(a, b) => {
            let (a, b) = (fold(a), fold(b));
            match (c(&a), c(&b)) {
                (Some(x), Some(y)) => E::Const((x < y) as i64),
                _ => E::Lt(Box::new(a), Box::new(b)),
            }
        }
        other => other.clone(),
    }
}

pub(crate) const CALL_COST: f64 = 20.0;
const BATCH: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub(crate) enum UdfMode {
    Opaque,
    Inlined,
    Batched,
    Memoised,
}

/// WHERE udf(c) = 1 AND a < :x AND b < :y over a scan of T. `order` lists the conjuncts in evaluation order (0 = UDF, 1 = a, 2 = b).
pub(crate) fn udf_scan(
    db: &Db,
    body: &E,
    inlined: &E,
    mode: UdfMode,
    order: &[usize],
    x: i64,
    y: i64,
) -> (u64, f64) {
    let t = &db.t[T];
    let (mut work, mut count) = (0.0, 0u64);
    let mut memo: HashMap<i64, i64> = HashMap::new();
    let mut pending = 0usize; // rows in the current batch whose UDF argument has been collected
    for r in 0..NT {
        for &p in order {
            let ok = match p {
                0 => {
                    let arg = t.col[2][r];
                    match mode {
                        UdfMode::Opaque => {
                            work += CALL_COST;
                            eval(body, arg) == 1
                        }
                        UdfMode::Inlined => {
                            work += 0.1 * size(inlined) as f64;
                            eval(inlined, arg) == 1
                        }
                        UdfMode::Batched => {
                            pending += 1;
                            work += 1.0;
                            if pending == BATCH {
                                work += CALL_COST;
                                pending = 0;
                            }
                            eval(body, arg) == 1
                        }
                        UdfMode::Memoised => {
                            work += 1.0;
                            let v = *memo.entry(arg).or_insert_with(|| {
                                work += CALL_COST;
                                eval(body, arg)
                            });
                            v == 1
                        }
                    }
                }
                1 => {
                    work += 1.0;
                    t.col[0][r] < x
                }
                _ => {
                    work += 1.0;
                    t.col[1][r] < y
                }
            };
            if !ok {
                break;
            }
            if p == *order.last().unwrap() {
                count += 1;
            }
        }
    }
    if pending > 0 {
        work += CALL_COST;
    }
    (count, work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_uses_only_identities_that_hold_for_every_value() {
        let x = || Box::new(E::Arg);
        assert_eq!(fold(&E::Add(x(), Box::new(E::Const(0)))), E::Arg);
        assert_eq!(fold(&E::Mul(Box::new(E::Const(1)), x())), E::Arg);
        assert_eq!(
            fold(&E::Mul(x(), Box::new(E::Const(0)))),
            E::Const(0),
            "no NULLs here, so x * 0 = 0 is sound"
        );
        assert_eq!(
            fold(&E::Mod(Box::new(E::Const(-3)), 5)),
            E::Const(2),
            "rem_euclid, as eval does"
        );
    }

    #[test]
    fn inlining_substitutes_the_argument_expression() {
        // body(v) = v * 3 + 1, called as body(arg + 2)
        let body = E::Add(
            Box::new(E::Mul(Box::new(E::Arg), Box::new(E::Const(3)))),
            Box::new(E::Const(1)),
        );
        let call = E::Add(Box::new(E::Arg), Box::new(E::Const(2)));
        let inlined = fold(&substitute(&body, &call));
        for c in -5..5 {
            assert_eq!(eval(&inlined, c), eval(&body, eval(&call, c)));
        }
        assert_eq!(size(&inlined), 7);
    }
}
