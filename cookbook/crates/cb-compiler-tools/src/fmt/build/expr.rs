//! Expressions. A chain of operators of one precedence is one group: when it does not fit,
//! it breaks before each operator, one operand per line. Parentheses in the source are kept.
//! Argument and element lists work the same way: one line when they fit, else one element per
//! line with a trailing comma.

use super::strings::{path_str, ty_str};
use super::{Builder, delimited, with_comma};
use crate::analysis::source::Span;
use crate::analysis::syntax::ast::*;
use crate::fmt::INDENT;
use crate::fmt::doc::*;

/// Operator precedence classes (matching the parser's binding powers).
fn prec(op: BinOp) -> u8 {
    match op {
        BinOp::Or => 2,
        BinOp::And => 4,
        BinOp::Add | BinOp::Sub => 8,
        BinOp::Mul | BinOp::Div | BinOp::Rem => 10,
        _ => 6,
    }
}

/// Expressions that can break internally, so `let x = <expr>` keeps them on the `=` line.
pub(super) fn hugs(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Call { .. }
            | ExprKind::MethodCall { .. }
            | ExprKind::Struct { .. }
            | ExprKind::Array(_)
            | ExprKind::Tuple(_)
            | ExprKind::Block(_)
            | ExprKind::If { .. }
            | ExprKind::Match { .. }
            | ExprKind::Loop(_)
            | ExprKind::While { .. }
            | ExprKind::Paren(_)
    )
}

