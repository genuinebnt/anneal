//! A relational sketch: difference-bound matrices (the "zones" domain). `m[i][j] = c` means `x_i - x_j <= c`;
//! Floyd-Warshall closure derives the tightest implied constraints and finds an empty set as a negative cycle.

use crate::lang::{I32MAX, I32MIN};

pub(crate) const INF: i64 = i64::MAX / 4;
/// m[i][j] = c means x_i - x_j <= c; variable 0 is the constant zero, so bounds are x_i - 0 <= c.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Dbm {
    pub(crate) m: Vec<Vec<i64>>,
}
impl Dbm {
    pub(crate) fn new(n: usize) -> Dbm {
        let mut m = vec![vec![INF; n]; n];
        for (i, row) in m.iter_mut().enumerate() {
            row[i] = 0;
        }
        Dbm { m }
    }
    pub(crate) fn add(&mut self, i: usize, j: usize, c: i64) {
        self.m[i][j] = self.m[i][j].min(c);
    }
    /// Floyd-Warshall: shortest paths = tightest implied constraints. Returns false if a negative cycle (empty set) appears.
    pub(crate) fn close(&mut self) -> bool {
        let n = self.m.len();
        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    if self.m[i][k] < INF && self.m[k][j] < INF {
                        self.m[i][j] = self.m[i][j].min(self.m[i][k] + self.m[k][j]);
                    }
                }
            }
        }
        (0..n).all(|i| self.m[i][i] >= 0)
    }
    fn forget(&mut self, x: usize) {
        self.close(); // keep what other variables imply THROUGH x before dropping it
        for j in 0..self.m.len() {
            if j != x {
                self.m[x][j] = INF;
                self.m[j][x] = INF;
            }
        }
    }
    pub(crate) fn assign_const(&mut self, x: usize, k: i64) {
        self.forget(x);
        self.add(x, 0, k);
        self.add(0, x, -k);
    }
    /// x = y + c
    pub(crate) fn assign_var(&mut self, x: usize, y: usize, c: i64) {
        if x == y {
            for j in 0..self.m.len() {
                if j != x {
                    if self.m[x][j] < INF {
                        self.m[x][j] += c;
                    }
                    if self.m[j][x] < INF {
                        self.m[j][x] -= c;
                    }
                }
            }
        } else {
            self.forget(x);
            self.add(x, y, c);
            self.add(y, x, -c);
        }
        self.close();
    }
    pub(crate) fn join(&self, o: &Dbm) -> Dbm {
        let (mut a, mut b) = (self.clone(), o.clone());
        a.close();
        b.close();
        Dbm {
            m: a.m
                .iter()
                .zip(&b.m)
                .map(|(r, s)| r.iter().zip(s).map(|(x, y)| *x.max(y)).collect())
                .collect(),
        }
    }
    /// Standard DBM widening: keep a constraint only if the new iterate did not weaken it. Never close the result (that can break termination).
    pub(crate) fn widen(&self, o: &Dbm) -> Dbm {
        let mut b = o.clone();
        b.close();
        Dbm {
            m: self
                .m
                .iter()
                .zip(&b.m)
                .map(|(r, s)| {
                    r.iter()
                        .zip(s)
                        .map(|(x, y)| if y <= x { *x } else { INF })
                        .collect()
                })
                .collect(),
        }
    }
    pub(crate) fn bounds(&self, x: usize) -> (i64, i64) {
        (
            if self.m[0][x] >= INF {
                I32MIN
            } else {
                -self.m[0][x]
            },
            if self.m[x][0] >= INF {
                I32MAX
            } else {
                self.m[x][0]
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closure_derives_a_bound_through_another_variable() {
        // x1 - x2 <= 3 and x2 - x0 <= 4 imply x1 - x0 <= 7, so x1 <= 7.
        let mut d = Dbm::new(3);
        d.add(1, 2, 3);
        d.add(2, 0, 4);
        assert!(d.close());
        assert_eq!(d.bounds(1), (I32MIN, 7));
    }

    #[test]
    fn a_negative_cycle_means_the_constraints_have_no_solution() {
        // x1 - x2 <= -1 and x2 - x1 <= -1 cannot both hold.
        let mut d = Dbm::new(3);
        d.add(1, 2, -1);
        d.add(2, 1, -1);
        assert!(!d.close());
    }

    #[test]
    fn assigning_y_plus_c_keeps_the_difference_exact() {
        let mut d = Dbm::new(3);
        d.assign_const(1, 5);
        d.assign_var(2, 1, 3);
        assert_eq!(d.bounds(2), (8, 8));
    }
}
