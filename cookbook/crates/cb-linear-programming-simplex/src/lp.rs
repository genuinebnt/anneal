//! The LP type: maximise c.x subject to A x <= b and x >= 0, in that one form everywhere. Rows with b < 0 are allowed,
//! so a >= row is written by negating it. Also the dual LP in the same form, and the float tolerance the solver uses.

pub(crate) const EPS: f64 = 1e-9;

pub(crate) fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * (1.0 + b.abs())
}

/// maximise c.x subject to A x <= b, x >= 0
#[derive(Clone, Debug)]
pub struct Lp {
    pub(crate) a: Vec<Vec<f64>>,
    pub(crate) b: Vec<f64>,
    pub(crate) c: Vec<f64>,
}

impl Lp {
    /// The LP max c.x subject to A x <= b, x >= 0, with one row of `a` and one entry of `b` per constraint.
    pub fn new(a: Vec<Vec<f64>>, b: Vec<f64>, c: Vec<f64>) -> Lp {
        Lp { a, b, c }
    }
    pub(crate) fn n(&self) -> usize {
        self.c.len()
    }
    pub(crate) fn m(&self) -> usize {
        self.b.len()
    }
    pub(crate) fn objective(&self, x: &[f64]) -> f64 {
        self.c.iter().zip(x).map(|(c, x)| c * x).sum()
    }
    pub(crate) fn is_feasible(&self, x: &[f64], tol: f64) -> bool {
        x.iter().all(|&v| v >= -tol)
            && self
                .a
                .iter()
                .zip(&self.b)
                .all(|(row, &b)| row.iter().zip(x).map(|(a, x)| a * x).sum::<f64>() <= b + tol)
    }
    pub(crate) fn with_row(&self, row: Vec<f64>, rhs: f64) -> Lp {
        let mut l = self.clone();
        l.a.push(row);
        l.b.push(rhs);
        l
    }
    /// The dual as another LP in the same form: min b.y s.t. A^T y >= c, y >= 0
    /// becomes max -b.y s.t. -A^T y <= -c.
    pub fn dual(&self) -> Lp {
        let (n, m) = (self.n(), self.m());
        let a = (0..n)
            .map(|j| (0..m).map(|i| -self.a[i][j]).collect())
            .collect();
        Lp {
            a,
            b: self.c.iter().map(|c| -c).collect(),
            c: self.b.iter().map(|b| -b).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textbook() -> Lp {
        Lp::new(
            vec![vec![1.0, 0.0], vec![0.0, 2.0], vec![3.0, 2.0]],
            vec![4.0, 12.0, 18.0],
            vec![3.0, 5.0],
        )
    }

    #[test]
    fn the_dual_of_the_dual_is_the_primal() {
        let (lp, dd) = (textbook(), textbook().dual().dual());
        assert_eq!((dd.a, dd.b, dd.c), (lp.a, lp.b, lp.c));
    }

    #[test]
    fn feasibility_checks_rows_and_signs() {
        let lp = textbook();
        assert!(lp.is_feasible(&[2.0, 6.0], 1e-9));
        assert!(!lp.is_feasible(&[5.0, 0.0], 1e-9), "x <= 4 broken");
        assert!(!lp.is_feasible(&[-1.0, 0.0], 1e-9), "x >= 0 broken");
        assert_eq!(lp.with_row(vec![1.0, 1.0], 7.0).m(), 4);
        assert_eq!(lp.objective(&[2.0, 6.0]), 36.0);
    }
}
