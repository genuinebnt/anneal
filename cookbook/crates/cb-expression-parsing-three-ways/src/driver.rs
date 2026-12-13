//! The drivers. `parse_one` parses one expression to the end of input. `parse_program` parses `;`-separated
//! statements with panic-mode recovery: after a bad statement it skips to the next `;` and goes on.

use crate::ast::Expr;
use crate::diag::{Diag, TRAILING_EXPECTED, unexpected};
use crate::lexer::lex;
use crate::parser::{Method, R};
use crate::token::{K, Token};

pub(crate) fn parse_tokens(toks: &[Token], m: Method) -> R {
    let (e, p) = m(toks, 0)?;
    match toks[p].kind {
        K::Eof => Ok(e),
        _ => Err(unexpected(&toks[p], &["operator", "end of input"])),
    }
}
pub(crate) fn parse_one(src: &str, m: Method) -> R {
    let (toks, lex_diags) = lex(src);
    match lex_diags.into_iter().next() {
        Some(d) => Err(d),
        None => parse_tokens(&toks, m),
    }
}

/// Panic-mode recovery: after a bad statement skip to the next `;` and resume, so we can report many errors at once.
fn sync(toks: &[Token], mut pos: usize) -> usize {
    while !matches!(toks[pos].kind, K::Semi | K::Eof) {
        pos += 1; // stray `)` / `]` are skipped here too
    }
    if toks[pos].kind == K::Semi {
        pos + 1
    } else {
        pos
    }
}
pub(crate) fn parse_program(src: &str, m: Method) -> (Vec<Expr>, Vec<Diag>) {
    let (toks, lex_diags) = lex(src);
    let mut diags = lex_diags.clone();
    let (mut pos, mut out) = (0, vec![]);
    while toks[pos].kind != K::Eof {
        let result = m(&toks, pos).and_then(|(e, p)| match toks[p].kind {
            K::Semi | K::Eof => Ok((e, p)),
            _ => Err(unexpected(&toks[p], TRAILING_EXPECTED)),
        });
        let stmt_end = match result {
            Ok((e, p)) => {
                out.push(e);
                p
            }
            Err(d) => {
                let end = sync(&toks, pos);
                // A lexer error inside this statement already explained the damage: drop the cascading parse error.
                let lo = if pos == 0 { 0 } else { toks[pos - 1].span.end };
                let hi = toks[end.min(toks.len() - 1)].span.start;
                if !lex_diags
                    .iter()
                    .any(|l| l.span.start >= lo && l.span.start < hi.max(lo + 1))
                {
                    diags.push(d);
                }
                end
            }
        };
        pos = if toks[stmt_end].kind == K::Semi {
            stmt_end + 1
        } else {
            stmt_end
        };
    }
    diags.sort_by_key(|d| d.span.start);
    (out, diags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::full;
    use crate::parser::METHODS;

    #[test]
    fn recovery_reports_each_bad_statement_and_keeps_the_good_ones() {
        for (name, m) in METHODS {
            let (good, diags) = parse_program("1 + ;\n2 * 3;\n) 4;\n5", m);
            let shown: Vec<String> = good.iter().map(full).collect();
            assert_eq!(shown, ["(2 * 3)", "5"], "{name}");
            assert_eq!(diags.len(), 2, "{name}");
            assert!(diags[0].span.start < diags[1].span.start, "{name}: sorted");
        }
    }

    #[test]
    fn a_single_expression_must_end_at_end_of_input() {
        let d = parse_one("1 2", METHODS[0].1).unwrap_err();
        assert_eq!((d.span.start, d.span.end), (2, 3));
        assert!(d.message.contains("number `2`"));
    }
}
