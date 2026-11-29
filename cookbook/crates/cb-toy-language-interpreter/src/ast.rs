//! The syntax tree both back ends run. The resolver fills in each variable's scope depth; nothing else changes it.

use std::cell::Cell;
use std::rc::Rc;

use crate::errors::Span;

/// A variable reference. `depth` is filled in by the resolver: `Some(n)` = n scopes up, `None` = global.
#[derive(Debug)]
pub(crate) struct Name {
    pub(crate) name: Rc<str>,
    pub(crate) span: Span,
    pub(crate) depth: Cell<Option<usize>>,
}
impl Name {
    pub(crate) fn new(name: Rc<str>, span: Span) -> Name {
        Name {
            name,
            span,
            depth: Cell::new(None),
        }
    }
    pub(crate) fn synthetic(name: &str, span: Span) -> Name {
        Name::new(Rc::from(name), span)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnOp {
    Neg,
    Not,
}

#[derive(Debug)]
pub(crate) enum Expr {
    Nil,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    Var(Name),
    Assign(Name, Box<Expr>),
    Unary(UnOp, Box<Expr>, Span),
    Binary(Box<Expr>, BinOp, Box<Expr>, Span),
    Logical(Box<Expr>, bool, Box<Expr>), // bool = is_and
    Call(Box<Expr>, Vec<Expr>, Span),    // span of the closing paren (its line is what traces show)
    Get(Box<Expr>, Rc<str>, Span),
    Set(Box<Expr>, Rc<str>, Box<Expr>, Span),
    This(Name),
    Super(Name, Rc<str>, Span),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FnKind {
    None,
    Function,
    Method,
    Initializer,
}

#[derive(Debug)]
pub(crate) struct FunDecl {
    pub(crate) name: Name,
    pub(crate) params: Vec<Name>,
    pub(crate) body: Vec<Stmt>,
    pub(crate) kind: FnKind,
}
#[derive(Debug)]
pub(crate) struct ClassDecl {
    pub(crate) name: Name,
    pub(crate) superclass: Option<Name>,
    pub(crate) methods: Vec<Rc<FunDecl>>,
}

#[derive(Debug)]
pub(crate) enum Stmt {
    Expr(Expr),
    Var(Name, Option<Expr>),
    Block(Vec<Stmt>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    While(Expr, Box<Stmt>, Option<Expr>), // optional increment: what `for` desugars into
    Break(Span),
    Continue(Span),
    Return(Span, Option<Expr>),
    Fun(Rc<FunDecl>),
    Class(ClassDecl),
}
