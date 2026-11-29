//! The lexer all four parsers share: source text to tokens. A bad character or a number that does not fit in `i64` is a
//! diagnostic, and lexing goes on, so the parser still sees the rest.

use crate::diag::Diag;
use crate::token::{K, Span, Token};

// ---------- lexer (shared by all four parsers) ----------
fn punct(b: &[u8], i: usize) -> Option<(K, usize)> {
    let next = b.get(i + 1).copied();
    Some(match (b[i], next) {
        (b'*', Some(b'*')) => (K::StarStar, 2),
        (b'&', Some(b'&')) => (K::AndAnd, 2),
        (b'|', Some(b'|')) => (K::OrOr, 2),
        (b'=', Some(b'=')) => (K::EqEq, 2),
        (b'!', Some(b'=')) => (K::Ne, 2),
        (b'<', Some(b'=')) => (K::Le, 2),
        (b'>', Some(b'=')) => (K::Ge, 2),
        (b'+', _) => (K::Plus, 1),
        (b'-', _) => (K::Minus, 1),
        (b'*', _) => (K::Star, 1),
        (b'/', _) => (K::Slash, 1),
        (b'%', _) => (K::Percent, 1),
        (b'!', _) => (K::Bang, 1),
        (b'<', _) => (K::Lt, 1),
        (b'>', _) => (K::Gt, 1),
        (b'?', _) => (K::Quest, 1),
        (b':', _) => (K::Colon, 1),
        (b'(', _) => (K::LParen, 1),
        (b')', _) => (K::RParen, 1),
        (b'[', _) => (K::LBracket, 1),
        (b']', _) => (K::RBracket, 1),
        (b',', _) => (K::Comma, 1),
        (b'.', _) => (K::Dot, 1),
        (b';', _) => (K::Semi, 1),
        _ => return None,
    })
}

/// Never fails: bad characters become diagnostics and are skipped, so the parser still sees the rest.
pub(crate) fn lex(src: &str) -> (Vec<Token>, Vec<Diag>) {
    let b = src.as_bytes();
    let (mut toks, mut diags, mut i) = (vec![], vec![], 0);
    while i < b.len() {
        let start = i;
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let span = Span { start, end: i };
            match src[start..i].parse::<i64>() {
                Ok(n) => toks.push(Token {
                    kind: K::Num(n),
                    span,
                }),
                Err(_) => diags.push(Diag {
                    span,
                    message: "integer literal too large for i64".into(),
                    expected: vec![],
                }),
            }
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            toks.push(Token {
                kind: K::Id(src[start..i].to_string()),
                span: Span { start, end: i },
            });
        } else if let Some((kind, n)) = punct(b, i) {
            i += n;
            toks.push(Token {
                kind,
                span: Span { start, end: i },
            });
        } else {
            // `i` is always on a char boundary here, so decode the whole (possibly multi-byte) char.
            let ch = src[i..].chars().next().unwrap_or('?');
            i += ch.len_utf8();
            let hint = match ch {
                '&' | '|' => format!(" (did you mean `{ch}{ch}`?)"),
                '=' => " (did you mean `==`?)".to_string(),
                _ => String::new(),
            };
            diags.push(Diag {
                span: Span { start, end: i },
                message: format!("unexpected character `{ch}`{hint}"),
                expected: vec![],
            });
        }
    }
    toks.push(Token {
        kind: K::Eof,
        span: Span {
            start: b.len(),
            end: b.len(),
        },
    });
    (toks, diags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_char_operators_are_one_token_with_a_byte_span() {
        let (toks, diags) = lex("a<=b");
        assert!(diags.is_empty());
        let kinds: Vec<&K> = toks.iter().map(|t| &t.kind).collect();
        assert_eq!(
            kinds,
            [&K::Id("a".into()), &K::Le, &K::Id("b".into()), &K::Eof]
        );
        assert_eq!(toks[1].span, Span { start: 1, end: 3 });
    }

    #[test]
    fn a_bad_character_is_a_diagnostic_and_lexing_goes_on() {
        let (toks, diags) = lex("1 $ 99999999999999999999 + 2");
        let messages: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "unexpected character `$`",
                "integer literal too large for i64"
            ]
        );
        // the tokens after both errors are still there
        assert_eq!(toks[toks.len() - 2].kind, K::Num(2));
    }
}
