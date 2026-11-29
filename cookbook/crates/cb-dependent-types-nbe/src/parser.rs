//! The surface syntax and its parser: lambdas with several binders, `(x y : A) -> B`, `A -> B`, `let x : A = d in
//! b`, annotations `(e : A)`, numerals, holes `_` and typed holes `?name`.

use crate::core::R;

#[derive(Clone, Debug)]
pub(crate) enum S {
    Var(String),
    Lam(String, Box<S>),
    App(Box<S>, Box<S>),
    Pi(String, Box<S>, Box<S>),
    Ty,
    Num(usize),
    Ann(Box<S>, Box<S>),
    Hole,
    Named(String),
    Let(String, Box<S>, Box<S>, Box<S>),
}

#[derive(Clone, Debug, PartialEq)]
enum Tk {
    Id(String),
    Num(usize),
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
        } else {
            out.push(Tk::S(match c {
                '\\' => "\\",
                '.' => ".",
                ':' => ":",
                '(' => "(",
                ')' => ")",
                '=' => "=",
                '?' => "?",
                _ => return Err(format!("unexpected character `{c}`")),
            }));
            i += 1;
        }
    }
    Ok(out)
}
struct Parser {
    t: Vec<Tk>,
    i: usize,
}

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
    fn kw(&mut self, s: &str) -> bool {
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
    fn name(&mut self) -> Option<String> {
        match self.peek() {
            Some(Tk::Id(x)) if x != "let" && x != "in" => {
                let x = x.clone();
                self.i += 1;
                Some(x)
            }
            _ => None,
        }
    }
    fn term(&mut self) -> R<S> {
        if self.eat("\\") {
            let mut names = vec![];
            while let Some(n) = self.name() {
                names.push(n);
            }
            if names.is_empty() {
                return Err("expected a binder after `\\`".into());
            }
            self.expect(".")?;
            let mut b = self.term()?;
            for n in names.into_iter().rev() {
                b = S::Lam(n, Box::new(b));
            }
            return Ok(b);
        }
        if self.kw("let") {
            let x = self.name().ok_or("expected a name after let")?;
            self.expect(":")?;
            let ty = self.term()?;
            self.expect("=")?;
            let d = self.term()?;
            if !self.kw("in") {
                return Err("expected `in`".into());
            }
            return Ok(S::Let(x, Box::new(ty), Box::new(d), Box::new(self.term()?)));
        }
        // `(x y : A) -> B`, else `A -> B`, else an application
        if matches!(self.peek(), Some(Tk::S("("))) {
            let save = self.i;
            self.i += 1;
            let mut names = vec![];
            while let Some(n) = self.name() {
                names.push(n);
            }
            if !names.is_empty() && self.eat(":") {
                let a = self.term()?;
                if self.eat(")") && self.eat("->") {
                    let mut b = self.term()?;
                    for n in names.into_iter().rev() {
                        b = S::Pi(n, Box::new(a.clone()), Box::new(b));
                    }
                    return Ok(b);
                }
            }
            self.i = save;
        }
        let a = self.app()?;
        Ok(if self.eat("->") {
            S::Pi("_".into(), Box::new(a), Box::new(self.term()?))
        } else {
            a
        })
    }
    fn starts_atom(&self) -> bool {
        match self.peek() {
            Some(Tk::Num(_)) | Some(Tk::S("(")) | Some(Tk::S("?")) => true,
            Some(Tk::Id(x)) => x != "in" && x != "let",
            _ => false,
        }
    }
    fn app(&mut self) -> R<S> {
        let mut f = self.atom()?;
        while self.starts_atom() {
            f = S::App(Box::new(f), Box::new(self.atom()?));
        }
        Ok(f)
    }
    fn atom(&mut self) -> R<S> {
        match self.peek().cloned() {
            Some(Tk::Num(n)) => {
                self.i += 1;
                Ok(S::Num(n))
            }
            Some(Tk::S("?")) => {
                self.i += 1;
                Ok(S::Named(
                    self.name().ok_or("expected a hole name after `?`")?,
                ))
            }
            Some(Tk::S("(")) => {
                self.i += 1;
                let e = self.term()?;
                let e = if self.eat(":") {
                    S::Ann(Box::new(e), Box::new(self.term()?))
                } else {
                    e
                };
                self.expect(")")?;
                Ok(e)
            }
            Some(Tk::Id(x)) if x == "Type" => {
                self.i += 1;
                Ok(S::Ty)
            }
            Some(Tk::Id(x)) if x == "_" => {
                self.i += 1;
                Ok(S::Hole)
            }
            Some(Tk::Id(_)) => Ok(S::Var(self.name().ok_or("name expected")?)),
            t => Err(format!("unexpected {t:?}")),
        }
    }
}
pub(crate) fn parse(s: &str) -> R<S> {
    let mut p = Parser { t: lex(s)?, i: 0 };
    let e = p.term()?;
    if p.i != p.t.len() {
        return Err(format!("trailing input at token {}", p.i));
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_telescope_becomes_nested_pi_types() {
        let s = parse("(x y : Nat) -> Id Nat x y").unwrap();
        let S::Pi(x, _, rest) = s else { panic!() };
        assert_eq!(x, "x");
        assert!(matches!(*rest, S::Pi(ref y, _, _) if y == "y"));
    }

    #[test]
    fn holes_typed_holes_and_numerals_are_atoms() {
        let s = parse("f _ ?goal 3").unwrap();
        let S::App(rest, three) = s else { panic!() };
        assert!(matches!(*three, S::Num(3)));
        assert!(matches!(*rest, S::App(_, ref g) if matches!(**g, S::Named(ref n) if n == "goal")));
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        assert!(parse("\\. x").unwrap_err().contains("expected a binder"));
        assert!(parse("x )").unwrap_err().contains("trailing input"));
        assert!(parse("x # y").unwrap_err().contains("unexpected character"));
    }
}
