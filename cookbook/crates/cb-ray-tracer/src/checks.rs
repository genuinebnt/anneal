//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all before it
//! renders the gallery. Each panics with a message that says what went wrong.

use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::bvh::Bvh;
use crate::camera::Camera;
use crate::corpus::{base_cfg, cornell_scene, whitted_scene};
use crate::image::{all_finite, encode_png, rmse};
use crate::integrators::{Cfg, Mode, checker_albedo, whitted};
use crate::math::{Rng, Vec3, schlick, v3};
use crate::render::render;
use crate::scene::Scene;
use crate::shapes::{
    COUNTING, Env, Light, Material, PRIM_TESTS, Plane, Prim, Ray, Shape, hit_sphere, hit_tri,
};

/// One deterministic check for each bug this file once had.
pub fn regressions() {
    // Just before total internal reflection almost everything must be reflected, not 4 percent.
    let critical = (1.0f64 - (1.0f64 / 1.5).powi(2)).sqrt();
    assert!(
        schlick(critical + 1e-9, 1.5, 1.0) > 0.99,
        "Schlick from the dense side"
    );
    // ...and the same face gives the same share from both sides.
    let (cos_out, sin_in) = (0.6f64, 0.8 / 1.5);
    let cos_in = (1.0f64 - sin_in * sin_in).sqrt();
    assert!((schlick(cos_out, 1.0, 1.5) - schlick(cos_in, 1.5, 1.0)).abs() < 1e-12);

    // A ray passing 1.5 from the centre of a unit sphere, from 1e8 away, misses it.
    let far = |x: f64| Ray {
        o: v3(x, 0.0, 1e8),
        d: v3(0.0, 0.0, -1.0),
    };
    assert!(
        hit_sphere(&far(1.5), Vec3::ZERO, 1.0, 1e-4, 1e30).is_none(),
        "far sphere, miss"
    );
    let t = hit_sphere(&far(0.6), Vec3::ZERO, 1.0, 1e-4, 1e30).expect("far sphere, hit");
    assert!((t - (1e8 - 0.8)).abs() < 1e-6, "far sphere, distance {t}");

    // A triangle with sides of 1e-8 is still a triangle.
    let e = 1e-8;
    let down = Ray {
        o: v3(e * 0.2, e * 0.2, 1.0),
        d: v3(0.0, 0.0, -1.0),
    };
    assert!(
        hit_tri(
            &down,
            Vec3::ZERO,
            v3(e, 0.0, 0.0),
            v3(0.0, e, 0.0),
            1e-4,
            10.0
        )
        .is_some(),
        "tiny triangle"
    );

    // Spheres with a negative radius: the BVH and brute force must agree.
    let mut s = Scene::new(vec![Material::Lambert(Vec3::ONE)], Env::Black);
    let mut g = Rng(5);
    let spot = |g: &mut Rng| {
        v3(
            g.f() * 40.0 - 20.0,
            g.f() * 40.0 - 20.0,
            g.f() * 40.0 - 20.0,
        )
    };
    for _ in 0..200 {
        let c = spot(&mut g);
        s.prims.push(Prim {
            shape: Shape::Sphere { c, r: -1.5 },
            mat: 0,
        });
    }
    s.finish();
    for _ in 0..500 {
        let o = (spot(&mut g)).norm() * 60.0;
        let r = Ray {
            o,
            d: (spot(&mut g) - o).norm(),
        };
        assert!(
            s.closest(&r, 1e-4, 1e30, true, false) == s.closest(&r, 1e-4, 1e30, false, false),
            "negative radius: BVH differs from brute force"
        );
    }

    // A NaN coordinate must not panic the build.
    let odd: Vec<Prim> = (0..8)
        .map(|i| {
            let x = if i == 3 { f64::NAN } else { i as f64 };
            Prim {
                shape: Shape::Sphere {
                    c: v3(x, 0.0, 0.0),
                    r: 0.1,
                },
                mat: 0,
            }
        })
        .collect();
    assert_eq!(Bvh::build(&odd).order.len(), 8);

    // A camera looking straight down works.
    let down = Camera::new(v3(0.0, 5.0, 0.0), Vec3::ZERO, 40.0, 1.0, 0.0, 5.0);
    let d = down.ray(0.5, 0.5, &mut Rng(1)).d;
    assert!(
        d.near(v3(0.0, -1.0, 0.0), 1e-12),
        "straight-down camera, got {d:?}"
    );

    // The checkerboard does not overflow, however far the point is. This needs overflow checks (a debug build, or the
    // second run in `check.sh`): with wrapping arithmetic the old sum happened to keep the right parity.
    for far in [1e19, -1e19, f64::INFINITY] {
        checker_albedo(Vec3::ZERO, Vec3::ONE, 1.0, v3(far, 0.0, far));
    }

    // A lamp exactly on the shaded point adds nothing, and certainly not NaN.
    let mut s = Scene::new(vec![Material::Lambert(Vec3::ONE)], Env::Black);
    s.planes.push(Plane {
        n: v3(0.0, 1.0, 0.0),
        k: 0.0,
        mat: 0,
    });
    s.lights.push(Light::Point {
        pos: Vec3::ZERO,
        color: Vec3::ONE,
    });
    s.finish();
    let down = Ray {
        o: v3(0.0, 1.0, 0.0),
        d: v3(0.0, -1.0, 0.0),
    };
    let c = whitted(&s, &down, 3, &mut Rng(1), &base_cfg(1, 1, Mode::Whitted, 1));
    assert!(c.is_finite(), "lamp on the surface gave {c:?}");

    // Empty pictures render as empty instead of panicking; the PNG writer refuses them.
    let (sc, cam) = whitted_scene(0);
    assert!(render(&sc, &cam, &base_cfg(0, 4, Mode::Whitted, 1)).is_empty());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let refused = |w: usize, h: usize, rgb: &[u8]| {
        std::panic::catch_unwind(|| encode_png(w, h, rgb)).is_err()
    };
    let results = [refused(4, 0, &[]), refused(2, 2, &[0; 3])];
    std::panic::set_hook(hook);
    assert_eq!(
        results,
        [true, true],
        "encode_png must refuse h = 0 and short data"
    );
}

