//! A small evaluator with fuel. It is here to test soundness: a well-typed program must never reach a STUCK state,
//! and its value must have the shape its type promises (`conforms`).

use std::rc::Rc;

use crate::parser::parse;
use crate::syntax::{Expr, K};
use crate::types::Ty;

#[derive(Clone)]
pub(crate) enum Val {
    Int(i64),
    Bool(bool),
    Pair(Rc<Val>, Rc<Val>),
    Nil,
    Cons(Rc<Val>, Rc<Val>),
    Clo(Rc<Closure>),
    Prim(&'static str, Vec<Val>),
}
pub(crate) struct Closure {
    param: String,
    body: Expr,
    env: Vec<(String, Val)>,
    rec_name: Option<String>,
}

const PRIMS: [(&str, usize); 10] = [
    ("fst", 1),
    ("snd", 1),
    ("not", 1),
    ("uncons", 3),
    ("+", 2),
    ("-", 2),
    ("*", 2),
    ("<", 2),
    ("==", 2),
    ("::", 2),
];

impl std::fmt::Display for Val {
    fn fmt(&self, w: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Val::Int(n) => write!(w, "{n}"),
            Val::Bool(b) => write!(w, "{b}"),
            Val::Pair(a, b) => write!(w, "({a}, {b})"),
            Val::Nil | Val::Cons(..) => {
                let (mut items, mut cur) = (vec![], self.clone());
                while let Val::Cons(h, t) = cur {
                    items.push(h.to_string());
                    cur = (*t).clone();
                }
                write!(w, "[{}]", items.join(", "))
            }
            Val::Clo(_) | Val::Prim(..) => write!(w, "<fun>"),
        }
    }
}

type Stuck<T> = Result<T, String>;

fn eval(e: &Expr, env: &Vec<(String, Val)>, fuel: &mut u64) -> Stuck<Val> {
    if *fuel == 0 {
        return Err("out of fuel".into());
    }
    *fuel -= 1;
    Ok(match &e.k {
        K::Int(n) => Val::Int(*n),
        K::Bool(b) => Val::Bool(*b),
        K::Nil => Val::Nil,
        K::Var(x) => match env.iter().rev().find(|(n, _)| n == x) {
            Some((_, v)) => v.clone(),
            None => match PRIMS.iter().find(|(n, _)| n == x) {
                Some((n, _)) => Val::Prim(n, vec![]),
                None => return Err(format!("STUCK: unbound `{x}`")),
            },
        },
        K::Lam(x, b) => Val::Clo(Rc::new(Closure {
            param: x.clone(),
            body: (**b).clone(),
            env: env.clone(),
            rec_name: None,
        })),
        K::App(f, a) => {
            let (fv, av) = (eval(f, env, fuel)?, eval(a, env, fuel)?);
            apply(fv, av, fuel)?
        }
        K::Let(x, a, b) => {
            let v = eval(a, env, fuel)?;
            let mut env2 = env.clone();
            env2.push((x.clone(), v));
            eval(b, &env2, fuel)?
        }
        K::LetRec(x, a, b) => {
            let K::Lam(p, body) = &a.k else {
                return Err("STUCK: let rec of a non-function".into());
            };
            let clo = Val::Clo(Rc::new(Closure {
                param: p.clone(),
                body: (**body).clone(),
                env: env.clone(),
                rec_name: Some(x.clone()),
            }));
            let mut env2 = env.clone();
            env2.push((x.clone(), clo));
            eval(b, &env2, fuel)?
        }
        K::If(c, t, f) => match eval(c, env, fuel)? {
            Val::Bool(true) => eval(t, env, fuel)?,
            Val::Bool(false) => eval(f, env, fuel)?,
            _ => return Err("STUCK: `if` on a non-boolean".into()),
        },
        K::Pair(a, b) => Val::Pair(Rc::new(eval(a, env, fuel)?), Rc::new(eval(b, env, fuel)?)),
    })
}

