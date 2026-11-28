//! The parser: recursive descent for statements, Pratt (binding powers) for binary operators.
//!
//! PANIC-MODE recovery: on an error we record it, skip to the next statement boundary (`;` or a statement keyword)
//! and go on, so one run reports many syntax errors. `for` is desugared to `while` here (+ an increment slot so
//! `continue` still runs it), and nesting deeper than [`MAX_NESTING`](crate::MAX_NESTING) is an error, which bounds
//! every later recursive walk of the tree.

use std::rc::Rc;

use crate::MAX_NESTING;
use crate::ast::{BinOp, ClassDecl, Expr, FnKind, FunDecl, Name, Stmt, UnOp};
use crate::errors::{At, Diag};
use crate::lexer::{T, Token};

pub(crate) struct Parser {
    toks: Vec<Token>,
    cur: usize,
    pub(crate) diags: Vec<Diag>,
    depth: usize,
}
/// `Err(())` means "the error is already recorded in `diags`; unwind to the nearest declaration and synchronise".
type PR<X> = Result<X, ()>;

/// Binary operator table: (binding power, kind). Higher binds tighter; all are left associative.
enum Infix {
    Or,
    And,
    Bin(BinOp),
}
fn infix(t: &T) -> Option<(u8, Infix)> {
    Some(match t {
        T::Or => (1, Infix::Or),
        T::And => (2, Infix::And),
        T::EqEq => (3, Infix::Bin(BinOp::Eq)),
        T::BangEq => (3, Infix::Bin(BinOp::Ne)),
        T::Lt => (4, Infix::Bin(BinOp::Lt)),
        T::Le => (4, Infix::Bin(BinOp::Le)),
        T::Gt => (4, Infix::Bin(BinOp::Gt)),
        T::Ge => (4, Infix::Bin(BinOp::Ge)),
        T::Plus => (5, Infix::Bin(BinOp::Add)),
        T::Minus => (5, Infix::Bin(BinOp::Sub)),
        T::Star => (6, Infix::Bin(BinOp::Mul)),
        T::Slash => (6, Infix::Bin(BinOp::Div)),
        T::Percent => (6, Infix::Bin(BinOp::Rem)),
        _ => return None,
    })
}

impl Parser {
    pub(crate) fn new(toks: Vec<Token>) -> Parser {
        Parser {
            toks,
            cur: 0,
            diags: vec![],
            depth: 0,
        }
    }
    fn peek(&self) -> &Token {
        &self.toks[self.cur]
    }
    fn prev(&self) -> &Token {
        &self.toks[self.cur.saturating_sub(1)]
    }
    fn at_end(&self) -> bool {
        self.peek().t == T::Eof
    }
    fn advance(&mut self) -> Token {
        let t = self.toks[self.cur].clone();
        if t.t != T::Eof {
            self.cur += 1;
        }
        t
    }
    fn is(&self, t: &T) -> bool {
        &self.peek().t == t
    }
    fn eat(&mut self, t: &T) -> bool {
        let hit = self.is(t) && !self.at_end();
        if hit {
            self.cur += 1;
        }
        hit
    }
    fn diag_at(&mut self, tok: &Token, msg: &str) {
        let at = if tok.t == T::Eof { At::End } else { At::Token };
        self.diags.push(Diag::error(tok.span, at, msg));
    }
    fn fail<X>(&mut self, msg: &str) -> PR<X> {
        let t = self.peek().clone();
        self.diag_at(&t, msg);
        Err(())
    }
    fn consume(&mut self, t: &T, msg: &str) -> PR<Token> {
        if self.is(t) {
            Ok(self.advance())
        } else {
            self.fail(msg)
        }
    }
    fn ident(&mut self, msg: &str) -> PR<Name> {
        if let T::Ident(s) = &self.peek().t {
            let n = Name::new(s.clone(), self.peek().span);
            self.cur += 1;
            Ok(n)
        } else {
            self.fail(msg)
        }
    }

