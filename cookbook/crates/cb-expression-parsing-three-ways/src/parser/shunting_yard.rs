//! Method (d): shunting-yard. An explicit operator stack turns the tokens into RPN (postfix order) with no recursion
//! at all, so nesting depth is unbounded. `rpn_to_expr` builds the tree from the RPN so the methods can be compared.

use crate::ast::{BinOp, Expr, UnOp, bin, bin_of, un, un_of};
use crate::diag::{ATOM_EXPECTED, Diag, chain_err, unexpected};
use crate::token::{K, Token};

// SECTION-BEGIN shunting yard
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Rpn {
    Num(i64),
    Var(String),
    Un(UnOp),
    Bin(BinOp),
    Tern,
    Call(usize),
    Index,
    Member(String),
}
#[derive(Clone, Copy)]
enum Item {
    Un(UnOp),
    Bin(BinOp),
}
impl Item {
    fn prec(self) -> u8 {
        match self {
            Item::Un(_) => 7,
            Item::Bin(o) => o.prec(),
        }
    }
    fn rpn(self) -> Rpn {
        match self {
            Item::Un(o) => Rpn::Un(o),
            Item::Bin(o) => Rpn::Bin(o),
        }
    }
}
/// Operator-stack entries. `Quest`/`Colon` are the two halves of a ternary; the bracket kinds remember what to emit on close.
enum Fr {
    Op(Item),
    Quest,
    Colon,
    Paren,
    Call { commas: usize, open: usize },
    Bracket,
}
fn closer_expected(f: &Fr) -> &'static [&'static str] {
    match f {
        Fr::Bracket => &["`]`"],
        Fr::Call { .. } => &["`,`", "`)`"],
        _ => &["`)`"],
    }
}
/// Pop operators (and finished ternaries) to the output until a bracket frame or the bottom; an open `?` is an error.
fn unwind(st: &mut Vec<Fr>, out: &mut Vec<Rpn>, t: &Token) -> Result<Option<Fr>, Diag> {
    while let Some(f) = st.pop() {
        match f {
            Fr::Op(i) => out.push(i.rpn()),
            Fr::Colon => out.push(Rpn::Tern),
            Fr::Quest => return Err(unexpected(t, &["`:`"])),
            bracket => return Ok(Some(bracket)),
        }
    }
    Ok(None)
}
/// Pure iteration, no recursion: nesting lives in the explicit `st` Vec, so depth is bounded only by memory.
pub(crate) fn shunt(toks: &[Token], start: usize) -> Result<(Vec<Rpn>, usize), Diag> {
    let (mut out, mut st, mut i, mut want_operand) = (Vec::new(), Vec::<Fr>::new(), start, true);
    loop {
        let t = &toks[i.min(toks.len() - 1)];
        if want_operand {
            match &t.kind {
                K::Num(n) => {
                    out.push(Rpn::Num(*n));
                    want_operand = false;
                }
                K::Id(s) => {
                    out.push(Rpn::Var(s.clone()));
                    want_operand = false;
                }
                // `f()`: a `)` right after a call's `(` closes an empty argument list
                K::RParen if matches!(st.last(), Some(Fr::Call { open, .. }) if *open + 1 == i) => {
                    st.pop();
                    out.push(Rpn::Call(0));
                    want_operand = false;
                }
                K::LParen => st.push(Fr::Paren),
                k if un_of(k).is_some() => st.push(Fr::Op(Item::Un(un_of(k).unwrap_or(UnOp::Neg)))),
                _ => return Err(unexpected(t, ATOM_EXPECTED)),
            }
            i += 1;
            continue;
        }
        match &t.kind {
            k if bin_of(k).is_some() => {
                let op = bin_of(k).unwrap_or(BinOp::Add);
                while let Some(Fr::Op(top)) = st.last() {
                    let (tp, cp) = (top.prec(), op.prec());
                    if tp == cp && op.is_cmp() {
                        return Err(chain_err(t));
                    }
                    // pop stronger operators; equal ones too when left associative (`**` is the only right-assoc one)
                    if tp > cp || (tp == cp && op != BinOp::Pow) {
                        out.push(top.rpn());
                        st.pop();
                    } else {
                        break;
                    }
                }
                st.push(Fr::Op(Item::Bin(op)));
                want_operand = true;
            }
            K::Quest => {
                while let Some(Fr::Op(top)) = st.last() {
                    out.push(top.rpn());
                    st.pop();
                }
                st.push(Fr::Quest);
                want_operand = true;
            }
            K::Colon => {
                let mut found = false;
                while let Some(f) = st.pop() {
                    match f {
                        Fr::Op(it) => out.push(it.rpn()),
                        Fr::Colon => out.push(Rpn::Tern), // inner else-branch ended
                        Fr::Quest => {
                            st.push(Fr::Colon);
                            found = true;
                            break;
                        }
                        b => return Err(unexpected(t, closer_expected(&b))),
                    }
                }
                if !found {
                    return Ok((out, i)); // a `:` that belongs to nobody ends the expression; the caller reports it
                }
                want_operand = true;
            }
            K::LParen => {
                st.push(Fr::Call { commas: 0, open: i });
                want_operand = true;
            }
            K::LBracket => {
                st.push(Fr::Bracket);
                want_operand = true;
            }
            K::Dot => match toks.get(i + 1).map(|n| (&n.kind, n)) {
                Some((K::Id(s), _)) => {
                    out.push(Rpn::Member(s.clone()));
                    i += 1;
                }
                Some((_, n)) => return Err(unexpected(n, &["identifier"])),
                None => return Err(unexpected(t, &["identifier"])),
            },
            K::RParen => match unwind(&mut st, &mut out, t)? {
                None => return Ok((out, i)),
                Some(Fr::Paren) => {}
                Some(Fr::Call { commas, open }) => {
                    out.push(Rpn::Call(if i == open + 1 { 0 } else { commas + 1 }))
                }
                Some(b) => return Err(unexpected(t, closer_expected(&b))),
            },
            K::RBracket => match unwind(&mut st, &mut out, t)? {
                None => return Ok((out, i)),
                Some(Fr::Bracket) => out.push(Rpn::Index),
                Some(b) => return Err(unexpected(t, closer_expected(&b))),
            },
            K::Comma => match unwind(&mut st, &mut out, t)? {
                None => return Ok((out, i)),
                Some(Fr::Call { commas, open }) => {
                    st.push(Fr::Call {
                        commas: commas + 1,
                        open,
                    });
                    want_operand = true;
                }
                Some(b) => return Err(unexpected(t, closer_expected(&b))),
            },
            _ => {
                // Anything else ends the expression; it is only legal if no bracket is still open.
                return match unwind(&mut st, &mut out, t)? {
                    None => Ok((out, i)),
                    Some(b) => Err(unexpected(t, closer_expected(&b))),
                };
            }
        }
        i += 1;
    }
}
/// RPN -> tree with an explicit stack (so the result of the iterative parse is comparable with the other methods).
fn rpn_to_expr(rpn: &[Rpn]) -> Option<Expr> {
    let mut st: Vec<Expr> = vec![];
    for item in rpn {
        let e = match item {
            Rpn::Num(n) => Expr::Num(*n),
            Rpn::Var(v) => Expr::Var(v.clone()),
            Rpn::Un(o) => un(*o, st.pop()?),
            Rpn::Bin(o) => {
                let r = st.pop()?;
                bin(*o, st.pop()?, r)
            }
            Rpn::Tern => {
                let (f, t) = (st.pop()?, st.pop()?);
                Expr::Tern(Box::new(st.pop()?), Box::new(t), Box::new(f))
            }
            Rpn::Call(n) => {
                let args = st.split_off(st.len().checked_sub(*n)?);
                Expr::Call(Box::new(st.pop()?), args)
            }
            Rpn::Index => {
                let i = st.pop()?;
                Expr::Index(Box::new(st.pop()?), Box::new(i))
            }
            Rpn::Member(n) => Expr::Member(Box::new(st.pop()?), n.clone()),
        };
        st.push(e);
    }
    let e = st.pop()?;
    st.is_empty().then_some(e)
}
pub(crate) fn m_shunt(t: &[Token], pos: usize) -> Result<(Expr, usize), Diag> {
    let (rpn, end) = shunt(t, pos)?;
    let e = rpn_to_expr(&rpn).ok_or_else(|| Diag {
        span: t[pos].span,
        message: "internal: malformed RPN".into(),
        expected: vec![],
    })?;
    Ok((e, end))
}
pub(crate) fn rpn_string(rpn: &[Rpn]) -> String {
    let words: Vec<String> = rpn
        .iter()
        .map(|r| match r {
            Rpn::Num(n) => n.to_string(),
            Rpn::Var(v) => v.clone(),
            Rpn::Un(o) => {
                if *o == UnOp::Neg {
                    "neg".into()
                } else {
                    "not".into()
                }
            }
            Rpn::Bin(o) => o.sym().into(),
            Rpn::Tern => "?:".into(),
            Rpn::Call(n) => format!("call/{n}"),
            Rpn::Index => "[]".into(),
            Rpn::Member(m) => format!(".{m}"),
        })
        .collect();
    words.join(" ")
}
// SECTION-END shunting yard

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn rpn(src: &str) -> String {
        rpn_string(&shunt(&lex(src).0, 0).expect("shunts").0)
    }

    #[test]
    fn operators_come_out_in_postfix_order() {
        assert_eq!(rpn("a - b * c"), "a b c * -");
        assert_eq!(rpn("a ? b : c"), "a b c ?:");
        assert_eq!(rpn("f(a, b)"), "f a b call/2");
    }

    #[test]
    fn nesting_has_no_depth_limit() {
        let deep = format!("{}1{}", "(".repeat(50_000), ")".repeat(50_000));
        assert_eq!(m_shunt(&lex(&deep).0, 0).unwrap().0, Expr::Num(1));
    }
}
