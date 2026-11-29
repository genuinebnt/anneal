//! Method (c): Pratt parsing. Each operator has a pair of binding powers (left, right). Prefix, postfix and the ternary
//! (a mixfix operator) are handled in the same loop.

use crate::ast::{BinOp, Expr, bin, bin_of, un, un_of};
use crate::diag::{ATOM_EXPECTED, Diag, chain_err, unexpected};
use crate::parser::{P, R};
use crate::token::{K, Token};

// SECTION-BEGIN pratt
const TERNARY_BP: (u8, u8) = (10, 9); // right < left  => right associative
const PREFIX_BP: u8 = 70; // binds looser than `**` (80) so `-a ** b` = -(a ** b), tighter than `*` (60)
const POSTFIX_BP: u8 = 90;
fn infix_bp(op: BinOp) -> (u8, u8) {
    match op {
        BinOp::Or => (20, 21),
        BinOp::And => (30, 31),
        o if o.is_cmp() => (40, 41), // non-associative handled by the `last_cmp` flag
        BinOp::Add | BinOp::Sub => (50, 51),
        BinOp::Mul | BinOp::Div | BinOp::Rem => (60, 61),
        _ => (80, 79),
    }
}
impl<'a> P<'a> {
    fn pratt_full(&mut self) -> R {
        self.pratt_expr(0)
    }
    fn pratt_expr(&mut self, min_bp: u8) -> R {
        self.guarded(|p| p.pratt_loop(min_bp))
    }
    fn pratt_loop(&mut self, min_bp: u8) -> R {
        // 1. the "nud": whatever can START an expression (literals, groups, prefix operators)
        let mut lhs = if let Some(e) = self.leaf() {
            e
        } else if let Some(op) = un_of(self.kind()) {
            self.pos += 1;
            un(op, self.pratt_expr(PREFIX_BP)?)
        } else if self.eat(&K::LParen) {
            let e = self.pratt_expr(0)?;
            self.expect(K::RParen, &["`)`"])?;
            e
        } else {
            return Err(unexpected(self.peek(), ATOM_EXPECTED));
        };
        // 2. the "led" loop: postfix and infix operators that bind at least as tightly as the caller allows
        let mut last_cmp = false;
        loop {
            let k = self.kind();
            if matches!(k, K::LParen | K::LBracket | K::Dot) {
                if POSTFIX_BP < min_bp {
                    break;
                }
                self.pos += 1;
                lhs = match k {
                    K::LParen => Expr::Call(Box::new(lhs), self.args(P::pratt_full)?),
                    K::LBracket => {
                        let i = self.pratt_expr(0)?;
                        self.expect(K::RBracket, &["`]`"])?;
                        Expr::Index(Box::new(lhs), Box::new(i))
                    }
                    _ => Expr::Member(Box::new(lhs), self.ident_after_dot()?),
                };
                last_cmp = false;
                continue;
            }
            let op = bin_of(k);
            let (lbp, rbp) = match (k, op) {
                (K::Quest, _) => TERNARY_BP,
                (_, Some(op)) => infix_bp(op),
                _ => break,
            };
            if lbp < min_bp {
                break;
            }
            let is_cmp = op.is_some_and(|o| o.is_cmp());
            if is_cmp && last_cmp {
                return Err(chain_err(self.peek()));
            }
            self.pos += 1;
            lhs = match op {
                None => {
                    let t = self.pratt_expr(0)?; // between `?` and `:` anything goes (like inside parentheses)
                    self.expect(K::Colon, &["`:`"])?;
                    Expr::Tern(Box::new(lhs), Box::new(t), Box::new(self.pratt_expr(rbp)?))
                }
                Some(op) => bin(op, lhs, self.pratt_expr(rbp)?),
            };
            last_cmp = is_cmp;
        }
        Ok(lhs)
    }
}
pub(crate) fn m_pratt(t: &[Token], pos: usize) -> Result<(Expr, usize), Diag> {
    let mut p = P::new(t, pos);
    let e = p.pratt_expr(0)?;
    Ok((e, p.pos))
}
// SECTION-END pratt

#[cfg(test)]
mod tests {
    use crate::ast::full;
    use crate::driver::parse_one;
    use crate::parser::m_pratt;

    #[test]
    fn prefix_minus_binds_looser_than_power_and_postfix_binds_tightest() {
        assert_eq!(full(&parse_one("-a ** b", m_pratt).unwrap()), "(-(a ** b))");
        assert_eq!(
            full(&parse_one("-a.b[1](2)", m_pratt).unwrap()),
            "(-a.b[1](2))"
        );
        assert_eq!(
            full(&parse_one("a ? b : c ? d : e", m_pratt).unwrap()),
            "(a ? b : (c ? d : e))"
        );
    }
}
