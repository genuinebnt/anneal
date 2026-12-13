//! A small parser for `\x y. t`, left-associative application and parentheses, so tests and the library of
//! encodings can be written as text.

use crate::named::{T, app, lam};

// ------------------------------------------------------------------ parser: `\x y. t`, application, parentheses
struct P<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn ident(&mut self) -> Option<String> {
        self.ws();
        let st = self.i;
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_alphanumeric() || b"_'".contains(&self.s[self.i]))
        {
            self.i += 1;
        }
        (st != self.i).then(|| String::from_utf8_lossy(&self.s[st..self.i]).into_owned())
    }
    fn term(&mut self) -> Result<T, String> {
        if self.peek() == Some(b'\\') {
            self.i += 1;
            let mut names = vec![];
            while let Some(n) = self.ident() {
                names.push(n);
            }
            if names.is_empty() || self.peek() != Some(b'.') {
                return Err(format!("expected `x. ` after backslash at byte {}", self.i));
            }
            self.i += 1;
            let mut body = self.term()?;
            for n in names.iter().rev() {
                body = lam(n, body);
            }
            return Ok(body);
        }
        let mut f = self.atom()?;
        while matches!(self.peek(), Some(c) if c == b'(' || c == b'_' || c == b'\'' || c.is_ascii_alphanumeric())
        {
            f = app(f, self.atom()?);
        }
        Ok(f)
    }
    fn atom(&mut self) -> Result<T, String> {
        match self.peek() {
            Some(b'(') => {
                self.i += 1;
                let t = self.term()?;
                if self.peek() != Some(b')') {
                    return Err(format!("expected `)` at byte {}", self.i));
                }
                self.i += 1;
                Ok(t)
            }
            _ => self
                .ident()
                .map(T::V)
                .ok_or_else(|| format!("expected a variable at byte {}", self.i)),
        }
    }
}
pub(crate) fn parse(s: &str) -> Result<T, String> {
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
    };
    let t = p.term()?;
    if p.peek().is_some() {
        return Err(format!("trailing input at byte {}", p.i));
    }
    Ok(t)
}
pub(crate) fn pt(s: &str) -> T {
    parse(s).unwrap_or_else(|e| panic!("parse {s:?}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::named::var;

    #[test]
    fn several_binders_after_one_backslash_nest() {
        assert_eq!(pt(r"\x y. x"), lam("x", lam("y", var("x"))));
    }

    #[test]
    fn application_is_left_associative() {
        assert_eq!(pt("a b c"), app(app(var("a"), var("b")), var("c")));
        assert_eq!(pt("a (b c)"), app(var("a"), app(var("b"), var("c"))));
    }

    #[test]
    fn errors_name_the_byte_where_parsing_stopped() {
        assert_eq!(parse("x )").unwrap_err(), "trailing input at byte 2");
        assert!(parse(r"\. x").unwrap_err().starts_with("expected `x. `"));
    }
}
