//! Values, types and errors. `Value`'s variant order is NULL < BOOL < INT < TEXT, so the derived `Ord` sorts NULLs
//! first for free. Errors are values (`SqlError`), and a parse error renders compiler-style with a caret line.

use std::fmt;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// Variant order matters: the derived `Ord` makes NULL < BOOL < INT < TEXT, which gives "NULLs first" for free.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ty {
    Int,
    Text,
    Bool,
}

impl Value {
    pub(crate) fn ty(&self) -> Option<Ty> {
        match self {
            Value::Null => None,
            Value::Bool(_) => Some(Ty::Bool),
            Value::Int(_) => Some(Ty::Int),
            Value::Text(_) => Some(Ty::Text),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Null => write!(f, "NULL"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Text(s) => write!(f, "{s}"),
        }
    }
}

#[derive(Debug, Error, PartialEq)]
pub enum SqlError {
    #[error("syntax error: {msg}")]
    Parse { msg: String, span: Span },
    #[error("type error: {0}")]
    Type(String),
    #[error("catalog error: {0}")]
    Catalog(String),
    #[error("runtime error: {0}")]
    Runtime(String),
}
pub(crate) type Res<T> = Result<T, SqlError>;
pub type Row = Vec<Value>;

pub(crate) fn type_err<T>(msg: impl Into<String>) -> Res<T> {
    Err(SqlError::Type(msg.into()))
}
pub(crate) fn overflow() -> SqlError {
    SqlError::Runtime("integer overflow".into())
}

/// Compiler-style rendering: message, location, the source line and a caret underline.
pub fn render_error(src: &str, err: &SqlError) -> String {
    let SqlError::Parse { msg, span } = err else {
        return format!("error: {err}");
    };
    let start = span.start.min(src.len());
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[start..].find('\n').map_or(src.len(), |i| start + i);
    let line_no = src[..start].matches('\n').count() + 1;
    let col = src[line_start..start].chars().count();
    let width = src[start..span.end.min(line_end).max(start)]
        .chars()
        .count()
        .max(1);
    let gutter = " ".repeat(line_no.to_string().len());
    format!(
        "error: {msg}\n{gutter}--> line {line_no}, col {}\n{gutter} |\n{line_no} | {}\n{gutter} | {}{}",
        col + 1,
        &src[line_start..line_end],
        " ".repeat(col),
        "^".repeat(width)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nulls_sort_before_every_other_value() {
        let mut v = [
            Value::Text("a".into()),
            Value::Int(-5),
            Value::Null,
            Value::Bool(true),
        ];
        v.sort();
        assert_eq!(v[0], Value::Null);
        assert_eq!(v[1], Value::Bool(true));
        assert_eq!(v[2], Value::Int(-5));
    }

    #[test]
    fn a_parse_error_on_a_later_line_points_at_that_line() {
        let src = "SELECT a\nFROM t WHERE ?";
        let err = SqlError::Parse {
            msg: "unexpected character".into(),
            span: Span { start: 22, end: 23 },
        };
        let shown = render_error(src, &err);
        assert!(shown.contains("--> line 2, col 14"), "{shown}");
        assert!(
            shown.ends_with("2 | FROM t WHERE ?\n  |              ^"),
            "{shown}"
        );
        assert_eq!(
            render_error(src, &SqlError::Type("x".into())),
            "error: type error: x"
        );
    }
}
