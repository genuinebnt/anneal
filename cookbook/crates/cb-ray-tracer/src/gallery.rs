//! The gallery: three final images written as PNG files, and an ASCII preview of the Cornell box. The folder is
//! `$COOKBOOK_GALLERY`, or `cookbook_gallery` in the system's temp folder.

use std::time::Instant;

use crate::corpus::{base_cfg, cornell_scene, glass_scene, whitted_scene};
use crate::image::{all_finite, ascii_preview, save_png};
use crate::integrators::{Cfg, Mode};
use crate::math::v3;
use crate::render::render;

/// Section 7: renders the Whitted showcase, the glass and mirror scene and the path-traced Cornell box, saves each
/// as a PNG and prints the preview.
pub fn render_gallery() {
    let (sc3, cam3) = whitted_scene(3);
    let (cs, ccam) = cornell_scene(v3(12.0, 11.0, 9.0));
    let (w, h) = (320, 240);
    let t0 = Instant::now();
    let fb = render(
        &sc3,
        &cam3,
        &Cfg {
            seed: 1,
            area_samples: 12,
            ..base_cfg(w, h, Mode::Whitted, 9)
        },
    );
    assert!(all_finite(&fb));
    save_png("c12_whitted.png", w, h, &fb);
    let (gs, gcam) = glass_scene();
    let fb2 = render(
        &gs,
        &gcam,
        &Cfg {
            seed: 2,
            area_samples: 12,
            max_depth: 8,
            ..base_cfg(w, h, Mode::Whitted, 16)
        },
    );
    assert!(all_finite(&fb2));
    save_png("c12_glass_mirror.png", w, h, &fb2);
    let (cw, ch) = (160, 160);
    let fb3 = render(
        &cs,
        &ccam,
        &Cfg {
            seed: 3,
            ..base_cfg(cw, ch, Mode::Path, 256)
        },
    );
    assert!(all_finite(&fb3));
    save_png("c12_cornell_path.png", cw, ch, &fb3);
    println!(
        "final images rendered in {:.2}s",
        t0.elapsed().as_secs_f64()
    );
    print!("{}", ascii_preview(&fb3, cw, ch, 56, 24));
}