impl Builder<'_> {
    pub(super) fn expr(&mut self, e: &Expr) -> Doc {
        match &e.kind {
            ExprKind::Lit(Lit::Unit) => text("()"),
            ExprKind::Lit(_) => text(e.span.slice(self.src)),
            ExprKind::Path(p) => text(path_str(p)),
            ExprKind::Unary(op, a) => {
                let d = self.expr(a);
                concat(vec![text(if *op == UnOp::Neg { "-" } else { "!" }), d])
            }
            ExprKind::Binary(op, ..) => self.binary(e, prec(*op)),
            ExprKind::Assign { op, target, value } => {
                let t = self.expr(target);
                let v = self.expr(value);
                let sym = op
                    .map(|o| format!("{}=", o.symbol()))
                    .unwrap_or_else(|| "=".into());
                concat(vec![t, text(format!(" {sym}")), self.after_eq(value, v)])
            }
            ExprKind::Call { callee, args } => {
                let c = self.expr(callee);
                concat(vec![c, self.args(args, e.span, "(", ")")])
            }
            ExprKind::MethodCall { recv, method, args } => {
                let r = self.expr(recv);
                concat(vec![
                    r,
                    text(format!(".{}", method.name)),
                    self.args(args, e.span, "(", ")"),
                ])
            }
            ExprKind::Field(a, name) => {
                let d = self.expr(a);
                concat(vec![d, text(format!(".{}", name.name))])
            }
            ExprKind::TupleField(a, _, sp) => {
                let d = self.expr(a);
                concat(vec![d, text(format!(".{}", sp.slice(self.src)))])
            }
            ExprKind::Index(a, i) => {
                let (a, i) = (self.expr(a), self.expr(i));
                concat(vec![a, text("["), i, text("]")])
            }
            ExprKind::Struct { path, fields } => {
                let close = (e.span.end as usize).saturating_sub(1);
                let (mut docs, last) = self.each(
                    fields,
                    |f| f.span,
                    close,
                    false,
                    &Self::no_force,
                    |b, f, last| {
                        let v = b.expr(&f.value);
                        with_comma(
                            concat(vec![text(format!("{}: ", f.name.name)), v]),
                            last,
                            false,
                        )
                    },
                );
                docs.extend(self.dangling(close, last, false));
                concat(vec![
                    text(format!("{} ", path_str(path))),
                    delimited("{", "}", docs, false),
                ])
            }
            ExprKind::Tuple(xs) => {
                let one = xs.len() == 1;
                self.list(xs, e.span, "(", ")", one)
            }
            ExprKind::Array(xs) => self.list(xs, e.span, "[", "]", false),
            ExprKind::If { cond, then, els } => {
                let c = self.expr(cond);
                let mut parts = vec![text("if "), c, text(" "), self.block(then, true)];
                if let Some(el) = els {
                    parts.push(text(" else "));
                    parts.push(match &el.kind {
                        ExprKind::Block(b) => self.block(b, true),
                        _ => self.expr(el),
                    });
                }
                concat(parts)
            }
            ExprKind::Match { scrut, arms } => self.match_expr(e, scrut, arms),
            ExprKind::Block(b) => self.block(b, false),
            ExprKind::While { cond, body } => {
                let c = self.expr(cond);
                concat(vec![text("while "), c, text(" "), self.block(body, false)])
            }
            ExprKind::Loop(b) => concat(vec![text("loop "), self.block(b, false)]),
            ExprKind::Break(v) => self.keyword_value("break", v),
            ExprKind::Return(v) => self.keyword_value("return", v),
            ExprKind::Continue => text("continue"),
            ExprKind::Cast(a, t) => {
                let d = self.expr(a);
                concat(vec![d, text(format!(" as {}", ty_str(t)))])
            }
            ExprKind::Paren(a) => {
                let d = self.expr(a);
                concat(vec![text("("), d, text(")")])
            }
            ExprKind::Error => text(e.span.slice(self.src)),
        }
    }

    fn keyword_value(&mut self, kw: &str, v: &Option<Box<Expr>>) -> Doc {
        match v {
            None => text(kw),
            Some(x) => {
                let d = self.expr(x);
                concat(vec![text(format!("{kw} ")), d])
            }
        }
    }

    /// A left-leaning chain of same-precedence operators becomes one group so it
    /// breaks before every operator rather than nesting deeper at each step.
    fn binary(&mut self, e: &Expr, p: u8) -> Doc {
        let mut operands: Vec<(Option<BinOp>, &Expr)> = Vec::new();
        fn flatten<'e>(e: &'e Expr, p: u8, out: &mut Vec<(Option<BinOp>, &'e Expr)>) {
            if let ExprKind::Binary(op, l, r) = &e.kind
                && prec(*op) == p
            {
                flatten(l, p, out);
                out.push((Some(*op), r));
            } else {
                out.push((None, e));
            }
        }
        flatten(e, p, &mut operands);
        let mut parts = Vec::new();
        let mut rest = Vec::new();
        for (op, x) in operands {
            let d = self.expr(x);
            match op {
                None => parts.push(d),
                Some(op) => rest.push(concat(vec![
                    Doc::Line,
                    text(format!("{} ", op.symbol())),
                    d,
                ])),
            }
        }
        parts.push(nest(INDENT, concat(rest)));
        group(concat(parts))
    }

    fn args(&mut self, args: &[Expr], whole: Span, open: &str, close: &str) -> Doc {
        self.list(args, whole, open, close, false)
    }

    fn list(
        &mut self,
        xs: &[Expr],
        whole: Span,
        open: &str,
        close: &str,
        force_comma: bool,
    ) -> Doc {
        let end = (whole.end as usize).saturating_sub(1);
        let (mut docs, last) = self.each(
            xs,
            |x| x.span,
            end,
            false,
            &Self::no_force,
            |b, x, last| {
                let d = b.expr(x);
                with_comma(d, last, force_comma)
            },
        );
        docs.extend(self.dangling(end, last, false));
        delimited(open, close, docs, true)
    }

    fn match_expr(&mut self, e: &Expr, scrut: &Expr, arms: &[MatchArm]) -> Doc {
        let s = self.expr(scrut);
        let close = (e.span.end as usize).saturating_sub(1);
        let (mut docs, last) = self.each(
            arms,
            |a| a.span,
            close,
            true,
            &Self::no_force,
            |b, a, _| b.arm(a),
        );
        docs.extend(self.dangling(close, last, true));
        let head = concat(vec![text("match "), s, text(" {")]);
        if docs.is_empty() {
            return concat(vec![head, text("}")]);
        }
        concat(vec![
            head,
            nest(
                INDENT,
                concat(vec![Doc::HardLine, join(&Doc::HardLine, docs)]),
            ),
            Doc::HardLine,
            text("}"),
        ])
    }

    fn arm(&mut self, a: &MatchArm) -> Doc {
        let mut head = self.pat(&a.pat);
        let guard = a.guard.as_ref().map(|g| self.expr(g));
        let mut parts = Vec::new();
        if guard.is_some() {
            head.push_str(" if ");
        }
        parts.push(text(head));
        parts.extend(guard);
        parts.push(text(" =>"));
        match &a.body.kind {
            ExprKind::Block(b) => {
                parts.push(text(" "));
                parts.push(self.block(b, true));
            }
            _ => {
                let body = self.expr(&a.body);
                if hugs(&a.body) {
                    parts.push(text(" "));
                    parts.push(body);
                } else {
                    parts.push(group(nest(INDENT, concat(vec![Doc::Line, body]))));
                }
                parts.push(text(","));
            }
        }
        concat(parts)
    }
}