/// Section 1: every primitive sits in exactly one BVH leaf, and the BVH image is pixel-identical to brute force, for
/// Whitted and for path tracing.
pub fn check_bvh_matches_brute_force() {
    let (sc3, cam3) = whitted_scene(3);
    assert_eq!(sc3.bvh.order.len(), sc3.prims.len());
    let mut seen = vec![false; sc3.prims.len()];
    for &i in &sc3.bvh.order {
        assert!(
            !std::mem::replace(&mut seen[i as usize], true),
            "each primitive in exactly one leaf"
        );
    }
    println!(
        "BVH: {} prims, {} nodes, depth {}",
        sc3.prims.len(),
        sc3.bvh.nodes.len(),
        sc3.bvh.max_depth()
    );
    let mut c96 = base_cfg(96, 64, Mode::Whitted, 2);
    c96.threads = 4;
    let img_bvh = render(&sc3, &cam3, &c96);
    c96.use_bvh = false;
    let img_brute = render(&sc3, &cam3, &c96);
    assert!(
        img_bvh == img_brute,
        "BVH image must be pixel-identical to brute force (Whitted 96x64)"
    );
    assert!(all_finite(&img_bvh));
    let (cb, camb) = cornell_scene(v3(12.0, 11.0, 9.0));
    let mut cpath = base_cfg(48, 48, Mode::Path, 4);
    let a = render(&cb, &camb, &cpath);
    cpath.use_bvh = false;
    let b = render(&cb, &camb, &cpath);
    assert!(a == b, "BVH == brute force for path tracing too");
    println!("BVH image == brute-force image (Whitted 96x64 at 2 spp, path 48x48 at 4 spp)");
}

/// Section 2: the thread count does not change a single pixel.
pub fn check_thread_count_independence() {
    let (sc3, cam3) = whitted_scene(3);
    let (cb, camb) = cornell_scene(v3(12.0, 11.0, 9.0));
    let mut ct = base_cfg(96, 64, Mode::Whitted, 4);
    ct.threads = 1;
    let one = render(&sc3, &cam3, &ct);
    ct.threads = 4;
    let four = render(&sc3, &cam3, &ct);
    assert!(
        one == four,
        "1 thread and 4 threads must give identical pixels"
    );
    let mut ctp = base_cfg(32, 32, Mode::Path, 8);
    ctp.threads = 1;
    let p1 = render(&cb, &camb, &ctp);
    ctp.threads = 7;
    assert!(p1 == render(&cb, &camb, &ctp));
    println!("1-thread == 4-thread render (Whitted) and 1 == 7 threads (path)");
}

