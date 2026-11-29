//! The lexer and a recursive-descent parser for terms and types, so tests and demos can be written as text. The
//! printer and the parser round-trip: `parse(show(e)) == e`.

use std::collections::BTreeMap;

use crate::terms::{E, bx, eapp, prim_inc};
use crate::types::{R, Ty, forall, fun};

#[derive(Clone, Debug, PartialEq)]
enum Tk {
    Id(String),
    Num(i64),
    S(&'static str),
}
fn lex(s: &str) -> R<Vec<Tk>> {
    let cs: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let st = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            out.push(Tk::Num(
                cs[st..i]
                    .iter()
                    .collect::<String>()
                    .parse()
                    .map_err(|_| "bad number")?,
            ));
        } else if c.is_alphabetic() || c == '_' {
            let st = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_' || cs[i] == '\'') {
                i += 1;
            }
            out.push(Tk::Id(cs[st..i].iter().collect()));
        } else if c == '-' && cs.get(i + 1) == Some(&'>') {
            out.push(Tk::S("->"));
            i += 2;
        } else if c == '/' && cs.get(i + 1) == Some(&'\\') {
            out.push(Tk::S("/\\"));
            i += 2;
        } else {
            let s = match c {
                '\\' => "\\",
                '.' => ".",
                ':' => ":",
                ',' => ",",
                '=' => "=",
                '[' => "[",
                ']' => "]",
                '{' => "{",
                '}' => "}",
                '(' => "(",
                ')' => ")",
                _ => return Err(format!("unexpected character `{c}`")),
            };
            out.push(Tk::S(s));
            i += 1;
        }
    }
    Ok(out)
}
struct Parser {
    t: Vec<Tk>,
    i: usize,
}
const KW: [&str; 6] = ["if", "then", "else", "forall", "true", "false"];
impl Parser {
    fn peek(&self) -> Option<&Tk> {
        self.t.get(self.i)
    }
    fn eat(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Some(Tk::S(x)) if *x == s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn eat_kw(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Some(Tk::Id(x)) if x == s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> R<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(format!("expected `{s}`, found {:?}", self.peek()))
        }
    }
    fn ident(&mut self) -> R<String> {
        match self.peek().cloned() {
            Some(Tk::Id(x)) if !KW.contains(&x.as_str()) => {
                self.i += 1;
                Ok(x)
            }
            t => Err(format!("expected a name, found {t:?}")),
        }
    }
    fn ty(&mut self) -> R<Ty> {
        if self.eat_kw("forall") {
            let mut names = vec![self.ident()?];
            while !matches!(self.peek(), Some(Tk::S("."))) {
                names.push(self.ident()?);
            }
            self.expect(".")?;
            let mut b = self.ty()?;
            for n in names.iter().rev() {
                b = forall(n, b);
            }
            return Ok(b);
        }
        let a = self.ty_atom()?;
        Ok(if self.eat("->") {
            fun(a, self.ty()?)
        } else {
            a
        })
    }
    fn ty_atom(&mut self) -> R<Ty> {
        if self.eat("(") {
            let t = self.ty()?;
            self.expect(")")?;
            return Ok(t);
        }
        if self.eat("{") {
            let mut m = BTreeMap::new();
            while !self.eat("}") {
                if !m.is_empty() {
                    self.expect(",")?;
                }
                let l = self.ident()?;
                self.expect(":")?;
                m.insert(l, self.ty()?);
            }
            return Ok(Ty::Rec(m));
        }
        Ok(match self.ident()?.as_str() {
            "Int" => Ty::Int,
            "Bool" => Ty::Bool,
            "Top" => Ty::Top,
            x => Ty::Var(x.to_string()),
        })
    }
    fn term(&mut self) -> R<E> {
        if self.eat("\\") {
            let x = self.ident()?;
            let t = if self.eat(":") {
                Some(self.ty()?)
            } else {
                None
            };
            self.expect(".")?;
            return Ok(E::Lam(x, t, bx(self.term()?)));
        }
        if self.eat("/\\") {
            let a = self.ident()?;
            self.expect(".")?;
            return Ok(E::TLam(a, bx(self.term()?)));
        }
        if self.eat_kw("if") {
            let c = self.term()?;
            if !self.eat_kw("then") {
                return Err("expected `then`".into());
            }
            let t = self.term()?;
            if !self.eat_kw("else") {
                return Err("expected `else`".into());
            }
            return Ok(E::If(bx(c), bx(t), bx(self.term()?)));
        }
        let mut f = self.postfix()?;
        while self.starts_atom() {
            f = eapp(f, self.postfix()?);
        }
        Ok(f)
    }
    fn starts_atom(&self) -> bool {
        match self.peek() {
            Some(Tk::Num(_)) | Some(Tk::S("(")) | Some(Tk::S("{")) => true,
            Some(Tk::Id(x)) => !["then", "else", "forall"].contains(&x.as_str()),
            _ => false,
        }
    }
    fn postfix(&mut self) -> R<E> {
        let mut a = self.atom()?;
        loop {
            if self.eat(".") {
                a = E::Proj(bx(a), self.ident()?);
            } else if self.eat("[") {
                let t = self.ty()?;
                self.expect("]")?;
                a = E::TApp(bx(a), t);
            } else {
                return Ok(a);
            }
        }
    }
    fn atom(&mut self) -> R<E> {
        match self.peek().cloned() {
            Some(Tk::Num(n)) => {
                self.i += 1;
                Ok(E::Int(n))
            }
            Some(Tk::Id(x)) if x == "true" || x == "false" => {
                self.i += 1;
                Ok(E::Bool(x == "true"))
            }
            Some(Tk::Id(x)) if x == "inc" => {
                self.i += 1;
                Ok(prim_inc())
            }
            Some(Tk::S("(")) => {
                self.i += 1;
                let e = self.term()?;
                let e = if self.eat(":") {
                    E::Ann(bx(e), self.ty()?)
                } else {
                    e
                };
                self.expect(")")?;
                Ok(e)
            }
            Some(Tk::S("{")) => {
                self.i += 1;
                let mut fs = vec![];
                while !self.eat("}") {
                    if !fs.is_empty() {
                        self.expect(",")?;
                    }
                    let l = self.ident()?;
                    self.expect("=")?;
                    fs.push((l, self.term()?));
                }
                Ok(E::Rec(fs))
            }
            Some(Tk::Id(_)) => Ok(E::Var(self.ident()?)),
            t => Err(format!("unexpected {t:?}")),
        }
    }
}
pub(crate) fn parse(s: &str) -> R<E> {
    let mut p = Parser { t: lex(s)?, i: 0 };
    let e = p.term()?;
    if p.i != p.t.len() {
        return Err(format!("trailing tokens at {}", p.i));
    }
    Ok(e)
}
pub(crate) fn parse_ty(s: &str) -> R<Ty> {
    let mut p = Parser { t: lex(s)?, i: 0 };
    let t = p.ty()?;
    if p.i != p.t.len() {
        return Err("trailing tokens".into());
    }
    Ok(t)
}
pub(crate) fn pe(s: &str) -> E {
    parse(s).unwrap_or_else(|e| panic!("parse {s:?}: {e}"))
}
pub(crate) fn pty(s: &str) -> Ty {
    parse_ty(s).unwrap_or_else(|e| panic!("parse type {s:?}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terms::show_e;
    use crate::types::show_ty;

    #[test]
    fn printing_and_parsing_round_trip() {
        for src in [
            r"/\a. \x:a. x",
            r"(\r:{a:Int}. r.a) {a = 1, b = true}",
            r"if true then 1 else 2",
        ] {
            let e = pe(src);
            assert_eq!(pe(&show_e(&e)), e, "{src}");
        }
        let t = pty("forall a. (a -> a) -> {l: a, m: Top}");
        assert_eq!(pty(&show_ty(&t)), t);
    }

    #[test]
    fn malformed_text_is_an_error_not_a_panic() {
        assert!(parse("(").is_err());
        assert!(parse(r"\x").is_err());
        assert!(parse_ty("forall . a").is_err());
    }
}
