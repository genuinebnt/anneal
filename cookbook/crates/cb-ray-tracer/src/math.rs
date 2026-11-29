//! The math everything else stands on: `Vec3` (points, directions and colours alike), a splitmix64 random
//! generator with one independent stream per pixel, cosine-weighted directions, points on a disk, and the optics
//! of glass: Schlick's Fresnel estimate and Snell's law with total internal reflection.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Vec3 {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
}
pub(crate) fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}
impl Vec3 {
    // Written out rather than through `v3`, so that `v3` can be a plain function (`./study.sh --blank` replaces its
    // body, which a `const fn` would not allow).
    pub(crate) const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub(crate) const ONE: Vec3 = Vec3 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };
    pub(crate) fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub(crate) fn cross(self, o: Vec3) -> Vec3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub(crate) fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub(crate) fn norm(self) -> Vec3 {
        self / self.length()
    }
    pub(crate) fn get(self, axis: usize) -> f64 {
        [self.x, self.y, self.z][axis]
    }
    pub(crate) fn mulv(self, o: Vec3) -> Vec3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
    pub(crate) fn min(self, o: Vec3) -> Vec3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    pub(crate) fn max(self, o: Vec3) -> Vec3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    pub(crate) fn max_comp(self) -> f64 {
        self.x.max(self.y).max(self.z)
    }
    pub(crate) fn exp(self) -> Vec3 {
        v3(self.x.exp(), self.y.exp(), self.z.exp())
    }
    pub(crate) fn lum(self) -> f64 {
        0.2126 * self.x + 0.7152 * self.y + 0.0722 * self.z
    }
    pub(crate) fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    pub(crate) fn reflect(self, n: Vec3) -> Vec3 {
        self - n * (2.0 * self.dot(n))
    }
    pub(crate) fn near(self, o: Vec3, tol: f64) -> bool {
        (self - o).length() <= tol
    }
}
impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Vec3) {
        *self = *self + o;
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f64) -> Vec3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f64> for Vec3 {
    type Output = Vec3;
    fn div(self, s: f64) -> Vec3 {
        v3(self.x / s, self.y / s, self.z / s)
    }
}
impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        v3(-self.x, -self.y, -self.z)
    }
}

/// splitmix64: tiny, fast, and any seed (even sequential ones) gives a good stream.
#[derive(Clone)]
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    /// Independent stream for pixel (x, y): depends on nothing but (seed, x, y).
    pub(crate) fn for_pixel(seed: u64, x: usize, y: usize) -> Rng {
        let mut r = Rng(seed
            ^ (x as u64).wrapping_mul(0xD6E8FEB86659FD93)
            ^ (y as u64).wrapping_mul(0xA5A5_5A5A_1234_5679));
        r.next();
        r
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub(crate) fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Orthonormal basis (t, b) around unit n.
fn basis(n: Vec3) -> (Vec3, Vec3) {
    let a = if n.x.abs() > 0.9 {
        v3(0.0, 1.0, 0.0)
    } else {
        v3(1.0, 0.0, 0.0)
    };
    let t = n.cross(a).norm();
    (t, n.cross(t))
}
/// Cosine-weighted direction in the hemisphere around n (pdf = cos(theta) / pi).
pub(crate) fn cosine_dir(n: Vec3, rng: &mut Rng) -> Vec3 {
    let (r1, r2) = (rng.f(), rng.f());
    let (phi, r) = (2.0 * std::f64::consts::PI * r1, r2.sqrt());
    let (t, b) = basis(n);
    (t * (r * phi.cos()) + b * (r * phi.sin()) + n * (1.0 - r2).sqrt()).norm()
}
pub(crate) fn random_in_disk(rng: &mut Rng) -> (f64, f64) {
    loop {
        let (x, y) = (2.0 * rng.f() - 1.0, 2.0 * rng.f() - 1.0);
        if x * x + y * y <= 1.0 {
            return (x, y);
        }
    }
}
/// Schlick's estimate of the reflected share. `cos_i` is measured on the incoming side.
pub(crate) fn schlick(cos_i: f64, n1: f64, n2: f64) -> f64 {
    let mut cos = cos_i;
    if n1 > n2 {
        // The estimate only holds with the angle on the side with the smaller index: here the outgoing one.
        let sin2_t = (n1 / n2).powi(2) * (1.0 - cos_i * cos_i);
        if sin2_t > 1.0 {
            return 1.0;
        }
        cos = (1.0 - sin2_t).sqrt();
    }
    let r0 = ((n1 - n2) / (n1 + n2)).powi(2);
    r0 + (1.0 - r0) * (1.0 - cos).powi(5)
}
/// None = total internal reflection. `d` unit, `n` unit and facing against `d`, eta = n1/n2.
pub(crate) fn refract(d: Vec3, n: Vec3, eta: f64) -> Option<Vec3> {
    let c = -d.dot(n);
    let k = 1.0 - eta * eta * (1.0 - c * c);
    if k < 0.0 {
        None
    } else {
        Some((d * eta + n * (eta * c - k.sqrt())).norm())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_at_normal_incidence_reflects_four_percent() {
        assert!((schlick(1.0, 1.0, 1.5) - 0.04).abs() < 1e-12);
        let straight = refract(v3(0.0, 0.0, -1.0), v3(0.0, 0.0, 1.0), 1.0 / 1.5).unwrap();
        assert!(straight.near(v3(0.0, 0.0, -1.0), 1e-12), "no bend head on");
    }

    #[test]
    fn a_steep_ray_inside_glass_is_totally_reflected() {
        let grazing = v3(0.9, 0.0, -(1.0f64 - 0.81).sqrt());
        assert_eq!(refract(grazing, v3(0.0, 0.0, 1.0), 1.5), None);
        assert_eq!(schlick(0.1, 1.5, 1.0), 1.0);
    }

    #[test]
    fn a_pixel_stream_depends_on_seed_x_and_y_only() {
        let draw = |seed, x, y| {
            let mut r = Rng::for_pixel(seed, x, y);
            [r.f(), r.f(), r.f()]
        };
        assert_eq!(draw(1, 3, 4), draw(1, 3, 4));
        assert_ne!(draw(1, 3, 4), draw(1, 4, 3));
        assert_ne!(draw(1, 3, 4), draw(2, 3, 4));
    }

    #[test]
    fn cosine_directions_stay_in_the_hemisphere() {
        let mut rng = Rng(3);
        let n = v3(0.0, 1.0, 0.0);
        for _ in 0..1000 {
            let d = cosine_dir(n, &mut rng);
            assert!(d.dot(n) >= 0.0 && (d.length() - 1.0).abs() < 1e-12);
        }
    }
}
