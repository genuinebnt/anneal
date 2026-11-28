//! The lexer: bytes to tokens, each with its byte span. Identifiers and keywords are lower-cased (SQL is
//! case-insensitive), `''` inside a string is an escaped quote, and `!=` is read as `<>`.

use crate::value::{Res, Span, SqlError};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tk {
    Ident(String), // lower-cased: SQL identifiers and keywords are case-insensitive
    Int(i64),
    Str(String),
    Sym(&'static str),
}
#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub(crate) tk: Tk,
    pub(crate) span: Span,
}

pub(crate) fn parse_err<T>(msg: impl Into<String>, start: usize, end: usize) -> Res<T> {
    Err(SqlError::Parse {
        msg: msg.into(),
        span: Span { start, end },
    })
}

pub(crate) fn lex(src: &str) -> Res<Vec<Token>> {
    const SYMS: [&str; 15] = [
        "<=", ">=", "<>", "!=", "(", ")", ",", "*", "+", "-", "/", "=", "<", ">", ";",
    ];
    let b = src.as_bytes();
    let (mut i, mut out) = (0, vec![]);
    while i < b.len() {
        let start = i;
        let tk = if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        } else if b[i].is_ascii_digit() {
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            match src[start..i].parse() {
                Ok(n) => Tk::Int(n),
                Err(_) => return parse_err("integer literal out of range", start, i),
            }
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            Tk::Ident(src[start..i].to_ascii_lowercase())
        } else if b[i] == b'\'' {
            i += 1;
            let mut s = String::new();
            loop {
                let Some(ch) = src[i..].chars().next() else {
                    return parse_err("unterminated string literal", start, src.len());
                };
                i += ch.len_utf8();
                if ch != '\'' {
                    s.push(ch);
                } else if b.get(i) == Some(&b'\'') {
                    s.push('\''); // '' is an escaped quote
                    i += 1;
                } else {
                    break;
                }
            }
            Tk::Str(s)
        } else if let Some(sym) = SYMS.iter().find(|s| src[i..].starts_with(**s)) {
            i += sym.len();
            Tk::Sym(if *sym == "!=" { "<>" } else { sym })
        } else {
            let ch = src[i..].chars().next().map_or(1, char::len_utf8);
            return parse_err("unexpected character", start, start + ch);
        };
        out.push(Token {
            tk,
            span: Span { start, end: i },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tk> {
        lex(src).unwrap().into_iter().map(|t| t.tk).collect()
    }

    #[test]
    fn keywords_fold_case_strings_unescape_and_bang_equals_is_not_equal() {
        assert_eq!(
            kinds("SeLeCt 'it''s' != 42"),
            vec![
                Tk::Ident("select".into()),
                Tk::Str("it's".into()),
                Tk::Sym("<>"),
                Tk::Int(42),
            ]
        );
    }

    #[test]
    fn every_token_carries_its_byte_span() {
        let toks = lex("a <= 10").unwrap();
        let spans: Vec<(usize, usize)> = toks.iter().map(|t| (t.span.start, t.span.end)).collect();
        assert_eq!(spans, vec![(0, 1), (2, 4), (5, 7)]);
    }

    #[test]
    fn bad_input_is_an_error_with_a_span_not_a_panic() {
        let span = |src: &str| match lex(src) {
            Err(SqlError::Parse { span, .. }) => (span.start, span.end),
            other => panic!("{other:?}"),
        };
        assert_eq!(span("x = 99999999999999999999"), (4, 24), "out of range");
        assert_eq!(span("'open"), (0, 5), "unterminated");
        assert_eq!(span("a é"), (2, 4), "a whole UTF-8 character");
    }
}
