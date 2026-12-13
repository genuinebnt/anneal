//! Part 3, affine loop nests: a separate tiny IR of two-deep nests whose subscripts are `variable + constant`, a
//! concrete evaluator for them, and an LRU cache simulator that shows why the loop order matters.

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Sub {
    pub(crate) var: Option<usize>, // loop variable 0 (i) or 1 (j), or a constant subscript
    pub(crate) off: i64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Acc {
    pub(crate) arr: usize,
    pub(crate) sub: [Sub; 2],
}
#[derive(Clone, Debug)]
pub(crate) struct AStmt {
    pub(crate) w: Acc,
    pub(crate) reads: Vec<Acc>,
    pub(crate) k: i64,
}
/// `order[0]` is the outer loop variable. Both loops run 1..=N.
#[derive(Clone, Debug)]
pub(crate) struct Nest {
    pub(crate) order: [usize; 2],
    pub(crate) stmts: Vec<AStmt>,
}
pub(crate) type Mem2 = Vec<Vec<i64>>;
fn cell(a: &Acc, iv: [i64; 2], d: usize) -> usize {
    let g = |s: Sub| (s.off + s.var.map_or(0, |v| iv[v])) as usize;
    g(a.sub[0]) * d + g(a.sub[1])
}
pub(crate) fn eval_nest(n: &Nest, mem: &mut Mem2, size: i64) {
    let d = (size + 2) as usize;
    for a in 1..=size {
        for b in 1..=size {
            let mut iv = [0; 2];
            iv[n.order[0]] = a;
            iv[n.order[1]] = b;
            for s in &n.stmts {
                let v = s
                    .reads
                    .iter()
                    .fold(s.k, |acc, r| acc.wrapping_add(mem[r.arr][cell(r, iv, d)]));
                mem[s.w.arr][cell(&s.w, iv, d)] = v;
            }
        }
    }
}
pub(crate) fn trace(n: &Nest, size: i64) -> Vec<usize> {
    let d = (size + 2) as usize;
    let mut t = vec![];
    for a in 1..=size {
        for b in 1..=size {
            let mut iv = [0; 2];
            iv[n.order[0]] = a;
            iv[n.order[1]] = b;
            for s in &n.stmts {
                for r in s.reads.iter().chain(std::iter::once(&s.w)) {
                    t.push(r.arr * d * d + cell(r, iv, d));
                }
            }
        }
    }
    t
}
/// Fully associative LRU cache with 8-element lines; returns the number of misses.
pub(crate) fn misses(trace: &[usize], lines: usize) -> usize {
    let (mut lru, mut miss) = (Vec::<usize>::new(), 0);
    for &a in trace {
        let l = a / 8;
        if let Some(p) = lru.iter().position(|&x| x == l) {
            lru.remove(p);
        } else {
            miss += 1;
            if lru.len() == lines {
                lru.remove(0);
            }
        }
        lru.push(l);
    }
    miss
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stride_one_walk_misses_once_per_line() {
        let walk: Vec<usize> = (0..64).collect();
        assert_eq!(misses(&walk, 4), 8);
    }

    #[test]
    fn a_strided_walk_that_outgrows_the_cache_misses_every_time() {
        let walk: Vec<usize> = (0..8)
            .flat_map(|i| (0..8).map(move |j| j * 64 + i))
            .collect();
        assert_eq!(misses(&walk, 4), 64);
    }
}
