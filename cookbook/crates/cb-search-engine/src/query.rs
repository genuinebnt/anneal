//! The query language: a lexer and a recursive-descent parser. `NOT` binds tighter than `AND`, which binds tighter
//! than `OR`; adjacent words mean `AND`; "quotes" make a phrase and `*` a wildcard. A query holds at most
//! [`MAX_TOKENS`] tokens, which bounds the recursion of parse, eval and drop.

use std::collections::BTreeSet;

use crate::text::{fold, tokenize};

// ---------- query language ----------

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Empty, // a word that tokenises to nothing: matches no document
    Term(String),
    Phrase(Vec<String>),
    Wild(String),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
}

/// Parsing, evaluating and dropping an `Expr` all recurse, and each level of the tree uses up at least one token.
pub const MAX_TOKENS: usize = 256;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum QueryError {
    #[error("query has more than {MAX_TOKENS} tokens")]
    TooLong,
    #[error("unterminated quote")]
    UnterminatedQuote,
    #[error("unexpected end of query")]
    UnexpectedEnd,
    #[error("unexpected token {0:?}")]
    Unexpected(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    LParen,
    RParen,
    Quoted(String),
    Word(String),
}

fn lex(q: &str) -> Result<Vec<Tok>, QueryError> {
    let mut chars = q.chars().peekable();
    let mut toks = Vec::new();
    while let Some(&c) = chars.peek() {
        if toks.len() > MAX_TOKENS {
            break;
        }
        match c {
            '(' | ')' => {
                chars.next();
                toks.push(if c == '(' { Tok::LParen } else { Tok::RParen });
            }
            '"' => {
                chars.next();
                let mut s = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some(c) => s.push(c),
                        None => return Err(QueryError::UnterminatedQuote),
                    }
                }
                toks.push(Tok::Quoted(s));
            }
            c if c.is_whitespace() => {
                chars.next();
            }
            _ => {
                let mut w = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || c == '(' || c == ')' || c == '"' {
                        break;
                    }
                    w.push(c);
                    chars.next();
                }
                toks.push(Tok::Word(w));
            }
        }
    }
    if toks.len() > MAX_TOKENS {
        return Err(QueryError::TooLong);
    }
    Ok(toks)
}

/// Recursive descent, one function per precedence level: or < and < not < atom.
struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek_word(&self, kw: &str) -> bool {
        matches!(self.toks.get(self.pos), Some(Tok::Word(w)) if w == kw)
    }

    fn or(&mut self) -> Result<Expr, QueryError> {
        let mut left = self.and()?;
        while self.peek_word("OR") {
            self.pos += 1;
            left = Expr::Or(Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, QueryError> {
        let mut left = self.not()?;
        loop {
            if self.peek_word("AND") {
                self.pos += 1; // explicit AND
            } else if matches!(self.toks.get(self.pos), None | Some(Tok::RParen))
                || self.peek_word("OR")
            {
                return Ok(left);
            } // otherwise: adjacent operands mean implicit AND
            left = Expr::And(Box::new(left), Box::new(self.not()?));
        }
    }

    fn not(&mut self) -> Result<Expr, QueryError> {
        if self.peek_word("NOT") {
            self.pos += 1;
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Expr, QueryError> {
        let tok = self
            .toks
            .get(self.pos)
            .cloned()
            .ok_or(QueryError::UnexpectedEnd)?;
        self.pos += 1;
        match tok {
            Tok::LParen => {
                let e = self.or()?;
                match self.toks.get(self.pos) {
                    Some(Tok::RParen) => self.pos += 1,
                    Some(t) => return Err(QueryError::Unexpected(format!("{t:?}"))),
                    None => return Err(QueryError::UnexpectedEnd),
                }
                Ok(e)
            }
            Tok::RParen => Err(QueryError::Unexpected(")".into())),
            Tok::Word(w) if w == "AND" || w == "OR" => Err(QueryError::Unexpected(w)),
            Tok::Word(w) if w.contains('*') => Ok(Expr::Wild(fold(&w))),
            Tok::Word(w) | Tok::Quoted(w) => Ok(text_to_expr(&w)),
        }
    }
}

fn text_to_expr(text: &str) -> Expr {
    let mut toks = tokenize(text);
    match toks.len() {
        0 => Expr::Empty,
        1 => Expr::Term(toks.remove(0)),
        _ => Expr::Phrase(toks),
    }
}

pub(crate) fn parse(q: &str) -> Result<Expr, QueryError> {
    let mut p = Parser {
        toks: lex(q)?,
        pos: 0,
    };
    let e = p.or()?;
    match p.toks.get(p.pos) {
        None => Ok(e),
        Some(t) => Err(QueryError::Unexpected(format!("{t:?}"))),
    }
}

/// Terms that should contribute to ranking: those under an even number of NOTs (so `NOT NOT rust` ranks like `rust`).
pub(crate) fn positive_terms(e: &Expr, negated: bool, out: &mut BTreeSet<String>) {
    match e {
        Expr::Term(t) if !negated => {
            out.insert(t.clone());
        }
        Expr::Phrase(ts) if !negated => out.extend(ts.iter().cloned()),
        Expr::And(a, b) | Expr::Or(a, b) => {
            positive_terms(a, negated, out);
            positive_terms(b, negated, out);
        }
        Expr::Not(a) => positive_terms(a, !negated, out),
        Expr::Empty | Expr::Wild(_) | Expr::Term(_) | Expr::Phrase(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(t: &str) -> Box<Expr> {
        Box::new(Expr::Term(t.into()))
    }

    #[test]
    fn not_binds_tighter_than_and_which_binds_tighter_than_or() {
        assert_eq!(
            parse("a OR NOT b c").unwrap(),
            Expr::Or(
                term("a"),
                Box::new(Expr::And(Box::new(Expr::Not(term("b"))), term("c")))
            )
        );
        assert_eq!(
            parse("(a OR b) AND c").unwrap(),
            Expr::And(Box::new(Expr::Or(term("a"), term("b"))), term("c"))
        );
    }

    #[test]
    fn operators_are_keywords_only_in_capitals() {
        assert_eq!(
            parse("rust and").unwrap(),
            Expr::And(term("rust"), term("and"))
        );
        assert_eq!(parse("rust AND"), Err(QueryError::UnexpectedEnd));
        assert_eq!(parse("OR rust"), Err(QueryError::Unexpected("OR".into())));
    }

    #[test]
    fn quotes_make_phrases_and_stars_make_wildcards() {
        assert_eq!(
            parse("\"Memory ordering\"").unwrap(),
            Expr::Phrase(vec!["memory".into(), "ordering".into()])
        );
        assert_eq!(parse("*CAST*").unwrap(), Expr::Wild("*cast*".into()));
        assert_eq!(parse("--").unwrap(), Expr::Empty, "a word with no letters");
    }

    #[test]
    fn only_terms_under_an_even_number_of_nots_rank() {
        let mut out = BTreeSet::new();
        positive_terms(
            &parse("a NOT b NOT NOT c \"d e\"").unwrap(),
            false,
            &mut out,
        );
        assert_eq!(out, BTreeSet::from(["a", "c", "d", "e"].map(String::from)));
    }
}