/// Section 3: pixels whose colour is known: the red sphere, a mirror showing an emitter, a hard shadow, and thin-lens
/// rays that meet on the focus plane.
pub fn check_known_pixels() {
    let (sc3, cam3) = whitted_scene(3);
    let mut cc = base_cfg(33, 25, Mode::Whitted, 1);
    cc.jitter = false;
    cc.threads = 1;
    let img = render(&sc3, &cam3, &cc);
    let centre = img[12 * 33 + 16];
    println!(
        "centre pixel (red diffuse sphere): rgb = ({:.3}, {:.3}, {:.3})",
        centre.x, centre.y, centre.z
    );
    assert!(
        centre.x > 2.0 * centre.y && centre.x > 2.0 * centre.z && centre.x > 0.1,
        "centre must be predominantly red"
    );

    // mirror: camera at the origin looks down -z at a mirror sphere; the reflection goes straight back to a green emitter
    let mut ms = Scene::new(
        vec![
            Material::Mirror(v3(0.9, 0.9, 0.9)),
            Material::Emissive(v3(0.0, 1.0, 0.0)),
        ],
        Env::Sky,
    );
    ms.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.0, 0.0, -5.0),
            r: 1.0,
        },
        mat: 0,
    });
    ms.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.0, 0.0, 5.0),
            r: 1.0,
        },
        mat: 1,
    });
    ms.finish();
    let mcam = Camera::new(Vec3::ZERO, v3(0.0, 0.0, -1.0), 30.0, 1.0, 0.0, 5.0);
    let mimg = render(&ms, &mcam, &Cfg { w: 21, h: 21, ..cc });
    let mp = mimg[10 * 21 + 10];
    assert!(
        mp.near(v3(0.0, 0.9, 0.0), 1e-9),
        "mirror centre pixel must be 0.9 * emitter green, got {mp:?}"
    );
    let corner = mimg[0];
    assert!(
        corner.z > 0.5 && corner.y > 0.5,
        "off the mirror we see the sky, got {corner:?}"
    );
    println!(
        "mirror pixel shows the reflected emitter: ({:.2}, {:.2}, {:.2})",
        mp.x, mp.y, mp.z
    );

    // hard shadow: a point on the floor behind the sphere (as seen from the light) vs an unshadowed floor point
    let mut ss = Scene::new(vec![Material::Lambert(v3(0.8, 0.8, 0.8))], Env::Sky);
    ss.planes.push(Plane {
        n: v3(0.0, 1.0, 0.0),
        k: 0.0,
        mat: 0,
    });
    ss.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.0, 1.0, 0.0),
            r: 1.0,
        },
        mat: 0,
    });
    ss.lights.push(Light::Point {
        pos: v3(3.0, 4.0, 0.0),
        color: v3(40.0, 40.0, 40.0),
    });
    ss.finish();
    let sh_cfg = Cfg { threads: 1, ..cc };
    let mut rng = Rng(1);
    let look = |from: Vec3, to: Vec3, rng: &mut Rng| {
        whitted(
            &ss,
            &Ray {
                o: from,
                d: (to - from).norm(),
            },
            3,
            rng,
            &sh_cfg,
        )
    };
    let in_shadow = look(v3(-1.0, 6.0, 6.0), v3(-1.0, 0.0, 0.0), &mut rng);
    let lit = look(v3(-1.0, 6.0, 6.0), v3(1.5, 0.0, 0.0), &mut rng);
    println!(
        "floor luminance: shadow {:.4} vs lit {:.4}",
        in_shadow.lum(),
        lit.lum()
    );
    assert!(
        in_shadow.lum() < 0.2 * lit.lum() && in_shadow.lum() > 0.0,
        "ambient only in shadow"
    );

    // thin lens: every lens sample passes through the same point on the focus plane
    let dof = Camera::new(v3(0.0, 1.0, 5.0), Vec3::ZERO, 40.0, 1.5, 0.5, 4.0);
    let pin = Camera {
        aperture: 0.0,
        ..Camera::new(v3(0.0, 1.0, 5.0), Vec3::ZERO, 40.0, 1.5, 0.0, 4.0)
    };
    let mut rr = Rng(9);
    let (s_, t_) = (0.3, 0.6);
    let r0 = pin.ray(s_, t_, &mut rr);
    let focus_pt = r0.o + r0.d * (4.0 / r0.d.dot(pin.fwd));
    for _ in 0..50 {
        let r = dof.ray(s_, t_, &mut rr);
        let p = r.o + r.d * (4.0 / r.d.dot(dof.fwd));
        assert!(
            p.near(focus_pt, 1e-9),
            "lens rays converge on the focus plane"
        );
    }
    println!("thin-lens rays converge at the focus point");
}

