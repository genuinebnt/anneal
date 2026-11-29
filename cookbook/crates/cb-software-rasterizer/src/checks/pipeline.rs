//! The pipeline: texture wrapping and filtering, outward winding, the z-buffer in both draw orders, culling, the near
//! plane and the frustum, perspective-correct against affine texturing, and what back-face culling saves.

use crate::corpus::{
    BG, PLANE, SET, flat_tri, plane_texture, render_plane, scene_texture, std_camera,
    textured_phong,
};
use crate::math::{identity, rot_y};
use crate::mesh::{cube, draw_mesh, uv_sphere, winding_is_outward};
use crate::pipeline::{Frame, Settings, Vertex};
use crate::texture::{Filter, Wrap};

/// Repeat and clamp wrap, and bilinear filtering at a texel centre and on a square boundary.
pub fn test_textures() {
    let tex = plane_texture();

    assert_eq!(
        tex.sample(0.3, 0.2, Filter::Nearest, Wrap::Repeat),
        tex.sample(1.3, -0.8, Filter::Nearest, Wrap::Repeat)
    );
    assert_eq!(
        tex.sample(5.0, 0.5, Filter::Nearest, Wrap::Clamp),
        tex.texel(63, 32, Wrap::Clamp)
    );
    let centre = tex.sample(0.5 / 64.0, 0.5 / 64.0, Filter::Bilinear, Wrap::Repeat);
    assert_eq!(
        centre,
        tex.texel(0, 0, Wrap::Repeat),
        "bilinear at a texel centre returns the texel"
    );
    let edge_mix = tex.sample(8.0 / 64.0, 0.5 / 64.0, Filter::Bilinear, Wrap::Repeat); // exactly on a square boundary
    let (c0, c1) = (tex.texel(7, 0, Wrap::Repeat), tex.texel(8, 0, Wrap::Repeat));
    assert!(
        (edge_mix[0] - (c0[0] + c1[0]) / 2.0).abs() < 1e-5,
        "bilinear blends the two squares 50/50"
    );
    println!("textures: repeat/clamp wrap and bilinear blend verified");
}

/// Both meshes wind so their geometric normals point outward.
pub fn test_winding() {
    assert!(winding_is_outward(&cube()) && winding_is_outward(&uv_sphere(16, 24)));
}

