//! The syntax tree, the error type with its source span, and the lexer. Every node keeps the byte range it came from,
//! so a type error can point at the exact fragment of the source.

#[derive(Clone, Debug)]
pub(crate) struct Expr {
    pub(crate) k: K,
    pub(crate) lo: usize,
    pub(crate) hi: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum K {
    Int(i64),
    Bool(bool),
    Nil,
    Var(String),
    Lam(String, Box<Expr>),
    App(Box<Expr>, Box<Expr>),
    Let(String, Box<Expr>, Box<Expr>),
    LetRec(String, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Pair(Box<Expr>, Box<Expr>),
}
pub(crate) fn mk(k: K) -> Expr {
    Expr { k, lo: 0, hi: 0 }
}

#[derive(Debug, Clone)]
pub(crate) struct TypeError {
    pub(crate) msg: String,
    pub(crate) lo: usize,
    pub(crate) hi: usize,
}
pub(crate) type Res<T> = Result<T, TypeError>;
pub(crate) fn err<T>(msg: impl Into<String>, lo: usize, hi: usize) -> Res<T> {
    Err(TypeError {
        msg: msg.into(),
        lo,
        hi,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Int(i64),
    Id(String),
    Sym(&'static str),
    Eof,
}
const SYMS: [&str; 15] = [
    "::", "==", "[]", "\\", ".", "=", "(", ")", ",", "+", "-", "*", "<", "[", "]",
];
pub(crate) const KEYWORDS: [&str; 8] = ["let", "rec", "in", "if", "then", "else", "true", "false"];

pub(crate) fn lex(src: &str) -> Res<Vec<(Tok, usize, usize)>> {
    let b = src.as_bytes();
    let (mut i, mut out) = (0, vec![]);
    while i < b.len() {
        let ch = b[i] as char;
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() {
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            out.push((Tok::Int(src[s..i].parse().unwrap_or(i64::MAX)), s, i));
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let s = i;
            while i < b.len()
                && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'\'')
            {
                i += 1;
            }
            out.push((Tok::Id(src[s..i].to_string()), s, i));
        } else if let Some(s) = SYMS.iter().find(|s| src[i..].starts_with(**s)) {
            out.push((Tok::Sym(s), i, i + s.len()));
            i += s.len();
        } else {
            return err(format!("unexpected character `{ch}`"), i, i + 1);
        }
    }
    out.push((Tok::Eof, src.len(), src.len()));
    Ok(out)
}