/// Section 4: the white furnace. A closed lossless object inside uniform light 1 must look exactly 1.
pub fn check_white_furnace() {
    let furnace = |mat: Material| -> (f64, f64) {
        let mut s = Scene::new(vec![mat], Env::Uniform(Vec3::ONE));
        s.prims.push(Prim {
            shape: Shape::Sphere {
                c: v3(0.0, 0.0, -4.0),
                r: 1.0,
            },
            mat: 0,
        });
        s.finish();
        let cam = Camera::new(Vec3::ZERO, v3(0.0, 0.0, -1.0), 20.0, 1.0, 0.0, 4.0);
        let cfg = Cfg {
            max_depth: 64,
            seed: 7,
            ..base_cfg(24, 24, Mode::Path, 64)
        };
        let fb = render(&s, &cam, &cfg);
        assert!(all_finite(&fb));
        let m = fb.iter().map(|c| c.x).sum::<f64>() / fb.len() as f64;
        let worst = fb.iter().map(|c| (c.x - m).abs()).fold(0.0, f64::max);
        (m, worst)
    };
    let (m1, dev1) = furnace(Material::Lambert(Vec3::ONE));
    assert!(
        (m1 - 1.0).abs() < 1e-9,
        "albedo-1 diffuse sphere is invisible in a white furnace: {m1}"
    );
    let (m2, dev2) = furnace(Material::Glass(1.5, Vec3::ZERO));
    assert!(
        (m2 - 1.0).abs() < 0.01,
        "lossless glass conserves energy: {m2}"
    );
    let (m3, _) = furnace(Material::Lambert(v3(0.5, 0.5, 0.5)));
    assert!(
        (m3 - 0.5).abs() < 0.02,
        "albedo-0.5 sphere fills the frame and returns exactly its albedo: {m3}"
    );
    let (m4, _) = furnace(Material::Mirror(Vec3::ONE));
    assert!((m4 - 1.0).abs() < 1e-9);
    println!(
        "white furnace: diffuse(1) mean {m1:.6} (max dev {dev1:.1e}), glass mean {m2:.4} (max dev {dev2:.3}), mirror {m4:.6}"
    );
}

/// Section 5: the path tracer's error against a 1024-sample reference falls as the samples grow.
pub fn check_convergence() {
    let (cs, ccam) = cornell_scene(v3(12.0, 11.0, 9.0));
    let (rw, rh) = (40, 40);
    let reference = render(
        &cs,
        &ccam,
        &Cfg {
            seed: 999,
            ..base_cfg(rw, rh, Mode::Path, 1024)
        },
    );
    assert!(all_finite(&reference));
    let mut errs = vec![];
    for spp in [1usize, 4, 16, 64] {
        let fb = render(
            &cs,
            &ccam,
            &Cfg {
                seed: 31337,
                ..base_cfg(rw, rh, Mode::Path, spp)
            },
        );
        assert!(all_finite(&fb));
        errs.push((spp, rmse(&fb, &reference)));
    }
    for (spp, e) in &errs {
        println!(
            "path tracer {spp:>3} spp: RMSE vs 1024 spp = {e:.4}   (RMSE * sqrt(spp) = {:.3})",
            e * (*spp as f64).sqrt()
        );
    }
    assert!(
        errs.windows(2).all(|w| w[1].1 < w[0].1),
        "RMSE must fall as samples grow: {errs:?}"
    );
    assert!(
        errs[0].1 / errs[3].1 > 2.5,
        "1 -> 64 spp should cut the error well beyond 2.5x (ideal 8x)"
    );
}

/// Section 6: on a few thousand triangles the BVH tests at most a twentieth of the primitives brute force tests.
/// The count is the same on every machine; the two times are printed only.
pub fn check_bvh_speedup() {
    let (big, bigcam) = whitted_scene(4);
    let tris = big
        .prims
        .iter()
        .filter(|p| matches!(p.shape, Shape::Tri { .. }))
        .count();
    let mut sp = base_cfg(64, 48, Mode::Whitted, 1);
    sp.threads = 1;
    let counted = |cfg: &Cfg| {
        PRIM_TESTS.store(0, Ordering::Relaxed);
        COUNTING.store(true, Ordering::Relaxed);
        let t0 = Instant::now();
        let img = render(&big, &bigcam, cfg);
        let secs = t0.elapsed().as_secs_f64();
        COUNTING.store(false, Ordering::Relaxed);
        (img, PRIM_TESTS.load(Ordering::Relaxed), secs)
    };
    let (fast, n_bvh, t_bvh) = counted(&sp);
    sp.use_bvh = false;
    let (slow, n_brute, t_brute) = counted(&sp);
    assert!(fast == slow);
    println!(
        "BVH on {tris} triangles (64x48, 1 thread): {n_brute} primitive tests brute force, {n_bvh} with the BVH ({t_brute:.3}s and {t_bvh:.3}s)"
    );
    assert!(
        n_bvh * 20 < n_brute,
        "the BVH must test at most a twentieth of the primitives: {n_bvh} of {n_brute}"
    );
}
