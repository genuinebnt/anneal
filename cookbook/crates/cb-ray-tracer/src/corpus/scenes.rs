//! The scenes the checks and the gallery render: the Whitted showcase, the glass and mirror scene with depth of
//! field, and the Cornell box, plus the base render settings.

use crate::camera::Camera;
use crate::integrators::{Cfg, Mode};
use crate::math::{Vec3, v3};
use crate::scene::{Scene, add_box, add_icosphere, add_quad};
use crate::shapes::{Env, Light, Material, Plane, Prim, Shape};

const RED: usize = 0;
const BLUE_BLINN: usize = 1;
const MIRROR: usize = 2;
const GLASS: usize = 3;
const FLOOR: usize = 4;
const COPPER: usize = 5;
const GREEN: usize = 6;

/// Whitted showcase: checker floor, red diffuse sphere at the look-at point, blue Blinn sphere, mirror sphere, copper icosphere.
pub(crate) fn whitted_scene(ico_levels: u32) -> (Scene, Camera) {
    let mats = vec![
        Material::Lambert(v3(0.8, 0.1, 0.1)),
        Material::Blinn(v3(0.1, 0.2, 0.7), 0.8, 60.0),
        Material::Mirror(v3(0.95, 0.95, 0.95)),
        Material::Glass(1.5, Vec3::ZERO),
        Material::Checker(v3(0.85, 0.85, 0.85), v3(0.2, 0.25, 0.2), 1.0),
        Material::Blinn(v3(0.75, 0.4, 0.2), 0.9, 40.0),
        Material::Lambert(v3(0.1, 0.7, 0.2)),
    ];
    let mut s = Scene::new(mats, Env::Sky);
    s.planes.push(Plane {
        n: v3(0.0, 1.0, 0.0),
        k: 0.0,
        mat: FLOOR,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.0, 1.0, 0.0),
            r: 1.0,
        },
        mat: RED,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(-2.3, 0.7, -0.8),
            r: 0.7,
        },
        mat: BLUE_BLINN,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(1.0, 0.6, -2.4),
            r: 0.9,
        },
        mat: MIRROR,
    });
    add_icosphere(&mut s, v3(2.1, 0.8, 0.4), 0.8, ico_levels, COPPER);
    s.lights.push(Light::Point {
        pos: v3(-4.0, 6.0, 4.0),
        color: v3(40.0, 40.0, 36.0),
    });
    s.lights.push(Light::Area {
        corner: v3(2.0, 5.0, 2.0),
        u: v3(1.5, 0.0, 0.0),
        v: v3(0.0, 0.0, 1.5),
        color: v3(35.0, 35.0, 40.0),
    });
    s.finish();
    let cam = Camera::new(
        v3(0.0, 1.8, 6.5),
        v3(0.0, 1.0, 0.0),
        40.0,
        4.0 / 3.0,
        0.0,
        6.0,
    );
    (s, cam)
}

/// Glass + mirror scene with depth of field focused on the glass sphere.
pub(crate) fn glass_scene() -> (Scene, Camera) {
    let mats = vec![
        Material::Lambert(v3(0.8, 0.1, 0.1)),
        Material::Blinn(v3(0.1, 0.2, 0.7), 0.8, 60.0),
        Material::Mirror(v3(0.9, 0.9, 0.9)),
        Material::Glass(1.5, v3(0.02, 0.1, 0.1)), // slightly red-tinted via Beer-Lambert (cyan is absorbed)
        Material::Checker(v3(0.9, 0.9, 0.9), v3(0.15, 0.15, 0.2), 1.0),
        Material::Lambert(v3(0.9, 0.7, 0.1)),
        Material::Lambert(v3(0.1, 0.7, 0.2)),
    ];
    let mut s = Scene::new(mats, Env::Sky);
    s.planes.push(Plane {
        n: v3(0.0, 1.0, 0.0),
        k: 0.0,
        mat: FLOOR,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.0, 1.0, 0.0),
            r: 1.0,
        },
        mat: GLASS,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(2.4, 1.0, -1.5),
            r: 1.0,
        },
        mat: MIRROR,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(-2.4, 0.8, -1.0),
            r: 0.8,
        },
        mat: RED,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(-1.0, 0.45, 2.2),
            r: 0.45,
        },
        mat: 5,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(1.3, 0.45, 2.0),
            r: 0.45,
        },
        mat: GREEN,
    });
    add_box(
        &mut s,
        v3(0.3, 0.0, -3.5),
        v3(1.2, 1.6, 1.2),
        0.6,
        BLUE_BLINN,
    );
    s.lights.push(Light::Area {
        corner: v3(-2.5, 6.0, 3.0),
        u: v3(2.5, 0.0, 0.0),
        v: v3(0.0, 0.0, 2.5),
        color: v3(110.0, 110.0, 100.0),
    });
    s.finish();
    let cam = Camera::new(
        v3(0.0, 2.0, 7.0),
        v3(0.0, 1.0, 0.0),
        38.0,
        4.0 / 3.0,
        0.12,
        7.0,
    );
    (s, cam)
}

