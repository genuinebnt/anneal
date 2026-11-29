//! The two integrators. `whitted` recurses into mirrors and glass and sends shadow rays to every light.
//! `path` is a unidirectional path tracer: cosine-weighted bounces, Fresnel-weighted choices at glass and
//! Russian roulette after three bounces.

use crate::math::{Rng, Vec3, cosine_dir, refract, schlick};
use crate::scene::Scene;
use crate::shapes::{Light, Material, Ray};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Mode {
    Whitted,
    Path,
}
#[derive(Clone, Copy)]
pub(crate) struct Cfg {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) spp: usize,
    pub(crate) mode: Mode,
    pub(crate) use_bvh: bool,
    pub(crate) threads: usize,
    pub(crate) seed: u64,
    pub(crate) jitter: bool,
    pub(crate) max_depth: u32,
    pub(crate) area_samples: usize,
}

pub(crate) fn checker_albedo(a: Vec3, b: Vec3, scale: f64, p: Vec3) -> Vec3 {
    // `as` stops at the ends of i64, so adding the two cells first can overflow. Take each parity on its own.
    let parity = |v: f64| ((v * scale).floor() as i64).rem_euclid(2);
    if parity(p.x) == parity(p.z) { a } else { b }
}
fn diffuse_albedo(m: &Material, p: Vec3) -> Option<Vec3> {
    match *m {
        Material::Lambert(a) | Material::Blinn(a, _, _) => Some(a),
        Material::Checker(a, b, s) => Some(checker_albedo(a, b, s, p)),
        _ => None,
    }
}

/// Whitted-style recursive shading.
pub(crate) fn whitted(sc: &Scene, r: &Ray, depth: u32, rng: &mut Rng, cfg: &Cfg) -> Vec3 {
    let Some(h) = sc.intersect(r, 1e-4, f64::INFINITY, cfg.use_bvh) else {
        return sc.env.radiance(r.d);
    };
    let front = r.d.dot(h.n) < 0.0;
    let n = if front { h.n } else { -h.n };
    let mat = sc.mats[h.mat];
    match mat {
        Material::Emissive(e) => e,
        Material::Mirror(tint) => {
            if depth == 0 {
                return Vec3::ZERO;
            }
            tint.mulv(whitted(
                sc,
                &Ray {
                    o: h.p + n * 1e-6,
                    d: r.d.reflect(n),
                },
                depth - 1,
                rng,
                cfg,
            ))
        }
        Material::Glass(ior, absorb) => {
            if depth == 0 {
                return Vec3::ZERO;
            }
            let (n1, n2) = if front { (1.0, ior) } else { (ior, 1.0) };
            let cos_i = -r.d.dot(n);
            let refl = whitted(
                sc,
                &Ray {
                    o: h.p + n * 1e-6,
                    d: r.d.reflect(n),
                },
                depth - 1,
                rng,
                cfg,
            );
            let col = match refract(r.d, n, n1 / n2) {
                None => refl, // total internal reflection
                Some(td) => {
                    let f = schlick(cos_i, n1, n2);
                    let tr = whitted(
                        sc,
                        &Ray {
                            o: h.p - n * 1e-6,
                            d: td,
                        },
                        depth - 1,
                        rng,
                        cfg,
                    );
                    refl * f + tr * (1.0 - f)
                }
            };
            // light that arrived along this segment travelled through glass if we are inside
            if front {
                col
            } else {
                col.mulv((-absorb * h.t).exp())
            }
        }
        _ => {
            let albedo = diffuse_albedo(&mat, h.p).unwrap();
            let (ks, shin) = if let Material::Blinn(_, ks, s) = mat {
                (ks, s)
            } else {
                (0.0, 1.0)
            };
            let view = -r.d;
            let mut col = albedo * 0.04; // tiny ambient so shadows are not pure black
            for light in &sc.lights {
                let samples = match light {
                    Light::Point { .. } => 1,
                    Light::Area { .. } => cfg.area_samples.max(1),
                };
                let mut acc = Vec3::ZERO;
                for _ in 0..samples {
                    let (lp, lc) = match *light {
                        Light::Point { pos, color } => (pos, color),
                        Light::Area {
                            corner,
                            u,
                            v,
                            color,
                        } => (corner + u * rng.f() + v * rng.f(), color),
                    };
                    let to = lp - h.p;
                    let dist = to.length();
                    let l = to / dist;
                    let ndl = n.dot(l);
                    // A lamp exactly on the point gives 0 / 0: NaN fails every comparison, so ask for it by name.
                    if ndl.is_nan() || ndl <= 0.0 {
                        continue;
                    }
                    let origin = h.p + n * 1e-4;
                    if sc.occluded(&Ray { o: origin, d: l }, dist - 1e-3, cfg.use_bvh) {
                        continue; // hard shadow ray (soft overall for area lights because each sample differs)
                    }
                    let atten = 1.0 / (dist * dist);
                    let hv = (l + view).norm();
                    let spec = if ks > 0.0 {
                        ks * n.dot(hv).max(0.0).powf(shin)
                    } else {
                        0.0
                    };
                    acc += lc.mulv(albedo * ndl + Vec3::ONE * spec) * atten;
                }
                col += acc / samples as f64;
            }
            col
        }
    }
}

