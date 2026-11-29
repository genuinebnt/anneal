//! The demo the binary runs: every check in the old order, the main scene (a textured, wireframed cube and a
//! sphere), the comparison sheet, and the preview.

use crate::checks::{
    test_backface_culling, test_barycentrics, test_bresenham, test_depth_culling_clipping,
    test_fill_rule, test_texture_warp, test_textures, test_winding,
};
use crate::corpus::{BG, PLANE, SET, blit, scene_texture, std_camera, textured_phong};
use crate::image::{ascii_preview, save_image};
use crate::math::{mat_mul, rot_x, rot_y, scale, translate};
use crate::mesh::{cube, draw_mesh, uv_sphere};
use crate::pipeline::{Frame, Material, Settings, Shading};
use crate::texture::{Filter, Wrap};

/// Run every check, then render and save the two gallery images. This is the old `main`.
pub fn run() {
    println!("== software rasterizer ==");
    test_fill_rule();
    test_barycentrics();
    test_bresenham();
    test_textures();
    test_winding();
    test_depth_culling_clipping();
    let (affine, perspective) = test_texture_warp();
    let (pw, ph) = PLANE;

    // main scene: textured cube (Phong, bilinear, wireframe) + sphere
    let (w, h) = (400usize, 300usize);
    let cam = std_camera(w, h, [0., 1.2, 7.0]);
    let (cube_m, sphere_m) = (cube(), uv_sphere(20, 32));
    let tex_big = scene_texture();
    let bil = textured_phong(&tex_big);

    let t0 = std::time::Instant::now();
    let mut spins = 0;
    for k in 0..24 {
        let mut f = Frame::new(w, h, BG);
        let m = mat_mul(
            &translate([0., 0., 0.]),
            &mat_mul(&rot_y(k as f32 * 0.26), &rot_x(0.5)),
        );
        draw_mesh(
            &mut f,
            &std_camera(w, h, [0., 0., 5.0]),
            &m,
            &cube_m,
            &bil,
            SET,
        );
        assert!(
            f.color[(h / 2) * w + w / 2] != BG,
            "cube must cover the centre pixel (frame {k})"
        );
        spins += 1;
    }
    let mut f = Frame::new(w, h, BG);
    let m1 = mat_mul(
        &translate([-1.7, 0., 0.]),
        &mat_mul(&rot_y(0.7), &rot_x(0.5)),
    );
    draw_mesh(
        &mut f,
        &cam,
        &m1,
        &cube_m,
        &bil,
        Settings { wire: true, ..SET },
    );
    f.flush_wires([0.0, 0.0, 0.0]);
    let m2 = mat_mul(&translate([1.9, 0., 0.]), &scale(1.4));
    let chk = Material {
        base: [1.0; 3],
        tex: Some(&tex_big),
        filter: Filter::Bilinear,
        wrap: Wrap::Repeat,
        shading: Shading::Phong,
    };
    draw_mesh(&mut f, &cam, &m2, &sphere_m, &chk, SET);
    println!("{spins} cube frames rendered in {:.0?}", t0.elapsed());
    assert!(
        f.color[(h / 2) * w + w / 2] != BG || f.color[(h / 2) * w + w / 2 - 60] != BG,
        "scene is not empty"
    );
    let scene = f.to_rgb8();
    save_image("r253_scene", w, h, &scene);

    test_backface_culling();

    // comparison sheet: plane affine | perspective, then sphere flat | gouraud | phong
    let mut sheet = vec![0u8; w * h * 3];
    blit(&mut sheet, w, &affine, pw, ph, 0, 0);
    blit(&mut sheet, w, &perspective, pw, ph, 200, 0);

    let scam = std_camera(133, 150, [0., 0., 3.6]);
    for (i, sh) in [Shading::Flat, Shading::Gouraud, Shading::Phong]
        .into_iter()
        .enumerate()
    {
        let mut f = Frame::new(133, 150, BG);
        let m = Material {
            base: [0.9, 0.35, 0.3],
            tex: None,
            filter: Filter::Nearest,
            wrap: Wrap::Repeat,
            shading: sh,
        };
        draw_mesh(&mut f, &scam, &rot_y(0.3), &uv_sphere(8, 12), &m, SET);
        blit(&mut sheet, w, &f.to_rgb8(), 133, 150, i * 133, 150);
    }
    save_image("r253_compare", w, h, &sheet);
    println!(
        "top row: affine (bent checker) | perspective-correct; bottom: flat | Gouraud | Phong sphere"
    );
    ascii_preview(w, h, &scene, 72);
    println!("all rasterizer assertions passed");
}
