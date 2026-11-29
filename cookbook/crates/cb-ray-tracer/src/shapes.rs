//! What a scene is made of: rays, materials, spheres and triangles, planes, lights and the environment, plus the
//! ray tests. Sphere: `|o + t d - c|^2 = r^2`, solved without the cancellation a far origin causes. Triangle:
//! Moller-Trumbore, with a determinant limit relative to the triangle's own size.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::math::{Vec3, v3};

#[derive(Clone, Copy)]
pub(crate) struct Ray {
    pub(crate) o: Vec3,
    pub(crate) d: Vec3,
}
impl Ray {
    pub(crate) fn at(&self, t: f64) -> Vec3 {
        self.o + self.d * t
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Material {
    Lambert(Vec3),
    /// two albedos alternating on a grid; the number is cells per unit length (only meaningful on planes)
    Checker(Vec3, Vec3, f64),
    /// diffuse albedo + Blinn-Phong specular (ks, shininess)
    Blinn(Vec3, f64, f64),
    Mirror(Vec3),
    /// index of refraction and absorption coefficient per unit length (Beer-Lambert), zero = clear
    Glass(f64, Vec3),
    Emissive(Vec3),
}

#[derive(Clone, Copy)]
pub(crate) enum Shape {
    Sphere { c: Vec3, r: f64 },
    Tri { a: Vec3, b: Vec3, c: Vec3 },
}
#[derive(Clone, Copy)]
pub(crate) struct Prim {
    pub(crate) shape: Shape,
    pub(crate) mat: usize,
}
pub(crate) struct Plane {
    pub(crate) n: Vec3,
    pub(crate) k: f64, // n . p = k
    pub(crate) mat: usize,
}
pub(crate) enum Light {
    Point {
        pos: Vec3,
        color: Vec3,
    },
    /// parallelogram corner + u + v, emitting `color` (radiant intensity folded in), sampled uniformly
    Area {
        corner: Vec3,
        u: Vec3,
        v: Vec3,
        color: Vec3,
    },
}
#[derive(Clone, Copy)]
pub(crate) enum Env {
    Sky,
    Uniform(Vec3),
    Black,
}
impl Env {
    pub(crate) fn radiance(&self, d: Vec3) -> Vec3 {
        match self {
            Env::Sky => {
                let t = 0.5 * (d.y + 1.0);
                v3(1.0, 1.0, 1.0) * (1.0 - t) + v3(0.45, 0.65, 1.0) * t
            }
            Env::Uniform(c) => *c,
            Env::Black => Vec3::ZERO,
        }
    }
}

pub(crate) fn hit_sphere(r: &Ray, c: Vec3, rad: f64, tmin: f64, tmax: f64) -> Option<f64> {
    let oc = r.o - c;
    let hb = oc.dot(r.d);
    // `hb * hb - (oc.oc - rad^2)` subtracts two huge numbers when the origin is far away, and keeps only noise.
    // The part of `oc` at right angles to the ray stays small.
    let side = oc - r.d * hb;
    let disc = rad * rad - side.dot(side);
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    [-hb - sq, -hb + sq]
        .into_iter()
        .find(|&t| t > tmin && t < tmax)
}
pub(crate) fn hit_tri(r: &Ray, a: Vec3, b: Vec3, c: Vec3, tmin: f64, tmax: f64) -> Option<f64> {
    let (e1, e2) = (b - a, c - a);
    let p = r.d.cross(e2);
    let det = e1.dot(p);
    // Compared with the sizes that went in: an absolute limit would make every tiny triangle invisible.
    if det * det <= 1e-24 * e1.dot(e1) * e2.dot(e2) * r.d.dot(r.d) {
        return None;
    }
    let inv = 1.0 / det;
    let s = r.o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = r.d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    if t > tmin && t < tmax { Some(t) } else { None }
}
impl Prim {
    pub(crate) fn intersect(&self, r: &Ray, tmin: f64, tmax: f64) -> Option<f64> {
        if COUNTING.load(Ordering::Relaxed) {
            PRIM_TESTS.fetch_add(1, Ordering::Relaxed);
        }
        match self.shape {
            Shape::Sphere { c, r: rad } => hit_sphere(r, c, rad, tmin, tmax),
            Shape::Tri { a, b, c } => hit_tri(r, a, b, c, tmin, tmax),
        }
    }
    pub(crate) fn bounds(&self) -> (Vec3, Vec3) {
        let pad = v3(1e-6, 1e-6, 1e-6);
        match self.shape {
            Shape::Sphere { c, r } => {
                let r = r.abs(); // a negative radius is the same surface with the normal pointing inward
                (c - v3(r, r, r) - pad, c + v3(r, r, r) + pad)
            }
            Shape::Tri { a, b, c } => (a.min(b).min(c) - pad, a.max(b).max(c) + pad),
        }
    }
    pub(crate) fn normal_at(&self, p: Vec3) -> Vec3 {
        match self.shape {
            Shape::Sphere { c, r } => (p - c) / r,
            Shape::Tri { a, b, c } => (b - a).cross(c - a).norm(),
        }
    }
}

/// Off except while section 6 counts, so that rendering threads do not fight over one counter.
pub(crate) static COUNTING: AtomicBool = AtomicBool::new(false);
/// How many ray-primitive tests have run. A count is the same on every machine; a stopwatch is not.
pub(crate) static PRIM_TESTS: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_inside_a_sphere_the_far_side_is_hit() {
        let r = Ray {
            o: Vec3::ZERO,
            d: v3(1.0, 0.0, 0.0),
        };
        assert_eq!(hit_sphere(&r, Vec3::ZERO, 1.0, 1e-4, 1e30), Some(1.0));
        assert_eq!(
            hit_sphere(&r, Vec3::ZERO, 1.0, 1e-4, 0.5),
            None,
            "beyond tmax"
        );
    }

    #[test]
    fn a_ray_just_outside_a_triangle_misses_it() {
        let (a, b, c) = (Vec3::ZERO, v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0));
        let at = |x, y| Ray {
            o: v3(x, y, 1.0),
            d: v3(0.0, 0.0, -1.0),
        };
        assert_eq!(hit_tri(&at(0.25, 0.25), a, b, c, 1e-4, 10.0), Some(1.0));
        assert_eq!(hit_tri(&at(0.6, 0.6), a, b, c, 1e-4, 10.0), None);
    }

    #[test]
    fn a_sphere_normal_points_outward_and_has_unit_length() {
        let p = Prim {
            shape: Shape::Sphere {
                c: v3(1.0, 2.0, 3.0),
                r: 2.0,
            },
            mat: 0,
        };
        assert!(
            p.normal_at(v3(1.0, 4.0, 3.0))
                .near(v3(0.0, 1.0, 0.0), 1e-12)
        );
        let (lo, hi) = p.bounds();
        assert!(lo.near(v3(-1.0, 0.0, 1.0), 1e-5) && hi.near(v3(3.0, 4.0, 5.0), 1e-5));
    }
}
