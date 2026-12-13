use crate::columns::Table;

/// Oracle: the obvious loop.
pub fn oracle(t: &Table, c1: u32, c2: u32) -> u64 {
    let mut s = 0u64;
    for i in 0..t.len() {
        if t.x[i] < c1 && t.y[i] < c2 {
            s += t.a[i] as u64 * t.b[i] as u64;
        }
    }
    s
}

/// One row at a time through trait objects.
pub type Row = [u32; 4];

pub trait Operator {
    fn next(&mut self) -> Option<Row>;
}

struct Scan<'a> {
    t: &'a Table,
    i: usize,
}
impl Operator for Scan<'_> {
    fn next(&mut self) -> Option<Row> {
        let i = self.i;
        if i >= self.t.len() {
            return None;
        }
        self.i += 1;
        Some([self.t.x[i], self.t.y[i], self.t.a[i], self.t.b[i]])
    }
}

struct Filter<'a> {
    child: Box<dyn Operator + 'a>,
    col: usize,
    below: u32,
}
impl Operator for Filter<'_> {
    fn next(&mut self) -> Option<Row> {
        loop {
            let r = self.child.next()?;
            if r[self.col] < self.below {
                return Some(r);
            }
        }
    }
}

pub fn volcano(t: &Table, c1: u32, c2: u32) -> u64 {
    let scan = Box::new(Scan { t, i: 0 });
    let f1 = Box::new(Filter { child: scan, col: 0, below: c1 });
    let mut f2: Box<dyn Operator + '_> = Box::new(Filter { child: f1, col: 1, below: c2 });
    let mut s = 0u64;
    while let Some(r) = f2.next() {
        s += r[2] as u64 * r[3] as u64;
    }
    s
}

/// Vectors of `v` rows. The scratch selection vectors are allocated once.
pub fn vectorized(t: &Table, c1: u32, c2: u32, v: usize) -> u64 {
    let v = v.max(1);
    let mut sel1: Vec<u32> = vec![0; v];
    let mut sel2: Vec<u32> = vec![0; v];
    let mut s = 0u64;
    let mut base = 0;
    while base < t.len() {
        let end = (base + v).min(t.len());
        let xs = &t.x[base..end];
        // Filter 1: branch-free append of the positions where x < c1.
        let mut n1 = 0;
        for (i, &x) in xs.iter().enumerate() {
            sel1[n1] = i as u32;
            n1 += (x < c1) as usize;
        }
        // Filter 2 reads only the surviving positions.
        let ys = &t.y[base..end];
        let mut n2 = 0;
        for &i in &sel1[..n1] {
            sel2[n2] = i;
            n2 += (ys[i as usize] < c2) as usize;
        }
        // Project and sum, again only the survivors.
        let (as_, bs) = (&t.a[base..end], &t.b[base..end]);
        for &i in &sel2[..n2] {
            s += as_[i as usize] as u64 * bs[i as usize] as u64;
        }
        base = end;
    }
    s
}

/// A bitmap per vector of up to `v` rows (`v` rounded up to a multiple of 64).
pub fn bitmap(t: &Table, c1: u32, c2: u32, v: usize) -> u64 {
    let v = (v.max(64) + 63) / 64 * 64;
    let mut bits = vec![0u64; v / 64];
    let mut s = 0u64;
    let mut base = 0;
    while base < t.len() {
        let end = (base + v).min(t.len());
        let (xs, ys) = (&t.x[base..end], &t.y[base..end]);
        for w in bits.iter_mut() {
            *w = 0;
        }
        for (i, (&x, &y)) in xs.iter().zip(ys).enumerate() {
            bits[i / 64] |= (((x < c1) & (y < c2)) as u64) << (i % 64);
        }
        let (as_, bs) = (&t.a[base..end], &t.b[base..end]);
        for (w, &word) in bits.iter().enumerate() {
            let mut m = word;
            while m != 0 {
                let i = w * 64 + m.trailing_zeros() as usize;
                s += as_[i] as u64 * bs[i] as u64;
                m &= m - 1;
            }
        }
        base = end;
    }
    s
}

/// No selection: every row is multiplied and masked.
pub fn predicated(t: &Table, c1: u32, c2: u32) -> u64 {
    let mut s = 0u64;
    for i in 0..t.len() {
        let keep = ((t.x[i] < c1) & (t.y[i] < c2)) as u64;
        s += (t.a[i] as u64 * t.b[i] as u64) * keep;
    }
    s
}

/// One loop with a branch per row.
pub fn fused(t: &Table, c1: u32, c2: u32) -> u64 {
    let mut s = 0u64;
    for i in 0..t.len() {
        if t.x[i] < c1 {
            if t.y[i] < c2 {
                s += t.a[i] as u64 * t.b[i] as u64;
            }
        }
    }
    s
}

/// An expensive projection: `rounds` dependent multiply-xorshift steps on `a * b`, standing in for a decimal divide, a
/// string function or a hash. It makes the cost of computing a row that will be thrown away visible.
#[inline(always)]
pub fn project(a: u32, b: u32, rounds: u32) -> u64 {
    let mut v = a as u64 * b as u64;
    for _ in 0..rounds {
        v = (v ^ (v >> 13)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    v >> 32
}

pub fn oracle_heavy(t: &Table, c1: u32, c2: u32, rounds: u32) -> u64 {
    let mut s = 0u64;
    for i in 0..t.len() {
        if t.x[i] < c1 && t.y[i] < c2 {
            s = s.wrapping_add(project(t.a[i], t.b[i], rounds));
        }
    }
    s
}

pub fn vectorized_heavy(t: &Table, c1: u32, c2: u32, rounds: u32, v: usize) -> u64 {
    let mut sel: Vec<u32> = vec![0; v.max(1)];
    let mut s = 0u64;
    let mut base = 0;
    while base < t.len() {
        let end = (base + v.max(1)).min(t.len());
        let mut n = 0;
        for i in base..end {
            sel[n] = (i - base) as u32;
            n += ((t.x[i] < c1) & (t.y[i] < c2)) as usize;
        }
        for &i in &sel[..n] {
            let i = base + i as usize;
            s = s.wrapping_add(project(t.a[i], t.b[i], rounds));
        }
        base = end;
    }
    s
}

pub fn predicated_heavy(t: &Table, c1: u32, c2: u32, rounds: u32) -> u64 {
    let mut s = 0u64;
    for i in 0..t.len() {
        let keep = ((t.x[i] < c1) & (t.y[i] < c2)) as u64;
        s = s.wrapping_add(project(t.a[i], t.b[i], rounds) * keep);
    }
    s
}