    /// Panic-mode recovery: discard tokens until a likely statement boundary.
    fn sync(&mut self) {
        self.advance();
        while !self.at_end() {
            if self.prev().t == T::Semi {
                return;
            }
            if matches!(
                self.peek().t,
                T::Class | T::Fun | T::Var | T::For | T::If | T::While | T::Return
            ) {
                return;
            }
            self.advance();
        }
    }

    /// One level deeper in the tree. Callers restore `depth` when they leave; `declaration` restores it after an error.
    fn deeper(&mut self) -> PR<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.fail("Too deeply nested.");
        }
        Ok(())
    }

    pub(crate) fn program(&mut self) -> Vec<Stmt> {
        let mut out = vec![];
        while !self.at_end() {
            out.extend(self.declaration());
        }
        out
    }
    fn declaration(&mut self) -> Option<Stmt> {
        let depth = self.depth;
        let r = if self.eat(&T::Class) {
            self.class_decl()
        } else if self.eat(&T::Fun) {
            self.function(false).map(|f| Stmt::Fun(Rc::new(f)))
        } else if self.eat(&T::Var) {
            self.var_decl()
        } else {
            self.statement()
        };
        match r {
            Ok(s) => Some(s),
            Err(()) => {
                self.depth = depth;
                self.sync();
                None
            }
        }
    }
    fn var_decl(&mut self) -> PR<Stmt> {
        let name = self.ident("Expect variable name.")?;
        let init = if self.eat(&T::Eq) {
            Some(self.expression()?)
        } else {
            None
        };
        self.consume(&T::Semi, "Expect ';' after variable declaration.")?;
        Ok(Stmt::Var(name, init))
    }
    fn function(&mut self, is_method: bool) -> PR<FunDecl> {
        let what = if is_method { "method" } else { "function" };
        let name = self.ident(&format!("Expect {what} name."))?;
        self.consume(&T::LParen, &format!("Expect '(' after {what} name."))?;
        let mut params = vec![];
        if !self.is(&T::RParen) {
            loop {
                if params.len() >= 255 {
                    let t = self.peek().clone();
                    self.diag_at(&t, "Can't have more than 255 parameters.");
                }
                params.push(self.ident("Expect parameter name.")?);
                if !self.eat(&T::Comma) {
                    break;
                }
            }
        }
        self.consume(&T::RParen, "Expect ')' after parameters.")?;
        self.consume(&T::LBrace, &format!("Expect '{{' before {what} body."))?;
        let body = self.block()?;
        let kind = match (is_method, &*name.name) {
            (false, _) => FnKind::Function,
            (true, "init") => FnKind::Initializer,
            (true, _) => FnKind::Method,
        };
        Ok(FunDecl {
            name,
            params,
            body,
            kind,
        })
    }
    fn class_decl(&mut self) -> PR<Stmt> {
        let name = self.ident("Expect class name.")?;
        let superclass = if self.eat(&T::Lt) {
            Some(self.ident("Expect superclass name.")?)
        } else {
            None
        };
        self.consume(&T::LBrace, "Expect '{' before class body.")?;
        let mut methods = vec![];
        while !self.is(&T::RBrace) && !self.at_end() {
            methods.push(Rc::new(self.function(true)?));
        }
        self.consume(&T::RBrace, "Expect '}' after class body.")?;
        Ok(Stmt::Class(ClassDecl {
            name,
            superclass,
            methods,
        }))
    }
    fn block(&mut self) -> PR<Vec<Stmt>> {
        self.deeper()?;
        let mut out = vec![];
        while !self.is(&T::RBrace) && !self.at_end() {
            out.extend(self.declaration());
        }
        self.consume(&T::RBrace, "Expect '}' after block.")?;
        self.depth -= 1;
        Ok(out)
    }
    fn statement(&mut self) -> PR<Stmt> {
        self.deeper()?;
        let s = self.plain_statement()?;
        self.depth -= 1;
        Ok(s)
    }
    fn plain_statement(&mut self) -> PR<Stmt> {
        if self.eat(&T::If) {
            return self.if_stmt();
        }
        if self.eat(&T::While) {
            self.consume(&T::LParen, "Expect '(' after 'while'.")?;
            let cond = self.expression()?;
            self.consume(&T::RParen, "Expect ')' after condition.")?;
            return Ok(Stmt::While(cond, Box::new(self.statement()?), None));
        }
        if self.eat(&T::For) {
            return self.for_stmt();
        }
        if self.eat(&T::LBrace) {
            return Ok(Stmt::Block(self.block()?));
        }
        if self.eat(&T::Return) {
            let kw = self.prev().span;
            let value = if self.is(&T::Semi) {
                None
            } else {
                Some(self.expression()?)
            };
            self.consume(&T::Semi, "Expect ';' after return value.")?;
            return Ok(Stmt::Return(kw, value));
        }
        if self.eat(&T::Break) {
            let kw = self.prev().span;
            self.consume(&T::Semi, "Expect ';' after 'break'.")?;
            return Ok(Stmt::Break(kw));
        }
        if self.eat(&T::Continue) {
            let kw = self.prev().span;
            self.consume(&T::Semi, "Expect ';' after 'continue'.")?;
            return Ok(Stmt::Continue(kw));
        }
        let e = self.expression()?;
        self.consume(&T::Semi, "Expect ';' after expression.")?;
        Ok(Stmt::Expr(e))
    }
    fn if_stmt(&mut self) -> PR<Stmt> {
        self.consume(&T::LParen, "Expect '(' after 'if'.")?;
        let cond = self.expression()?;
        self.consume(&T::RParen, "Expect ')' after if condition.")?;
        let then = Box::new(self.statement()?);
        let other = if self.eat(&T::Else) {
            Some(Box::new(self.statement()?))
        } else {
            None
        };
        Ok(Stmt::If(cond, then, other))
    }
    /// `for (init; cond; incr) body`  ==>  `{ init; while (cond) body  [incr runs after each iteration] }`
    fn for_stmt(&mut self) -> PR<Stmt> {
        self.consume(&T::LParen, "Expect '(' after 'for'.")?;
        let init = if self.eat(&T::Semi) {
            None
        } else if self.eat(&T::Var) {
            Some(self.var_decl()?)
        } else {
            let e = self.expression()?;
            self.consume(&T::Semi, "Expect ';' after loop initializer.")?;
            Some(Stmt::Expr(e))
        };
        let cond = if self.is(&T::Semi) {
            Expr::Bool(true)
        } else {
            self.expression()?
        };
        self.consume(&T::Semi, "Expect ';' after loop condition.")?;
        let incr = if self.is(&T::RParen) {
            None
        } else {
            Some(self.expression()?)
        };
        self.consume(&T::RParen, "Expect ')' after for clauses.")?;
        let body = self.statement()?;
        let looped = Stmt::While(cond, Box::new(body), incr);
        Ok(match init {
            Some(i) => Stmt::Block(vec![i, looped]),
            None => looped,
        })
    }

    // ----- expressions -----
    fn expression(&mut self) -> PR<Expr> {
        self.deeper()?;
        let e = self.assignment()?;
        self.depth -= 1;
        Ok(e)
    }
    fn assignment(&mut self) -> PR<Expr> {
        let lhs = self.pratt(1)?;
        if self.is(&T::Eq) {
            let eq = self.advance();
            let value = self.expression()?; // assignment is right associative
            return Ok(match lhs {
                Expr::Var(n) => Expr::Assign(n, Box::new(value)),
                Expr::Get(o, name, sp) => Expr::Set(o, name, Box::new(value), sp),
                other => {
                    self.diag_at(&eq, "Invalid assignment target.");
                    other
                }
            });
        }
        Ok(lhs)
    }
    /// Pratt loop: parse a prefix item, then keep folding in operators whose binding power is >= `min`.
    fn pratt(&mut self, min: u8) -> PR<Expr> {
        let depth = self.depth;
        let mut left = self.unary()?;
        while let Some((bp, kind)) = infix(&self.peek().t) {
            if bp < min {
                break;
            }
            self.deeper()?; // a long chain is a deep, left-leaning tree
            let op_span = self.advance().span;
            let right = self.pratt(bp + 1)?; // +1 => left associative
            left = match kind {
                Infix::Or => Expr::Logical(Box::new(left), false, Box::new(right)),
                Infix::And => Expr::Logical(Box::new(left), true, Box::new(right)),
                Infix::Bin(op) => Expr::Binary(Box::new(left), op, Box::new(right), op_span),
            };
        }
        self.depth = depth;
        Ok(left)
    }
    fn unary(&mut self) -> PR<Expr> {
        let op = match self.peek().t {
            T::Minus => UnOp::Neg,
            T::Bang => UnOp::Not,
            _ => return self.call(),
        };
        self.deeper()?;
        let span = self.advance().span;
        let operand = self.unary()?;
        self.depth -= 1;
        Ok(Expr::Unary(op, Box::new(operand), span))
    }
    fn call(&mut self) -> PR<Expr> {
        let depth = self.depth;
        let mut e = self.primary()?;
        loop {
            if self.is(&T::LParen) || self.is(&T::Dot) {
                self.deeper()?;
            }
            if self.eat(&T::LParen) {
                let mut args = vec![];
                if !self.is(&T::RParen) {
                    loop {
                        if args.len() >= 255 {
                            let t = self.peek().clone();
                            self.diag_at(&t, "Can't have more than 255 arguments.");
                        }
                        args.push(self.expression()?);
                        if !self.eat(&T::Comma) {
                            break;
                        }
                    }
                }
                let paren = self.consume(&T::RParen, "Expect ')' after arguments.")?;
                e = Expr::Call(Box::new(e), args, paren.span);
            } else if self.eat(&T::Dot) {
                let n = self.ident("Expect property name after '.'.")?;
                e = Expr::Get(Box::new(e), n.name, n.span);
            } else {
                self.depth = depth;
                return Ok(e);
            }
        }
    }
    fn primary(&mut self) -> PR<Expr> {
        let tok = self.peek().clone();
        let e = match &tok.t {
            T::False => Expr::Bool(false),
            T::True => Expr::Bool(true),
            T::Nil => Expr::Nil,
            T::Num(n) => Expr::Num(*n),
            T::Str(s) => Expr::Str(s.clone()),
            T::This => Expr::This(Name::synthetic("this", tok.span)),
            T::Ident(s) => Expr::Var(Name::new(s.clone(), tok.span)),
            T::Super => {
                self.cur += 1;
                self.consume(&T::Dot, "Expect '.' after 'super'.")?;
                let m = self.ident("Expect superclass method name.")?;
                return Ok(Expr::Super(
                    Name::synthetic("super", tok.span),
                    m.name,
                    m.span,
                ));
            }
            T::LParen => {
                self.cur += 1;
                let e = self.expression()?;
                self.consume(&T::RParen, "Expect ')' after expression.")?;
                return Ok(e);
            }
            _ => return self.fail("Expect expression."),
        };
        self.cur += 1;
        Ok(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::scan;

    fn parse(src: &str) -> (Vec<Stmt>, Vec<Diag>) {
        let mut p = Parser::new(scan(src).0);
        let prog = p.program();
        (prog, p.diags)
    }

    #[test]
    fn for_is_desugared_into_while_with_an_increment() {
        let (prog, diags) = parse("for (var i = 0; i < 3; i = i + 1) print(i);");
        assert!(diags.is_empty());
        let [Stmt::Block(inner)] = &prog[..] else {
            panic!("a block that holds the initialiser: {prog:?}")
        };
        assert!(
            matches!(&inner[..], [Stmt::Var(..), Stmt::While(_, _, Some(_))]),
            "{inner:?}"
        );
    }

    #[test]
    fn panic_mode_recovery_reports_every_bad_statement() {
        let (prog, diags) = parse("var = 1;\nprint(;\nprint(2);");
        assert_eq!(diags.len(), 2);
        assert_eq!(prog.len(), 1, "the good statement is kept");
    }
}
