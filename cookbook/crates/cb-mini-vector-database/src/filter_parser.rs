//! The filter language's lexer and recursive-descent parser. Errors name the byte where they happened, and
//! nesting deeper than a fixed limit is an error, not a stack overflow.

use crate::error::{DbError, Result};
use crate::filter::{CmpOp, Filter};
use crate::schema::{RESERVED, Value};

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Tok {
    Ident(String),
    Lit(Value),
    Sym(&'static str),
}
pub(crate) fn lex(s: &str) -> Result<Vec<(usize, Tok)>> {
    let b = s.as_bytes();
    let (mut i, mut out) = (0, vec![]);
    let fail = |at, msg: &str| {
        Err(DbError::FilterSyntax {
            at,
            msg: msg.into(),
        })
    };
    while i < b.len() {
        let (start, c) = (i, b[i]);
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let word = &s[start..i];
            out.push((
                start,
                match word {
                    "true" => Tok::Lit(Value::Bool(true)),
                    "false" => Tok::Lit(Value::Bool(false)),
                    _ => Tok::Ident(word.into()),
                },
            ));
        } else if c.is_ascii_digit() || (c == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let Ok(n) = s[start..i].parse() else {
                return fail(start, "integer out of range");
            };
            out.push((start, Tok::Lit(Value::Int(n))));
        } else if c == b'"' {
            // walk by chars so that multi-byte characters inside strings survive
            let mut text = String::new();
            let mut chars = s[i + 1..].char_indices();
            loop {
                match chars.next() {
                    None => return fail(start, "unterminated string"),
                    Some((off, '"')) => {
                        i += off + 2;
                        break;
                    }
                    Some((_, '\\')) => match chars.next() {
                        Some((_, e @ ('"' | '\\'))) => text.push(e),
                        _ => return fail(start, "bad escape"),
                    },
                    Some((_, ch)) => text.push(ch),
                }
            }
            out.push((start, Tok::Lit(Value::Str(text))));
        } else {
            // two-character symbols first, so that "<=" is not read as "<" then "="
            let Some(sym) = [
                "..", "!=", "<=", ">=", "=", "<", ">", "(", ")", "[", "]", ",",
            ]
            .into_iter()
            .find(|p| b[i..].starts_with(p.as_bytes())) else {
                return fail(start, "unexpected character");
            };
            i += sym.len();
            out.push((start, Tok::Sym(sym)));
        }
    }
    Ok(out)
}
const MAX_DEPTH: usize = 64;
/// Recursive descent, loosest binding first: or < and < not < atom.
pub(crate) struct Parser {
    toks: Vec<(usize, Tok)>,
    pos: usize,
    end: usize,
}
impl Parser {
    pub(crate) fn parse(s: &str) -> Result<Filter> {
        let mut p = Parser {
            toks: lex(s)?,
            pos: 0,
            end: s.len(),
        };
        let f = p.or(0)?;
        if p.pos != p.toks.len() {
            return p.fail("unexpected trailing input");
        }
        Ok(f)
    }
    fn fail<T>(&self, msg: &str) -> Result<T> {
        Err(DbError::FilterSyntax {
            at: self.toks.get(self.pos).map_or(self.end, |t| t.0),
            msg: msg.into(),
        })
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.1)
    }
    fn eat_word(&mut self, w: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Ident(x)) if x == w);
        self.pos += hit as usize;
        hit
    }
    fn eat_sym(&mut self, s: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Sym(x)) if *x == s);
        self.pos += hit as usize;
        hit
    }
    fn literal(&mut self) -> Result<Value> {
        match self.peek().cloned() {
            Some(Tok::Lit(v)) => {
                self.pos += 1;
                Ok(v)
            }
            _ => self.fail("expected a literal"),
        }
    }
    fn or(&mut self, depth: usize) -> Result<Filter> {
        let mut parts = vec![self.and(depth)?];
        while self.eat_word("or") {
            parts.push(self.and(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Filter::Or(parts)
        })
    }
    fn and(&mut self, depth: usize) -> Result<Filter> {
        let mut parts = vec![self.unary(depth)?];
        while self.eat_word("and") {
            parts.push(self.unary(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Filter::And(parts)
        })
    }
    fn unary(&mut self, depth: usize) -> Result<Filter> {
        // every recursive path ("not not ...", "((((") passes through here, so one limit bounds the stack
        if depth >= MAX_DEPTH {
            return self.fail("expression nested too deeply");
        }
        if self.eat_word("not") {
            return Ok(Filter::Not(Box::new(self.unary(depth + 1)?)));
        }
        if self.eat_sym("(") {
            let f = self.or(depth + 1)?;
            return if self.eat_sym(")") {
                Ok(f)
            } else {
                self.fail("expected ')'")
            };
        }
        let Some(Tok::Ident(name)) = self.peek().cloned() else {
            return self.fail("expected a field name");
        };
        if RESERVED.contains(&name.as_str()) {
            return self.fail("expected a field name, found a keyword");
        }
        self.pos += 1;
        if self.eat_word("in") {
            if self.eat_sym("[") {
                let mut set = vec![];
                if !self.eat_sym("]") {
                    loop {
                        set.push(self.literal()?);
                        if self.eat_sym("]") {
                            break;
                        }
                        if !self.eat_sym(",") {
                            return self.fail("expected ',' or ']'");
                        }
                    }
                }
                return Ok(Filter::In(name, set));
            }
            let lo = self.literal()?;
            if !self.eat_sym("..") {
                return self.fail("expected '..'");
            }
            return match (lo, self.literal()?) {
                (Value::Int(a), Value::Int(b)) => Ok(Filter::Range(name, a, b)),
                _ => self.fail("range bounds must be integers"),
            };
        }
        match CmpOp::ALL.into_iter().find(|op| self.eat_sym(op.symbol())) {
            Some(op) => Ok(Filter::Cmp(name, op, self.literal()?)),
            None => self.fail("expected a comparison or 'in'"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Meta;

    fn meta(pairs: &[(&str, Value)]) -> Meta {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn the_printer_and_the_parser_agree() {
        let text =
            r#"genre = "jazz" and (year in 1990..1999 or not live = true) and label in ["a", "b"]"#;
        let f = Parser::parse(text).unwrap();
        assert_eq!(Parser::parse(&f.to_string()).unwrap(), f);
    }

    #[test]
    fn a_comparison_on_a_missing_field_is_false_so_not_includes_the_row() {
        let f = Parser::parse("not live = true").unwrap();
        assert!(f.matches(&meta(&[])), "two-valued logic, unlike SQL");
        assert!(!f.matches(&meta(&[("live", Value::Bool(true))])));
        let r = Parser::parse("year in 1990..1999").unwrap();
        assert!(
            r.matches(&meta(&[("year", Value::Int(1999))])),
            "ranges include both ends"
        );
    }

    #[test]
    fn errors_name_the_byte_and_deep_nesting_is_refused() {
        assert_eq!(
            Parser::parse("year >"),
            Err(DbError::FilterSyntax {
                at: 6,
                msg: "expected a literal".into()
            })
        );
        let deep = "(".repeat(100) + "a = 1" + &")".repeat(100);
        assert!(Parser::parse(&deep).is_err());
        assert!(Parser::parse("a = 1 b").is_err(), "trailing input");
    }
}
