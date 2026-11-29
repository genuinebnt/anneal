//! Method (b): precedence climbing. One function and a table of `(precedence, associativity)`. The minimum precedence
//! argument does the work of the per-level functions of recursive descent.

use crate::ast::{BinOp, Expr, bin, bin_of, un, un_of};
use crate::diag::{ATOM_EXPECTED, Diag, chain_err, unexpected};
use crate::parser::{P, R};
use crate::token::{K, Token};

// SECTION-BEGIN precedence climbing
impl<'a> P<'a> {
    fn pc_full(&mut self) -> R {
        self.pc_expr(0)
    }
    /// Parse operators with precedence >= `min`. Left assoc: recurse with prec+1; right assoc: with prec; non-assoc: remember it.
    fn pc_expr(&mut self, min: u8) -> R {
        self.guarded(|p| p.pc_loop(min))
    }
    fn pc_loop(&mut self, min: u8) -> R {
        let mut lhs = self.pc_atom()?;
        let mut none_prec = 0u8; // precedence of the non-associative operator we just applied (0 = none)
        loop {
            let (prec, op) = match self.kind() {
                K::Quest => (1, None), // the ternary is just another (right associative) operator in the table
                k => match bin_of(k) {
                    Some(op) => (op.prec(), Some(op)),
                    None => break,
                },
            };
            if prec < min {
                break;
            }
            if prec == none_prec {
                return Err(chain_err(self.peek()));
            }
            self.pos += 1;
            match op {
                None => {
                    let t = self.pc_expr(0)?;
                    self.expect(K::Colon, &["`:`"])?;
                    lhs = Expr::Tern(Box::new(lhs), Box::new(t), Box::new(self.pc_expr(1)?));
                    none_prec = 0;
                }
                Some(op) => {
                    let next = if op == BinOp::Pow { prec } else { prec + 1 };
                    lhs = bin(op, lhs, self.pc_expr(next)?);
                    none_prec = if op.is_cmp() { prec } else { 0 };
                }
            }
        }
        Ok(lhs)
    }
    fn pc_atom(&mut self) -> R {
        if let Some(op) = un_of(self.kind()) {
            self.pos += 1;
            // Operand binds at level 7, which still admits `**` (8): that is exactly why `-2 ** 2` == -(2 ** 2).
            return Ok(un(op, self.pc_expr(7)?));
        }
        let prim = if let Some(e) = self.leaf() {
            e
        } else if self.eat(&K::LParen) {
            let e = self.pc_expr(0)?;
            self.expect(K::RParen, &["`)`"])?;
            e
        } else {
            return Err(unexpected(self.peek(), ATOM_EXPECTED));
        };
        self.suffixes(prim, P::pc_full)
    }
}
pub(crate) fn m_pc(t: &[Token], pos: usize) -> Result<(Expr, usize), Diag> {
    let mut p = P::new(t, pos);
    let e = p.pc_expr(0)?;
    Ok((e, p.pos))
}
// SECTION-END precedence climbing

#[cfg(test)]
mod tests {
    use crate::ast::full;
    use crate::driver::parse_one;
    use crate::parser::m_pc;

    #[test]
    fn the_minimum_precedence_argument_groups_operators() {
        assert_eq!(
            full(&parse_one("a + b * c - d", m_pc).unwrap()),
            "((a + (b * c)) - d)"
        );
        assert_eq!(
            full(&parse_one("a || b ? c : d", m_pc).unwrap()),
            "((a || b) ? c : d)"
        );
    }
}
