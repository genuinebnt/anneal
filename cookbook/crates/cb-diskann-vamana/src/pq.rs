//! Product quantization. Cut each vector into `m` pieces, learn `ks` centres for each piece with k-means, and store a vector as `m` one-byte centre numbers.
//! A 32-dimensional f32 vector (128 bytes) with `m = 8` becomes 8 bytes. Distances to a *query* are computed without decoding: build once per query a table of
//! the distance from each query piece to each centre, then a stored vector's distance is `m` table lookups added up (asymmetric distance computation, ADC).
use crate::data::Mat;
use crate::{Rng, l2};

#[derive(Clone)]
pub struct Pq {
    pub m: usize,
    pub ks: usize,
    pub dsub: usize,
    /// `m * ks * dsub` floats: piece `s`, centre `c` starts at `(s * ks + c) * dsub`
    pub centres: Vec<f32>,
}

impl Pq {
    pub fn train(data: &Mat, m: usize, ks: usize, iters: usize, seed: u64) -> Pq {
        assert!(data.dim.is_multiple_of(m) && ks <= 256);
        let dsub = data.dim / m;
        let mut rng = Rng(seed ^ 0x9E);
        let mut centres = vec![0.0f32; m * ks * dsub];
        for s in 0..m {
            let piece = |i: usize| &data.row(i)[s * dsub..(s + 1) * dsub];
            let base = s * ks * dsub;
            for c in 0..ks {
                centres[base + c * dsub..base + (c + 1) * dsub].copy_from_slice(piece(rng.below(data.n)));
            }
            for _ in 0..iters {
                let mut sum = vec![0.0f32; ks * dsub];
                let mut cnt = vec![0usize; ks];
                for i in 0..data.n {
                    let x = piece(i);
                    let c = nearest(&centres[base..base + ks * dsub], x, dsub);
                    cnt[c] += 1;
                    for d in 0..dsub {
                        sum[c * dsub + d] += x[d];
                    }
                }
                for c in 0..ks {
                    let dst = &mut centres[base + c * dsub..base + (c + 1) * dsub];
                    if cnt[c] == 0 {
                        dst.copy_from_slice(piece(rng.below(data.n))); // an empty cell takes a random point
                    } else {
                        for d in 0..dsub {
                            dst[d] = sum[c * dsub + d] / cnt[c] as f32;
                        }
                    }
                }
            }
        }
        Pq { m, ks, dsub, centres }
    }

    pub fn encode(&self, v: &[f32]) -> Vec<u8> {
        (0..self.m)
            .map(|s| {
                let base = s * self.ks * self.dsub;
                nearest(&self.centres[base..base + self.ks * self.dsub], &v[s * self.dsub..(s + 1) * self.dsub], self.dsub) as u8
            })
            .collect()
    }

    pub fn decode(&self, code: &[u8]) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.m * self.dsub);
        for (s, &c) in code.iter().enumerate() {
            let at = (s * self.ks + c as usize) * self.dsub;
            out.extend_from_slice(&self.centres[at..at + self.dsub]);
        }
        out
    }

    /// For a query: the squared distance from each of its pieces to each centre of that piece.
    pub fn table(&self, q: &[f32]) -> Vec<f32> {
        let mut t = Vec::with_capacity(self.m * self.ks);
        for s in 0..self.m {
            let qs = &q[s * self.dsub..(s + 1) * self.dsub];
            for c in 0..self.ks {
                let at = (s * self.ks + c) * self.dsub;
                t.push(l2(qs, &self.centres[at..at + self.dsub]));
            }
        }
        t
    }

    pub fn adc(&self, table: &[f32], code: &[u8]) -> f32 {
        code.iter().enumerate().map(|(s, &c)| table[s * self.ks + c as usize]).sum()
    }
}

fn nearest(centres: &[f32], x: &[f32], dsub: usize) -> usize {
    centres.chunks(dsub).enumerate().min_by(|a, b| l2(a.1, x).total_cmp(&l2(b.1, x))).unwrap().0
}
