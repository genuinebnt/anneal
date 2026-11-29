//! The scanner: source text to tokens with spans. Strings take escapes, `//` and NESTED `/* */` comments are skipped,
//! and a lexical error is a diagnostic: scanning goes on, so later errors are still found.

use std::rc::Rc;

use crate::errors::{At, Diag, Span};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum T {
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Dot,
    Minus,
    Plus,
    Semi,
    Slash,
    Star,
    Percent,
    Bang,
    BangEq,
    Eq,
    EqEq,
    Gt,
    Ge,
    Lt,
    Le,
    Ident(Rc<str>),
    Str(Rc<str>),
    Num(f64),
    And,
    Break,
    Class,
    Continue,
    Else,
    False,
    For,
    Fun,
    If,
    Nil,
    Or,
    Return,
    Super,
    This,
    True,
    Var,
    While,
    Eof,
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub(crate) t: T,
    pub(crate) span: Span,
}

pub(crate) fn keyword(s: &str) -> Option<T> {
    Some(match s {
        "and" => T::And,
        "break" => T::Break,
        "class" => T::Class,
        "continue" => T::Continue,
        "else" => T::Else,
        "false" => T::False,
        "for" => T::For,
        "fun" => T::Fun,
        "if" => T::If,
        "nil" => T::Nil,
        "or" => T::Or,
        "return" => T::Return,
        "super" => T::Super,
        "this" => T::This,
        "true" => T::True,
        "var" => T::Var,
        "while" => T::While,
        _ => return None,
    })
}

/// Scan the whole input; lexical errors are collected and scanning continues so later errors are still found.
pub(crate) fn scan(src: &str) -> (Vec<Token>, Vec<Diag>) {
    let b = src.as_bytes();
    let (mut toks, mut diags) = (Vec::new(), Vec::new());
    let (mut i, mut line) = (0usize, 1u32);
    while i < b.len() {
        let (start, tok_line) = (i, line);
        let c = b[i];
        i += 1;
        let two = |i: &mut usize, next: u8, yes: T, no: T| {
            if b.get(*i) == Some(&next) {
                *i += 1;
                yes
            } else {
                no
            }
        };
        let t = match c {
            b'\n' => {
                line += 1;
                continue;
            }
            b' ' | b'\t' | b'\r' => continue,
            b'(' => T::LParen,
            b')' => T::RParen,
            b'{' => T::LBrace,
            b'}' => T::RBrace,
            b',' => T::Comma,
            b'.' => T::Dot,
            b'-' => T::Minus,
            b'+' => T::Plus,
            b';' => T::Semi,
            b'*' => T::Star,
            b'%' => T::Percent,
            b'!' => two(&mut i, b'=', T::BangEq, T::Bang),
            b'=' => two(&mut i, b'=', T::EqEq, T::Eq),
            b'<' => two(&mut i, b'=', T::Le, T::Lt),
            b'>' => two(&mut i, b'=', T::Ge, T::Gt),
            b'/' => match b.get(i) {
                Some(b'/') => {
                    while i < b.len() && b[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                Some(b'*') => {
                    // Nested block comments: count `/*` and `*/` so commenting out code that has comments works.
                    i += 1;
                    let mut depth = 1;
                    while i < b.len() && depth > 0 {
                        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                            depth += 1;
                            i += 2;
                        } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                            depth -= 1;
                            i += 2;
                        } else {
                            if b[i] == b'\n' {
                                line += 1;
                            }
                            i += 1;
                        }
                    }
                    if depth > 0 {
                        let span = Span {
                            start,
                            end: start + 2,
                            line: tok_line,
                        };
                        diags.push(Diag::error(
                            span,
                            At::Nowhere,
                            "Unterminated block comment.",
                        ));
                    }
                    continue;
                }
                _ => T::Slash,
            },
            b'"' => {
                let (mut buf, mut closed) = (Vec::new(), false);
                while i < b.len() {
                    let ch = b[i];
                    i += 1;
                    match ch {
                        b'"' => {
                            closed = true;
                            break;
                        }
                        b'\\' => {
                            let esc = match b.get(i) {
                                Some(b'n') => Some(b'\n'),
                                Some(b't') => Some(b'\t'),
                                Some(b'\\') => Some(b'\\'),
                                Some(b'"') => Some(b'"'),
                                _ => None,
                            };
                            match esc {
                                Some(e) => buf.push(e),
                                None => {
                                    // The whole character after the backslash: never split a UTF-8 sequence.
                                    let width = src[i..].chars().next().map_or(0, char::len_utf8);
                                    let span = Span {
                                        start: i - 1,
                                        end: i + width,
                                        line,
                                    };
                                    diags.push(Diag::error(
                                        span,
                                        At::Nowhere,
                                        "Invalid escape sequence.",
                                    ));
                                }
                            }
                            i += src
                                .get(i..)
                                .and_then(|rest| rest.chars().next())
                                .map_or(1, char::len_utf8);
                        }
                        b'\n' => {
                            line += 1;
                            buf.push(ch);
                        }
                        _ => buf.push(ch),
                    }
                }
                if !closed {
                    let span = Span {
                        start,
                        end: b.len().min(start + 1),
                        line: tok_line,
                    };
                    diags.push(Diag::error(span, At::Nowhere, "Unterminated string."));
                    continue;
                }
                T::Str(Rc::from(String::from_utf8_lossy(&buf).as_ref()))
            }
            b'0'..=b'9' => {
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                T::Num(src[start..i].parse().unwrap_or(0.0))
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let word = &src[start..i];
                keyword(word).unwrap_or_else(|| T::Ident(Rc::from(word)))
            }
            _ => {
                // Not ASCII-significant: decode the whole char so the span never splits a UTF-8 sequence.
                let ch = src[start..].chars().next().unwrap_or('?');
                i = start + ch.len_utf8();
                let span = Span {
                    start,
                    end: i,
                    line: tok_line,
                };
                diags.push(Diag::error(
                    span,
                    At::Nowhere,
                    &format!("Unexpected character '{ch}'."),
                ));
                continue;
            }
        };
        toks.push(Token {
            t,
            span: Span {
                start,
                end: i,
                line: tok_line,
            },
        });
    }
    toks.push(Token {
        t: T::Eof,
        span: Span {
            start: b.len(),
            end: b.len(),
            line,
        },
    });
    (toks, diags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<T> {
        let (toks, diags) = scan(src);
        assert!(diags.is_empty(), "{diags:?}");
        toks.into_iter().map(|t| t.t).collect()
    }

    #[test]
    fn keywords_identifiers_and_two_character_operators() {
        assert_eq!(
            kinds("var whiley = 1 <= 2;"),
            [
                T::Var,
                T::Ident("whiley".into()),
                T::Eq,
                T::Num(1.0),
                T::Le,
                T::Num(2.0),
                T::Semi,
                T::Eof
            ]
        );
    }

    #[test]
    fn block_comments_nest_and_count_their_lines() {
        let (toks, diags) = scan("/* a /* b */ still a comment\n */ nil");
        assert!(diags.is_empty());
        assert_eq!(toks[0].t, T::Nil);
        assert_eq!(toks[0].span.line, 2);
    }

    #[test]
    fn a_lexical_error_does_not_stop_the_scan() {
        let (toks, diags) = scan("$ 1 # 2");
        assert_eq!(diags.len(), 2);
        assert_eq!(
            toks.iter().map(|t| t.t.clone()).collect::<Vec<_>>(),
            [T::Num(1.0), T::Num(2.0), T::Eof]
        );
    }
}
