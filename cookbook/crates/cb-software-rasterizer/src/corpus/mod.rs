//! What the checks and the demo draw: the standard camera, the default settings and background, a receding textured
//! plane, flat test triangles, the two checker textures, and the seeded generator.

use crate::math::{M4, V3, identity, look_at, perspective};
use crate::pipeline::{Camera, Frame, Material, Settings, Shading, Vertex};
use crate::texture::{Filter, Texture, Wrap};

pub(crate) fn std_camera(w: usize, h: usize, eye: V3) -> Camera {
    Camera {
        view: look_at(eye, [0., 0., 0.], [0., 1., 0.]),
        proj: perspective(0.9, w as f32 / h as f32, 0.1, 100.0),
        eye,
    }
}
pub(crate) const SET: Settings = Settings {
    cull: true,
    perspective: true,
    wire: false,
};
pub(crate) const BG: V3 = [0.006, 0.008, 0.015];

pub(crate) fn blit(
    dst: &mut [u8],
    dw: usize,
    src: &[u8],
    sw: usize,
    sh: usize,
    ox: usize,
    oy: usize,
) {
    for y in 0..sh {
        let (d, s) = (((oy + y) * dw + ox) * 3, y * sw * 3);
        dst[d..d + sw * 3].copy_from_slice(&src[s..s + sw * 3]);
    }
}

pub(crate) fn render_plane(w: usize, h: usize, perspective: bool, tex: &Texture) -> Frame {
    let mut f = Frame::new(w, h, BG);
    let cam = Camera {
        view: look_at([0., 0.6, 0.], [0., 0.2, -10.], [0., 1., 0.]),
        proj: perspective_fn(w, h),
        eye: [0., 0.6, 0.],
    };
    let q = |x: f32, z: f32, u: f32, v: f32| Vertex {
        pos: [x, 0.0, z],
        nrm: [0., 1., 0.],
        uv: [u, v],
    };
    let (near, far) = (-1.0, -40.0);
    let vs = [
        q(-3., near, 0., 0.),
        q(3., near, 4., 0.),
        q(3., far, 4., 4.),
        q(-3., far, 0., 4.),
    ];
    let mat = Material {
        base: [1.0; 3],
        tex: Some(tex),
        filter: Filter::Nearest,
        wrap: Wrap::Repeat,
        shading: Shading::Gouraud,
    };
    let set = Settings {
        cull: false,
        perspective,
        wire: false,
    };
    f.draw(&cam, &identity(), [vs[0], vs[1], vs[2]], &mat, set);
    f.draw(&cam, &identity(), [vs[0], vs[2], vs[3]], &mat, set);
    f
}
fn perspective_fn(w: usize, h: usize) -> M4 {
    perspective(1.0, w as f32 / h as f32, 0.1, 100.0)
}

pub(crate) fn flat_tri(z: f32, x: f32, col: V3) -> ([Vertex; 3], Material<'static>) {
    let v = |px: f32, py: f32| Vertex {
        pos: [px + x, py, z],
        nrm: [0., 0., 1.],
        uv: [0., 0.],
    };
    (
        [v(-1., -1.), v(1., -1.), v(0., 1.2)],
        Material {
            base: col,
            tex: None,
            filter: Filter::Nearest,
            wrap: Wrap::Repeat,
            shading: Shading::Flat,
        },
    )
}

/// The receding plane `render_plane` is drawn at in the checks, and blitted at in the comparison sheet.
pub(crate) const PLANE: (usize, usize) = (200, 150);

/// The 64x64 checker the texture checks and the receding plane use.
pub(crate) fn plane_texture() -> Texture {
    Texture::checker(64, 8, [0.95, 0.9, 0.8], [0.15, 0.25, 0.55])
}

/// The 64x64 checker of the main scene.
pub(crate) fn scene_texture() -> Texture {
    Texture::checker(64, 8, [0.95, 0.85, 0.5], [0.2, 0.3, 0.6])
}

/// The textured Phong material of the main scene: bilinear, repeating.
pub(crate) fn textured_phong(tex: &Texture) -> Material<'_> {
    Material {
        base: [1.0; 3],
        tex: Some(tex),
        filter: Filter::Bilinear,
        wrap: Wrap::Repeat,
        shading: Shading::Phong,
    }
}

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}
