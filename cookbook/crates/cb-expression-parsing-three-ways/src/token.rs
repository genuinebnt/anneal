//! Tokens and spans. A span is a pair of byte offsets into the source; every token and every diagnostic has one.

// ---------- tokens, spans, diagnostics ----------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum K {
    Num(i64),
    Id(String),
    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    Percent,
    Bang,
    AndAnd,
    OrOr,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Quest,
    Colon,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Dot,
    Semi,
    Eof,
}

impl K {
    /// Human wording used inside "unexpected ..." messages.
    pub(crate) fn text(&self) -> String {
        let sym = match self {
            K::Num(n) => return format!("number `{n}`"),
            K::Id(s) => return format!("identifier `{s}`"),
            K::Eof => return "end of input".into(),
            K::Plus => "+",
            K::Minus => "-",
            K::Star => "*",
            K::StarStar => "**",
            K::Slash => "/",
            K::Percent => "%",
            K::Bang => "!",
            K::AndAnd => "&&",
            K::OrOr => "||",
            K::EqEq => "==",
            K::Ne => "!=",
            K::Lt => "<",
            K::Le => "<=",
            K::Gt => ">",
            K::Ge => ">=",
            K::Quest => "?",
            K::Colon => ":",
            K::LParen => "(",
            K::RParen => ")",
            K::LBracket => "[",
            K::RBracket => "]",
            K::Comma => ",",
            K::Dot => ".",
            K::Semi => ";",
        };
        format!("`{sym}`")
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub(crate) kind: K,
    pub(crate) span: Span,
}