fn apply(f: Val, a: Val, fuel: &mut u64) -> Stuck<Val> {
    match f {
        Val::Clo(c) => {
            let mut env = c.env.clone();
            if let Some(n) = &c.rec_name {
                env.push((n.clone(), Val::Clo(c.clone())));
            }
            env.push((c.param.clone(), a));
            eval(&c.body, &env, fuel)
        }
        Val::Prim(name, mut args) => {
            args.push(a);
            let arity = PRIMS.iter().find(|(n, _)| *n == name).unwrap().1;
            if args.len() < arity {
                return Ok(Val::Prim(name, args));
            }
            let bad = || {
                Err(format!(
                    "STUCK: primitive `{name}` applied to ill-typed arguments"
                ))
            };
            match (name, args.as_slice()) {
                ("fst", [Val::Pair(x, _)]) => Ok((**x).clone()),
                ("snd", [Val::Pair(_, y)]) => Ok((**y).clone()),
                ("not", [Val::Bool(b)]) => Ok(Val::Bool(!b)),
                ("+", [Val::Int(x), Val::Int(y)]) => Ok(Val::Int(x.wrapping_add(*y))),
                ("-", [Val::Int(x), Val::Int(y)]) => Ok(Val::Int(x.wrapping_sub(*y))),
                ("*", [Val::Int(x), Val::Int(y)]) => Ok(Val::Int(x.wrapping_mul(*y))),
                ("<", [Val::Int(x), Val::Int(y)]) => Ok(Val::Bool(x < y)),
                ("==", [Val::Int(x), Val::Int(y)]) => Ok(Val::Bool(x == y)),
                ("::", [h, t]) if matches!(t, Val::Nil | Val::Cons(..)) => {
                    Ok(Val::Cons(Rc::new(h.clone()), Rc::new(t.clone())))
                }
                ("uncons", [Val::Nil, n, _]) => Ok(n.clone()),
                ("uncons", [Val::Cons(h, t), _, c]) => {
                    let partial = apply(c.clone(), (**h).clone(), fuel)?;
                    apply(partial, (**t).clone(), fuel)
                }
                _ => bad(),
            }
        }
        _ => Err("STUCK: applying a non-function".into()),
    }
}

/// Does the runtime value have the shape the (ground) static type promises?
pub(crate) fn conforms(v: &Val, t: &Ty) -> bool {
    match (v, t) {
        (Val::Int(_), Ty::Int) | (Val::Bool(_), Ty::Bool) | (Val::Nil, Ty::List(_)) => true,
        (Val::Pair(a, b), Ty::Pair(x, y)) => conforms(a, x) && conforms(b, y),
        (Val::Cons(h, tl), Ty::List(x)) => conforms(h, x) && conforms(tl, t),
        (Val::Clo(_) | Val::Prim(..), Ty::Fun(..)) => true,
        _ => false,
    }
}

pub(crate) fn run(source: &str) -> Stuck<Val> {
    let e = parse(source).map_err(|e| e.msg)?;
    eval(&e, &vec![], &mut 2_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{list, pair};

    #[test]
    fn uncons_picks_the_nil_case_or_splits_the_list() {
        assert_eq!(run("uncons [] 0 (\\h t. h)").unwrap().to_string(), "0");
        assert_eq!(
            run("uncons (7 :: []) 0 (\\h t. h)").unwrap().to_string(),
            "7"
        );
    }

    #[test]
    fn a_loop_runs_out_of_fuel_instead_of_hanging() {
        let e = parse("let rec loop = \\x. loop x in loop 1").unwrap();
        let r = eval(&e, &vec![], &mut 100);
        assert_eq!(r.err().as_deref(), Some("out of fuel"));
    }

    #[test]
    fn an_untyped_program_gets_stuck() {
        for src in ["1 2", "if 1 then 2 else 3"] {
            let r = run(src).err().unwrap_or_default();
            assert!(r.starts_with("STUCK"), "{src}: {r}");
        }
    }

    #[test]
    fn values_conform_to_the_shape_of_their_type() {
        let v = run("(1, true :: [])").unwrap();
        assert!(conforms(&v, &pair(Ty::Int, list(Ty::Bool))));
        assert!(!conforms(&v, &pair(Ty::Bool, list(Ty::Bool))));
    }
}
