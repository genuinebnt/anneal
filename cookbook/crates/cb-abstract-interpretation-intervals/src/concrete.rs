//! The concrete semantics, the oracle. It runs a program on real numbers, wraps on overflow, and records every
//! value it sees and every run-time error (overflow, division by zero, out of bounds) at its site. Fuel stops a loop
//! that never ends.

use crate::lang::{Chk, Cond, Expr, I32MAX, I32MIN, NV, OUT_LEN, Op, Stmt, TABLE_LEN};

/// Exact 32-bit semantics: returns (result, overflowed, divided_by_zero).
pub(crate) fn concrete_op(op: Op, x: i64, y: i64) -> (i64, bool, bool) {
    let r = match op {
        Op::Add => x + y,
        Op::Sub => x - y,
        Op::Mul => x * y,
        Op::Div => {
            if y == 0 {
                return (0, false, true);
            }
            x / y
        }
    };
    if (I32MIN..=I32MAX).contains(&r) {
        (r, false, false)
    } else {
        (r as i32 as i64, true, false)
    }
}
fn table(i: i64) -> i64 {
    (i * 7 + 3) % 10
}

pub(crate) struct Conc {
    vars: [i64; NV],
    pub(crate) fuel: usize,
    pub(crate) obs: Vec<(usize, i64)>,
    pub(crate) events: Vec<(usize, Chk)>,
}
impl Conc {
    /// A machine with these variables and this much fuel, that has observed nothing yet.
    pub(crate) fn new(vars: [i64; NV], fuel: usize) -> Conc {
        Conc {
            vars,
            fuel,
            obs: vec![],
            events: vec![],
        }
    }
    /// Spend one unit of fuel; false when none is left. This is the ONLY place fuel decreases. An unguarded `fuel -= 1` after a loop body
    /// that had just used the last unit would wrap to usize::MAX in release builds (no overflow checks) and make a divergent loop run forever.
    fn tick(&mut self) -> bool {
        match self.fuel.checked_sub(1) {
            Some(left) => {
                self.fuel = left;
                true
            }
            None => false,
        }
    }
    fn eval(&mut self, e: &Expr) -> i64 {
        match e {
            Expr::Num(k) => *k,
            Expr::Var(v) => self.vars[*v],
            Expr::Bin(s, op, l, r) => {
                let (x, y) = (self.eval(l), self.eval(r));
                let (v, ovf, dz) = concrete_op(*op, x, y);
                if ovf {
                    self.events.push((*s, Chk::Ovf));
                }
                if dz {
                    self.events.push((*s, Chk::Div));
                }
                self.obs.push((*s, v));
                v
            }
        }
    }
    fn test(&mut self, c: &Cond) -> bool {
        let (a, b) = (self.eval(&c.l), self.eval(&c.r));
        c.op.holds(a, b)
    }
    /// Returns false when the fuel ran out (the run is abandoned; everything observed so far is still valid).
    pub(crate) fn exec(&mut self, stmts: &[Stmt]) -> bool {
        for s in stmts {
            if !self.tick() {
                return false;
            }
            match s {
                Stmt::Assign(site, v, e) => {
                    let x = self.eval(e);
                    self.vars[*v] = x;
                    self.obs.push((*site, x));
                }
                Stmt::Load(site, v, e) => {
                    let i = self.eval(e);
                    let x = if (0..TABLE_LEN).contains(&i) {
                        table(i)
                    } else {
                        self.events.push((*site, Chk::Oob));
                        0
                    };
                    self.vars[*v] = x;
                    self.obs.push((*site, x));
                }
                Stmt::Store(site, i, v) => {
                    let (i, _) = (self.eval(i), self.eval(v));
                    if !(0..OUT_LEN).contains(&i) {
                        self.events.push((*site, Chk::Oob));
                    }
                }
                Stmt::If(c, t, e) => {
                    let ok = if self.test(c) {
                        self.exec(t)
                    } else {
                        self.exec(e)
                    };
                    if !ok {
                        return false;
                    }
                }
                Stmt::While(c, b) => {
                    while self.test(c) {
                        if !self.tick() || !self.exec(b) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_wraps_like_i32_and_is_reported() {
        assert_eq!(concrete_op(Op::Add, I32MAX, 1), (I32MIN, true, false));
        assert_eq!(concrete_op(Op::Mul, 3, 4), (12, false, false));
    }

    #[test]
    fn division_by_zero_yields_zero_and_is_reported() {
        assert_eq!(concrete_op(Op::Div, 7, 0), (0, false, true));
    }

    #[test]
    fn an_out_of_bounds_load_records_an_error_and_the_run_goes_on() {
        let mut b = crate::lang::B::default();
        let stmts = [
            b.load(2, crate::lang::num(TABLE_LEN)),
            b.assign(3, crate::lang::num(1)),
        ];
        let mut c = Conc::new([0; NV], 100);
        assert!(c.exec(&stmts));
        assert_eq!(c.events, vec![(0, Chk::Oob)]);
        assert_eq!(c.vars[3], 1);
    }
}
