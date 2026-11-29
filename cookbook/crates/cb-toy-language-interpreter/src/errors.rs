//! Where things go wrong: source spans, compile-time diagnostics (errors and warnings with line:col and a caret)
//! and the run-time error both back ends return, with its stack trace.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum At {
    Nowhere,
    Token,
    End,
}

/// A compile-time error or warning, with the span of source it is about.
#[derive(Clone, Debug)]
pub struct Diag {
    pub(crate) span: Span,
    pub(crate) at: At,
    pub(crate) msg: String,
    pub(crate) warn: bool,
}

fn line_col(src: &str, pos: usize) -> (usize, usize) {
    let before = &src[..pos.min(src.len())];
    let line = before.matches('\n').count() + 1;
    let col = before
        .rfind('\n')
        .map_or(before, |i| &before[i + 1..])
        .chars()
        .count()
        + 1;
    (line, col)
}

impl Diag {
    pub(crate) fn error(span: Span, at: At, msg: &str) -> Diag {
        Diag {
            span,
            at,
            msg: msg.to_string(),
            warn: false,
        }
    }
    /// One-line form used by the tests, e.g. `[line 2:7] Error at ';': Expect expression.`
    pub fn short(&self, src: &str) -> String {
        let (line, col) = line_col(src, self.span.start);
        let kind = if self.warn { "Warning" } else { "Error" };
        let at = match self.at {
            At::Nowhere => String::new(),
            At::End => " at end".to_string(),
            At::Token => format!(" at '{}'", &src[self.span.start..self.span.end]),
        };
        format!("[line {line}:{col}] {kind}{at}: {}", self.msg)
    }
    /// Compiler-style rendering: the summary, the source line and a caret line under the span.
    pub fn render(&self, src: &str) -> String {
        let (line, col) = line_col(src, self.span.start);
        let text = src.lines().nth(line - 1).unwrap_or("");
        let width = src[self.span.start..self.span.end.min(src.len())]
            .chars()
            .count()
            .clamp(1, 40);
        format!(
            "{}\n{line:>4} | {text}\n     | {}{}",
            self.short(src),
            " ".repeat(col - 1),
            "^".repeat(width)
        )
    }
}

/// A runtime error with its stack trace, innermost frame first.
pub(crate) struct RtErr {
    pub(crate) msg: String,
    pub(crate) trace: Vec<String>,
}
impl RtErr {
    pub(crate) fn text(&self) -> String {
        format!("{}\n{}", self.msg, self.trace.join("\n"))
    }
}
/// What evaluating or running returns in both back ends.
pub(crate) type Ev<X> = Result<X, RtErr>;

pub(crate) fn fuel_msg(fuel: u64) -> String {
    format!("Fuel exhausted: step limit ({fuel}) exceeded.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_characters_not_bytes() {
        assert_eq!(line_col("ab\ncé x", 0), (1, 1));
        // 'é' is two bytes: the 'x' after it is at byte 7 but column 4
        assert_eq!(line_col("ab\ncé x", 7), (2, 4));
    }

    #[test]
    fn a_caret_line_underlines_the_span() {
        let src = "var x = 1;\nprint(x +);";
        let span = Span {
            start: 20,
            end: 21,
            line: 2,
        };
        let d = Diag::error(span, At::Token, "Expect expression.");
        assert_eq!(
            d.render(src),
            "[line 2:10] Error at ')': Expect expression.\n   2 | print(x +);\n     |          ^"
        );
    }
}