/// Unidirectional path tracer: returns an unbiased estimate of the radiance along `r`.
pub(crate) fn path(sc: &Scene, mut r: Ray, rng: &mut Rng, cfg: &Cfg) -> Vec3 {
    let (mut l, mut thr) = (Vec3::ZERO, Vec3::ONE);
    for depth in 0..cfg.max_depth {
        let Some(h) = sc.intersect(&r, 1e-4, f64::INFINITY, cfg.use_bvh) else {
            l += thr.mulv(sc.env.radiance(r.d));
            break;
        };
        let front = r.d.dot(h.n) < 0.0;
        let n = if front { h.n } else { -h.n };
        let mat = sc.mats[h.mat];
        match mat {
            Material::Emissive(e) => {
                l += thr.mulv(e);
                break;
            }
            Material::Mirror(tint) => {
                thr = thr.mulv(tint);
                r = Ray {
                    o: h.p + n * 1e-6,
                    d: r.d.reflect(n),
                };
            }
            Material::Glass(ior, absorb) => {
                if !front {
                    thr = thr.mulv((-absorb * h.t).exp());
                }
                let (n1, n2) = if front { (1.0, ior) } else { (ior, 1.0) };
                let cos_i = -r.d.dot(n);
                match refract(r.d, n, n1 / n2) {
                    Some(td) if rng.f() >= schlick(cos_i, n1, n2) => {
                        r = Ray {
                            o: h.p - n * 1e-6,
                            d: td,
                        }
                    }
                    _ => {
                        r = Ray {
                            o: h.p + n * 1e-6,
                            d: r.d.reflect(n),
                        }
                    } // reflect w.p. R (or TIR); the weight is 1
                }
            }
            _ => {
                // Lambert (also used for checker and the diffuse part of Blinn): pdf cancels cos/pi, weight = albedo
                thr = thr.mulv(diffuse_albedo(&mat, h.p).unwrap());
                r = Ray {
                    o: h.p + n * 1e-6,
                    d: cosine_dir(n, rng),
                };
            }
        }
        if depth >= 3 {
            let p = thr.max_comp().clamp(0.05, 0.95);
            if rng.f() > p {
                break;
            }
            thr = thr / p;
        }
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;
    use crate::shapes::Env;

    #[test]
    fn the_checkerboard_alternates_cells() {
        let (a, b) = (Vec3::ZERO, Vec3::ONE);
        assert_eq!(checker_albedo(a, b, 1.0, v3(0.5, 0.0, 0.5)), a);
        assert_eq!(checker_albedo(a, b, 1.0, v3(1.5, 0.0, 0.5)), b);
        assert_eq!(
            checker_albedo(a, b, 1.0, v3(-0.5, 0.0, 0.5)),
            b,
            "negative cells too"
        );
    }

    #[test]
    fn a_ray_that_hits_nothing_sees_the_environment() {
        let sc = Scene::new(vec![], Env::Uniform(v3(0.25, 0.5, 1.0)));
        let cfg = Cfg {
            w: 1,
            h: 1,
            spp: 1,
            mode: Mode::Whitted,
            use_bvh: true,
            threads: 1,
            seed: 0,
            jitter: false,
            max_depth: 4,
            area_samples: 1,
        };
        let r = Ray {
            o: Vec3::ZERO,
            d: v3(0.0, 0.0, -1.0),
        };
        let mut rng = Rng(1);
        assert_eq!(whitted(&sc, &r, 4, &mut rng, &cfg), v3(0.25, 0.5, 1.0));
        assert_eq!(path(&sc, r, &mut rng, &cfg), v3(0.25, 0.5, 1.0));
    }
}
