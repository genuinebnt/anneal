//! Evaluation, two ways: a tree walk (the reference) and a stack machine over RPN. Both use the same operator helpers,
//! and the checks demand that they give the same value or the same first error. Evaluation is strict: `&&`, `||` and
//! `?:` evaluate every operand, because RPN has no jumps.

use crate::ast::{BinOp, Expr, UnOp};
use crate::parser::shunting_yard::Rpn;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Val {
    Int(i64),
    Func(&'static str),
}
pub(crate) const FUNCS: [&str; 4] = ["min", "max", "abs", "sum"];
pub(crate) const MEMBERS: [&str; 4] = ["sq", "neg", "abs", "half"];
pub(crate) const VARS: [&str; 5] = ["a", "b", "c", "d", "e"];

type Res = Result<Val, String>;
fn lookup(name: &str) -> Res {
    if let Some(f) = FUNCS.iter().find(|f| **f == name) {
        return Ok(Val::Func(f));
    }
    match name {
        "a" => Ok(Val::Int(3)),
        "b" => Ok(Val::Int(-5)),
        "c" => Ok(Val::Int(7)),
        "d" => Ok(Val::Int(2)),
        "e" => Ok(Val::Int(12)),
        _ => Err(format!("undefined variable `{name}`")),
    }
}
fn int(v: Val) -> Result<i64, String> {
    match v {
        Val::Int(n) => Ok(n),
        Val::Func(f) => Err(format!("function `{f}` used as a number")),
    }
}
fn do_bin(op: BinOp, l: Val, r: Val) -> Res {
    let (l, r) = (int(l)?, int(r)?);
    Ok(Val::Int(match op {
        BinOp::Or => (l != 0 || r != 0) as i64,
        BinOp::And => (l != 0 && r != 0) as i64,
        BinOp::Eq => (l == r) as i64,
        BinOp::Ne => (l != r) as i64,
        BinOp::Lt => (l < r) as i64,
        BinOp::Le => (l <= r) as i64,
        BinOp::Gt => (l > r) as i64,
        BinOp::Ge => (l >= r) as i64,
        BinOp::Add => l.wrapping_add(r),
        BinOp::Sub => l.wrapping_sub(r),
        BinOp::Mul => l.wrapping_mul(r),
        BinOp::Div | BinOp::Rem if r == 0 => return Err("division by zero".into()),
        BinOp::Div => l.wrapping_div(r),
        BinOp::Rem => l.wrapping_rem(r),
        BinOp::Pow if r < 0 => return Err("negative exponent".into()),
        BinOp::Pow => l.wrapping_pow(r.min(u32::MAX as i64) as u32),
    }))
}
fn do_un(op: UnOp, v: Val) -> Res {
    let n = int(v)?;
    Ok(Val::Int(if op == UnOp::Neg {
        n.wrapping_neg()
    } else {
        (n == 0) as i64
    }))
}
fn do_member(v: Val, name: &str) -> Res {
    let x = int(v)?;
    match name {
        "sq" => Ok(Val::Int(x.wrapping_mul(x))),
        "neg" => Ok(Val::Int(x.wrapping_neg())),
        "abs" => Ok(Val::Int(x.wrapping_abs())),
        "half" => Ok(Val::Int(x / 2)),
        _ => Err(format!("no member `{name}`")),
    }
}
fn do_index(v: Val, i: Val) -> Res {
    let (x, i) = (int(v)?, int(i)?);
    Ok(Val::Int((x >> i.rem_euclid(63)) & 1)) // bit `i` of x (indices wrap mod 63 so it is total)
}
fn do_call(callee: Val, args: Vec<Val>) -> Res {
    let Val::Func(name) = callee else {
        return Err("value is not callable".into());
    };
    let ns = args.into_iter().map(int).collect::<Result<Vec<_>, _>>()?;
    let r = match (name, ns.as_slice()) {
        ("abs", [x]) => x.wrapping_abs(),
        ("min", [first, rest @ ..]) => rest.iter().fold(*first, |m, x| m.min(*x)),
        ("max", [first, rest @ ..]) => rest.iter().fold(*first, |m, x| m.max(*x)),
        ("sum", xs) => xs.iter().fold(0i64, |s, x| s.wrapping_add(*x)),
        _ => {
            return Err(format!(
                "wrong number of arguments ({}) for `{name}`",
                ns.len()
            ));
        }
    };
    Ok(Val::Int(r))
}
fn do_tern(c: Val, t: Val, f: Val) -> Res {
    Ok(if int(c)? != 0 { t } else { f })
}

pub(crate) fn eval(e: &Expr) -> Res {
    match e {
        Expr::Num(n) => Ok(Val::Int(*n)),
        Expr::Var(v) => lookup(v),
        Expr::Un(op, x) => do_un(*op, eval(x)?),
        Expr::Bin(op, l, r) => {
            let l = eval(l)?;
            do_bin(*op, l, eval(r)?)
        }
        Expr::Tern(c, t, f) => {
            let (c, t) = (eval(c)?, eval(t)?);
            do_tern(c, t, eval(f)?)
        }
        Expr::Call(c, args) => {
            let c = eval(c)?;
            do_call(c, args.iter().map(eval).collect::<Result<Vec<_>, _>>()?)
        }
        Expr::Index(b, i) => {
            let b = eval(b)?;
            do_index(b, eval(i)?)
        }
        Expr::Member(b, n) => do_member(eval(b)?, n),
    }
}
pub(crate) fn eval_rpn(rpn: &[Rpn]) -> Res {
    let mut st: Vec<Val> = vec![];
    let under = || "stack underflow".to_string();
    for item in rpn {
        let v = match item {
            Rpn::Num(n) => Val::Int(*n),
            Rpn::Var(v) => lookup(v)?,
            Rpn::Un(o) => do_un(*o, st.pop().ok_or_else(under)?)?,
            Rpn::Bin(o) => {
                let r = st.pop().ok_or_else(under)?;
                do_bin(*o, st.pop().ok_or_else(under)?, r)?
            }
            Rpn::Tern => {
                let (f, t) = (st.pop().ok_or_else(under)?, st.pop().ok_or_else(under)?);
                do_tern(st.pop().ok_or_else(under)?, t, f)?
            }
            Rpn::Call(n) => {
                let args = st.split_off(st.len().checked_sub(*n).ok_or_else(under)?);
                do_call(st.pop().ok_or_else(under)?, args)?
            }
            Rpn::Index => {
                let i = st.pop().ok_or_else(under)?;
                do_index(st.pop().ok_or_else(under)?, i)?
            }
            Rpn::Member(n) => do_member(st.pop().ok_or_else(under)?, n)?,
        };
        st.push(v);
    }
    st.pop().ok_or_else(under)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::parse_one;
    use crate::lexer::lex;
    use crate::parser::m_pratt;
    use crate::parser::shunting_yard::shunt;

    fn both(src: &str) -> (Res, Res) {
        let tree = parse_one(src, m_pratt).expect("parses");
        let (rpn, _) = shunt(&lex(src).0, 0).expect("shunts");
        (eval(&tree), eval_rpn(&rpn))
    }

    #[test]
    fn evaluation_is_strict_so_a_short_circuit_still_fails() {
        // `0 && x` would skip `x` in a real language; RPN has no jumps, so both operands run
        let (tree, rpn) = both("0 && 1 / 0");
        assert_eq!(tree, Err("division by zero".into()));
        assert_eq!(rpn, tree);
    }

    #[test]
    fn the_tree_walk_and_the_rpn_machine_agree() {
        for src in [
            "max(a, b, c) + min(d, e)",
            "a ? b : c",
            "e.half ** 2 % 5",
            "5[0] + 5[2]",
        ] {
            let (tree, rpn) = both(src);
            assert!(tree.is_ok(), "{src}");
            assert_eq!(tree, rpn, "{src}");
        }
        assert_eq!(
            both("abs(1, 2)").0,
            Err("wrong number of arguments (2) for `abs`".into())
        );
    }
}
