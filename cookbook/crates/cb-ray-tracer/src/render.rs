//! Rendering a picture: jittered supersampling inside each pixel, and bands of rows pulled from a shared queue by
//! scoped threads. Every pixel has its own random stream, so the image is bit-identical for any thread count.

use std::sync::Mutex;

use crate::camera::Camera;
use crate::integrators::{Cfg, Mode, path, whitted};
use crate::math::{Rng, Vec3};
use crate::scene::Scene;

fn render_pixel(sc: &Scene, cam: &Camera, cfg: &Cfg, x: usize, y: usize) -> Vec3 {
    let mut rng = Rng::for_pixel(cfg.seed, x, y);
    let n = (cfg.spp as f64).sqrt().round() as usize;
    let strat = n * n == cfg.spp;
    let mut sum = Vec3::ZERO;
    for s in 0..cfg.spp {
        // jittered supersampling: one random point inside each cell of an n x n grid (or fully random if spp is no square)
        let (jx, jy) = if !cfg.jitter {
            (0.5, 0.5)
        } else if strat {
            (
                ((s % n) as f64 + rng.f()) / n as f64,
                ((s / n) as f64 + rng.f()) / n as f64,
            )
        } else {
            (rng.f(), rng.f())
        };
        let ray = cam.ray(
            (x as f64 + jx) / cfg.w as f64,
            (y as f64 + jy) / cfg.h as f64,
            &mut rng,
        );
        sum += match cfg.mode {
            Mode::Whitted => whitted(sc, &ray, cfg.max_depth, &mut rng, cfg),
            Mode::Path => path(sc, ray, &mut rng, cfg),
        };
    }
    sum / cfg.spp as f64
}

/// Renders in bands pulled from a shared queue by `cfg.threads` scoped threads. Every pixel has its own RNG stream, so the
/// output is bit-identical for any thread count.
pub(crate) fn render(sc: &Scene, cam: &Camera, cfg: &Cfg) -> Vec<Vec3> {
    let mut fb = vec![Vec3::ZERO; cfg.w * cfg.h];
    if fb.is_empty() {
        return fb; // chunks_mut(0) would panic
    }
    assert!(cfg.spp > 0, "at least one sample per pixel");
    let band = 4;
    let queue = Mutex::new(fb.chunks_mut(cfg.w * band).enumerate());
    std::thread::scope(|s| {
        for _ in 0..cfg.threads.max(1) {
            s.spawn(|| {
                loop {
                    let item = queue.lock().unwrap().next();
                    let Some((bi, chunk)) = item else { break };
                    for (k, px) in chunk.iter_mut().enumerate() {
                        let (x, y) = (k % cfg.w, bi * band + k / cfg.w);
                        *px = render_pixel(sc, cam, cfg, x, y);
                    }
                }
            });
        }
    });
    fb
}