/// The z-buffer makes draw order irrelevant; back faces are culled; outside the frustum draws nothing; a triangle
/// crossing the near plane is clipped, not dropped.
pub fn test_depth_culling_clipping() {
    // depth test independent of draw order
    let cam = std_camera(64, 48, [0., 0., 4.]);
    let (near_t, near_m) = flat_tri(0.5, 0.0, [1.0, 0.1, 0.1]);
    let (far_t, far_m) = flat_tri(-1.0, 0.3, [0.1, 0.1, 1.0]);
    let render_order = |near_first: bool| {
        let mut f = Frame::new(64, 48, BG);
        let s = Settings { cull: false, ..SET };
        if near_first {
            f.draw(&cam, &identity(), near_t, &near_m, s);
            f.draw(&cam, &identity(), far_t, &far_m, s);
        } else {
            f.draw(&cam, &identity(), far_t, &far_m, s);
            f.draw(&cam, &identity(), near_t, &near_m, s);
        }
        f
    };
    let (a, b) = (render_order(true), render_order(false));
    assert_eq!(
        a.color, b.color,
        "draw order must not matter with a z-buffer"
    );
    let c = a.color[24 * 64 + 32];
    assert!(
        c[0] > c[2] * 3.0,
        "centre pixel shows the NEARER (red) triangle, got {c:?}"
    );
    println!(
        "z-buffer: nearer triangle wins in both draw orders (centre = {:.2},{:.2},{:.2})",
        c[0], c[1], c[2]
    );

    // culling a back-facing triangle; clipping fully outside
    let mut back = near_t;
    back.swap(1, 2);
    let mut f = Frame::new(64, 48, BG);
    f.draw(&cam, &identity(), back, &near_m, SET);
    assert!(f.color.iter().all(|&c| c == BG), "back face must be culled");
    f.draw(&cam, &identity(), near_t, &near_m, SET);
    assert!(f.color.iter().any(|&c| c != BG), "front face draws");
    let mut f = Frame::new(64, 48, BG);
    let behind = near_t.map(|v| Vertex {
        pos: [v.pos[0], v.pos[1], 9.0],
        ..v
    }); // behind the camera at z=4
    let aside = near_t.map(|v| Vertex {
        pos: [v.pos[0] + 50.0, v.pos[1], 0.0],
        ..v
    });
    f.draw(
        &cam,
        &identity(),
        behind,
        &near_m,
        Settings { cull: false, ..SET },
    );
    f.draw(
        &cam,
        &identity(),
        aside,
        &near_m,
        Settings { cull: false, ..SET },
    );
    assert!(
        f.color.iter().all(|&c| c == BG) && f.depth.iter().all(|d| d.is_infinite()),
        "outside the frustum draws nothing"
    );
    // a ground triangle crossing the near plane is clipped, not dropped
    let mut f = Frame::new(64, 48, BG);
    let g = |x: f32, z: f32| Vertex {
        pos: [x, -1.0, z],
        nrm: [0., 1., 0.],
        uv: [0., 0.],
    };
    f.draw(
        &cam,
        &identity(),
        [g(-5., 8.0), g(5., 8.0), g(0., -20.0)],
        &near_m,
        Settings { cull: false, ..SET },
    );
    let cov = f.color.iter().filter(|&&c| c != BG).count();
    assert!(
        cov > 100 && f.depth.iter().all(|&d| d <= 1.0 || d.is_infinite()),
        "near-plane clipping keeps the visible part ({cov} px)"
    );
    println!(
        "culling and clipping: back face culled, outside-frustum draws nothing, near-plane clip keeps {cov} px"
    );
}

/// Affine and perspective-correct texturing differ at the far end of a receding plane. Returns both frames as 8-bit
/// RGB (affine first), for the comparison sheet.
pub fn test_texture_warp() -> (Vec<u8>, Vec<u8>) {
    let tex = plane_texture();
    let (pw, ph) = PLANE;

    let (fp, fa) = (
        render_plane(pw, ph, true, &tex),
        render_plane(pw, ph, false, &tex),
    );
    let far_rows = 0..ph / 2;
    let differing = far_rows
        .clone()
        .map(|y| {
            (0..pw)
                .filter(|&x| fp.color[y * pw + x] != fa.color[y * pw + x])
                .count()
        })
        .sum::<usize>();
    let covered = far_rows
        .map(|y| (0..pw).filter(|&x| fp.color[y * pw + x] != BG).count())
        .sum::<usize>();
    assert!(
        covered > 0 && differing as f32 > 0.1 * covered as f32,
        "affine and perspective must differ at the far end: {differing}/{covered}"
    );
    println!(
        "texture warp: affine differs from perspective-correct on {differing}/{covered} far-half pixels"
    );
    (fa.to_rgb8(), fp.to_rgb8())
}

/// Culling a closed mesh changes no pixel, only the fragment work.
pub fn test_backface_culling() {
    let sphere_m = uv_sphere(20, 32);
    let tex_big = scene_texture();
    let bil = textured_phong(&tex_big);

    let mk = |cull: bool| {
        let mut f = Frame::new(160, 120, BG);
        draw_mesh(
            &mut f,
            &std_camera(160, 120, [0., 0., 5.]),
            &rot_y(0.6),
            &sphere_m,
            &bil,
            Settings { cull, ..SET },
        );
        f
    };
    let (c1, c0) = (mk(true), mk(false));
    assert_eq!(
        c1.color, c0.color,
        "culling closed meshes does not change the picture"
    );
    assert!(
        c1.frags < c0.frags,
        "but it saves fragment work: {} < {}",
        c1.frags,
        c0.frags
    );
    println!(
        "back-face culling: {} fragments vs {} without",
        c1.frags, c0.frags
    );
}
