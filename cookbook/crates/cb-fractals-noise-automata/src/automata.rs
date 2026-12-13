//! Grids that update by local rules: the Game of Life on a torus, the 256 elementary cellular automata, and Gray-Scott
//! reaction-diffusion, where two chemicals diffuse and react into spots and stripes.

use crate::noise::Rng;

// ---------- cellular automata ----------
#[derive(Clone, PartialEq)]
pub(crate) struct Life {
    w: usize,
    h: usize,
    pub(crate) c: Vec<bool>,
}
impl Life {
    pub(crate) fn new(w: usize, h: usize, cells: &[(usize, usize)]) -> Life {
        let mut l = Life {
            w,
            h,
            c: vec![false; w * h],
        };
        for &(x, y) in cells {
            l.c[y * w + x] = true;
        }
        l
    }
    pub(crate) fn step(&self) -> Life {
        let mut n = Life {
            w: self.w,
            h: self.h,
            c: vec![false; self.w * self.h],
        };
        for y in 0..self.h {
            for x in 0..self.w {
                let mut cnt = 0;
                for dy in [self.h - 1, 0, 1] {
                    for dx in [self.w - 1, 0, 1] {
                        if (dx, dy) != (0, 0)
                            && self.c[((y + dy) % self.h) * self.w + (x + dx) % self.w]
                        {
                            cnt += 1;
                        }
                    }
                }
                n.c[y * self.w + x] = matches!((self.c[y * self.w + x], cnt), (true, 2) | (_, 3));
            }
        }
        n
    }
    #[cfg(test)] // only the unit tests list the live cells
    fn cells(&self) -> Vec<(usize, usize)> {
        (0..self.w * self.h)
            .filter(|&i| self.c[i])
            .map(|i| (i % self.w, i / self.w))
            .collect()
    }
}
/// One step of a 1D elementary CA on a ZERO-padded (non-wrapping) row.
pub(crate) fn eca_step(row: &[u8], rule: u8) -> Vec<u8> {
    (0..row.len())
        .map(|i| {
            let l = if i > 0 { row[i - 1] } else { 0 };
            let r = if i + 1 < row.len() { row[i + 1] } else { 0 };
            (rule >> (l << 2 | row[i] << 1 | r)) & 1
        })
        .collect()
}
pub(crate) fn eca_run(width: usize, rows: usize, rule: u8) -> Vec<Vec<u8>> {
    let mut cur = vec![0u8; width];
    cur[width / 2] = 1;
    let mut out = vec![cur.clone()];
    for _ in 1..rows {
        cur = eca_step(&cur, rule);
        out.push(cur.clone());
    }
    out
}

// ---------- Gray-Scott ----------
pub(crate) struct GrayScott {
    n: usize,
    pub(crate) u: Vec<f64>,
    pub(crate) v: Vec<f64>,
    f: f64,
    k: f64,
}
pub(crate) fn laplacian(g: &[f64], n: usize, x: usize, y: usize) -> f64 {
    let at = |x: usize, y: usize| g[(y % n) * n + x % n];
    at(x + 1, y) + at(x + n - 1, y) + at(x, y + 1) + at(x, y + n - 1) - 4.0 * at(x, y)
}
impl GrayScott {
    pub(crate) fn new(n: usize, f: f64, k: f64, seed: u64) -> GrayScott {
        let (mut u, mut v) = (vec![1.0; n * n], vec![0.0; n * n]);
        let mut r = Rng(seed);
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f64 - n as f64 / 2.0, y as f64 - n as f64 / 2.0);
                if dx.abs() < n as f64 / 8.0 && dy.abs() < n as f64 / 8.0 {
                    u[y * n + x] = 0.5;
                    v[y * n + x] = 0.25 + 0.02 * r.f();
                }
            }
        }
        GrayScott { n, u, v, f, k }
    }
    pub(crate) fn step(&mut self) {
        let (n, dt, du, dv) = (self.n, 1.0, 0.16, 0.08);
        let (mut nu, mut nv) = (self.u.clone(), self.v.clone());
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                let (u, v) = (self.u[i], self.v[i]);
                let uvv = u * v * v;
                nu[i] = u + dt * (du * laplacian(&self.u, n, x, y) - uvv + self.f * (1.0 - u));
                nv[i] = v + dt * (dv * laplacian(&self.v, n, x, y) + uvv - (self.f + self.k) * v);
            }
        }
        self.u = nu;
        self.v = nv;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn life_wraps_around_the_torus_edge() {
        // a blinker across the left/right seam still oscillates
        let b = Life::new(6, 6, &[(5, 2), (0, 2), (1, 2)]);
        assert_eq!(b.step().cells(), vec![(0, 1), (0, 2), (0, 3)]);
        assert!(b.step().step() == b);
    }

    #[test]
    fn rule_30_from_one_cell_grows_one_cell_each_side_per_row() {
        let rows = eca_run(41, 15, 30);
        for (n, row) in rows.iter().enumerate() {
            let lit: Vec<usize> = (0..row.len()).filter(|&i| row[i] == 1).collect();
            assert_eq!((lit[0], *lit.last().unwrap()), (20 - n, 20 + n), "row {n}");
        }
    }
}
