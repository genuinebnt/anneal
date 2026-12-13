//! Seeded randomness and noise. `hash2` turns a lattice point into random bits, so every noise function is a pure
//! function of (x, y, seed). Perlin blends random gradients, value noise blends random heights, fBm sums octaves, and
//! Worley measures the distance to random feature points.

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}
pub(crate) fn hash2(x: i64, y: i64, seed: u64) -> u64 {
    let mut z = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// ---------- noise ----------
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
pub(crate) struct Noise {
    pub(crate) seed: u64,
}
impl Noise {
    fn grad(&self, ix: i64, iy: i64) -> (f64, f64) {
        let a = (hash2(ix, iy, self.seed) % 8) as f64 * std::f64::consts::FRAC_PI_4; // 8 unit directions
        (a.cos(), a.sin())
    }
    pub(crate) fn perlin(&self, x: f64, y: f64) -> f64 {
        let (xi, yi) = (x.floor(), y.floor());
        let (xf, yf) = (x - xi, y - yi);
        let (xi, yi) = (xi as i64, yi as i64);
        let corner = |dx: i64, dy: i64| {
            let g = self.grad(xi + dx, yi + dy);
            g.0 * (xf - dx as f64) + g.1 * (yf - dy as f64)
        };
        let (u, v) = (fade(xf), fade(yf));
        lerp(
            lerp(corner(0, 0), corner(1, 0), u),
            lerp(corner(0, 1), corner(1, 1), u),
            v,
        )
    }
    pub(crate) fn value(&self, x: f64, y: f64) -> f64 {
        let (xi, yi) = (x.floor(), y.floor());
        let (u, v) = (fade(x - xi), fade(y - yi));
        let (xi, yi) = (xi as i64, yi as i64);
        let at = |dx: i64, dy: i64| {
            (hash2(xi + dx, yi + dy, self.seed ^ 0x55) >> 11) as f64 / (1u64 << 53) as f64
        };
        lerp(lerp(at(0, 0), at(1, 0), u), lerp(at(0, 1), at(1, 1), u), v)
    }
    /// fBm of Perlin noise, normalised by the total amplitude so |result| <= sqrt(2)/2.
    pub(crate) fn fbm(&self, x: f64, y: f64, octaves: u32) -> f64 {
        let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
        for o in 0..octaves {
            sum += amp * self.perlin(x * freq + 17.3 * o as f64, y * freq - 9.1 * o as f64);
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }
    fn cell_point(&self, cx: i64, cy: i64) -> (f64, f64) {
        let h = hash2(cx, cy, self.seed ^ 0xABCD);
        (
            cx as f64 + (h & 0xFFFF_FFFF) as f64 / 4294967296.0,
            cy as f64 + (h >> 32) as f64 / 4294967296.0,
        )
    }
    /// Worley: (F1, F2) distances to the nearest and second-nearest feature points, from the 3x3 neighbourhood.
    pub(crate) fn worley(&self, x: f64, y: f64) -> (f64, f64) {
        self.worley_r(x, y, 1)
    }
    pub(crate) fn worley_r(&self, x: f64, y: f64, r: i64) -> (f64, f64) {
        let (cx, cy) = (x.floor() as i64, y.floor() as i64);
        let (mut f1, mut f2) = (f64::MAX, f64::MAX);
        for j in -r..=r {
            for i in -r..=r {
                let p = self.cell_point(cx + i, cy + j);
                let d = ((p.0 - x).powi(2) + (p.1 - y).powi(2)).sqrt();
                if d < f1 {
                    f2 = f1;
                    f1 = d;
                } else if d < f2 {
                    f2 = d;
                }
            }
        }
        (f1, f2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quintic_fade_is_flat_at_both_ends() {
        assert_eq!((fade(0.0), fade(0.5), fade(1.0)), (0.0, 0.5, 1.0));
        let d = 1e-6;
        assert!(
            fade(d) < 1e-15 && 1.0 - fade(1.0 - d) < 1e-15,
            "zero slope at 0 and 1"
        );
    }

    #[test]
    fn one_octave_of_fbm_is_perlin() {
        let n = Noise { seed: 7 };
        for (x, y) in [(0.3, 0.7), (12.5, -3.25), (-40.1, 8.8)] {
            assert_eq!(n.fbm(x, y, 1), n.perlin(x, y));
        }
    }

    #[test]
    fn worley_f1_is_zero_on_a_feature_point() {
        let n = Noise { seed: 9 };
        let p = n.cell_point(3, 4);
        assert_eq!(n.worley(p.0, p.1).0, 0.0);
    }
}