/// Cornell box: x in [-1,1], y in [0,2], z in [-1,1], open towards +z where the camera stands.
pub(crate) fn cornell_scene(light: Vec3) -> (Scene, Camera) {
    let mats = vec![
        Material::Lambert(v3(0.75, 0.75, 0.75)), // 0 white
        Material::Lambert(v3(0.75, 0.15, 0.15)), // 1 red
        Material::Lambert(v3(0.15, 0.6, 0.15)),  // 2 green
        Material::Emissive(light),               // 3 light
        Material::Glass(1.5, Vec3::ZERO),        // 4 glass
        Material::Mirror(v3(0.9, 0.9, 0.9)),     // 5 mirror
    ];
    let mut s = Scene::new(mats, Env::Black);
    let (x0, x1, y0, y1, z0, z1) = (-1.0, 1.0, 0.0, 2.0, -1.0, 1.0);
    add_quad(
        &mut s,
        v3(x0, y0, z1),
        v3(x1, y0, z1),
        v3(x1, y0, z0),
        v3(x0, y0, z0),
        0,
    ); // floor
    add_quad(
        &mut s,
        v3(x0, y1, z0),
        v3(x1, y1, z0),
        v3(x1, y1, z1),
        v3(x0, y1, z1),
        0,
    ); // ceiling
    add_quad(
        &mut s,
        v3(x0, y0, z0),
        v3(x1, y0, z0),
        v3(x1, y1, z0),
        v3(x0, y1, z0),
        0,
    ); // back
    add_quad(
        &mut s,
        v3(x0, y0, z1),
        v3(x0, y0, z0),
        v3(x0, y1, z0),
        v3(x0, y1, z1),
        1,
    ); // left red
    add_quad(
        &mut s,
        v3(x1, y0, z0),
        v3(x1, y0, z1),
        v3(x1, y1, z1),
        v3(x1, y1, z0),
        2,
    ); // right green
    let (l, yl) = (0.35, y1 - 0.002);
    add_quad(
        &mut s,
        v3(-l, yl, -l),
        v3(l, yl, -l),
        v3(l, yl, l),
        v3(-l, yl, l),
        3,
    ); // light panel
    add_box(&mut s, v3(-0.35, 0.0, -0.35), v3(0.6, 1.2, 0.6), 0.35, 0);
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.4, 0.38, 0.3),
            r: 0.38,
        },
        mat: 4,
    });
    s.prims.push(Prim {
        shape: Shape::Sphere {
            c: v3(0.55, 0.2, -0.45),
            r: 0.2,
        },
        mat: 5,
    });
    s.finish();
    let cam = Camera::new(v3(0.0, 1.0, 3.5), v3(0.0, 1.0, 0.0), 44.0, 1.0, 0.0, 3.5);
    (s, cam)
}

pub(crate) fn base_cfg(w: usize, h: usize, mode: Mode, spp: usize) -> Cfg {
    Cfg {
        w,
        h,
        spp,
        mode,
        use_bvh: true,
        threads: std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(16),
        seed: 12345,
        jitter: true,
        max_depth: if mode == Mode::Path { 16 } else { 5 },
        area_samples: 8,
    }
}
