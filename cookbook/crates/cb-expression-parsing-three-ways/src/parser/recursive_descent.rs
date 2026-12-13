//! Method (a): recursive descent. One function per grammar rule, from `expr` (lowest precedence) down to `primary`.
//! Left-associative rules are loops that build the tree inside the loop; right-associative ones recurse.

use crate::ast::{BinOp, Expr, bin, bin_of, un, un_of};
use crate::diag::{ATOM_EXPECTED, Diag, chain_err, unexpected};
use crate::parser::{P, R};
use crate::token::{K, Token};

// SECTION-BEGIN recursive descent
impl<'a> P<'a> {
    fn rd_expr(&mut self) -> R {
        self.guarded(|p| p.rd_ternary())
    }
    fn rd_ternary(&mut self) -> R {
        let c = self.rd_or()?;
        if !self.eat(&K::Quest) {
            return Ok(c);
        }
        let t = self.rd_expr()?;
        self.expect(K::Colon, &["`:`"])?;
        let f = self.rd_expr()?; // right associativity = recursion on the right
        Ok(Expr::Tern(Box::new(c), Box::new(t), Box::new(f)))
    }
    fn rd_or(&mut self) -> R {
        let mut l = self.rd_and()?;
        while self.eat(&K::OrOr) {
            l = bin(BinOp::Or, l, self.rd_and()?); // left associativity = loop + build inside the loop
        }
        Ok(l)
    }
    fn rd_and(&mut self) -> R {
        let mut l = self.rd_cmp()?;
        while self.eat(&K::AndAnd) {
            l = bin(BinOp::And, l, self.rd_cmp()?);
        }
        Ok(l)
    }
    fn rd_cmp(&mut self) -> R {
        let l = self.rd_add()?;
        let Some(op) = bin_of(self.kind()).filter(|o| o.is_cmp()) else {
            return Ok(l);
        };
        self.pos += 1;
        let r = self.rd_add()?;
        if bin_of(self.kind()).is_some_and(|o| o.is_cmp()) {
            return Err(chain_err(self.peek())); // `?` not `*` in the grammar: a second comparison is an error
        }
        Ok(bin(op, l, r))
    }
    fn rd_add(&mut self) -> R {
        let mut l = self.rd_mul()?;
        while let Some(op) = bin_of(self.kind()).filter(|o| matches!(o, BinOp::Add | BinOp::Sub)) {
            self.pos += 1;
            l = bin(op, l, self.rd_mul()?);
        }
        Ok(l)
    }
    fn rd_mul(&mut self) -> R {
        let mut l = self.rd_unary()?;
        while let Some(op) =
            bin_of(self.kind()).filter(|o| matches!(o, BinOp::Mul | BinOp::Div | BinOp::Rem))
        {
            self.pos += 1;
            l = bin(op, l, self.rd_unary()?);
        }
        Ok(l)
    }
    fn rd_unary(&mut self) -> R {
        match un_of(self.kind()) {
            Some(op) => {
                self.pos += 1;
                Ok(un(op, self.guarded(|p| p.rd_unary())?))
            }
            None => self.rd_power(),
        }
    }
    fn rd_power(&mut self) -> R {
        let base = self.rd_postfix()?;
        if !self.eat(&K::StarStar) {
            return Ok(base);
        }
        Ok(bin(BinOp::Pow, base, self.guarded(|p| p.rd_unary())?))
    }
    fn rd_postfix(&mut self) -> R {
        let base = self.rd_primary()?;
        self.suffixes(base, P::rd_expr)
    }
    fn rd_primary(&mut self) -> R {
        if let Some(e) = self.leaf() {
            return Ok(e);
        }
        if self.eat(&K::LParen) {
            let e = self.rd_expr()?;
            self.expect(K::RParen, &["`)`"])?;
            return Ok(e);
        }
        Err(unexpected(self.peek(), ATOM_EXPECTED))
    }
}
pub(crate) fn m_rd(t: &[Token], pos: usize) -> Result<(Expr, usize), Diag> {
    let mut p = P::new(t, pos);
    let e = p.rd_expr()?;
    Ok((e, p.pos))
}
// SECTION-END recursive descent

#[cfg(test)]
mod tests {
    use crate::ast::full;
    use crate::driver::parse_one;
    use crate::parser::m_rd;

    #[test]
    fn right_associative_rules_recurse_and_left_ones_loop() {
        assert_eq!(
            full(&parse_one("a ** b ** c", m_rd).unwrap()),
            "(a ** (b ** c))"
        );
        assert_eq!(
            full(&parse_one("a - b - c", m_rd).unwrap()),
            "((a - b) - c)"
        );
    }

    #[test]
    fn chained_comparisons_are_rejected_at_the_second_operator() {
        let d = parse_one("a < b < c", m_rd).unwrap_err();
        assert_eq!((d.span.start, d.span.end), (6, 7));
        assert!(d.message.contains("non-associative"));
    }
}
