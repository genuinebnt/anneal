//! Meshes: a cube with one quad per face and a UV sphere, both wound counter-clockwise seen from outside, and a
//! helper that draws every triangle of a mesh.

use crate::math::{M4, V3, add, cross, dot, mul, sub};
use crate::pipeline::{Camera, Frame, Material, Settings, Vertex};

pub(crate) struct Mesh {
    verts: Vec<Vertex>,
    tris: Vec<[usize; 3]>,
}
pub(crate) fn cube() -> Mesh {
    // (normal, right, up) with right x up = normal, so the corners below are counter-clockwise seen from outside
    let faces: [(V3, V3, V3); 6] = [
        ([0., 0., 1.], [1., 0., 0.], [0., 1., 0.]),
        ([0., 0., -1.], [-1., 0., 0.], [0., 1., 0.]),
        ([1., 0., 0.], [0., 0., -1.], [0., 1., 0.]),
        ([-1., 0., 0.], [0., 0., 1.], [0., 1., 0.]),
        ([0., 1., 0.], [1., 0., 0.], [0., 0., -1.]),
        ([0., -1., 0.], [1., 0., 0.], [0., 0., 1.]),
    ];
    let (mut verts, mut tris) = (vec![], vec![]);
    for (n, r, u) in faces {
        let base = verts.len();
        for (sr, su, uv) in [
            (-1.0, -1.0, [0., 1.]),
            (1.0, -1.0, [1., 1.]),
            (1.0, 1.0, [1., 0.]),
            (-1.0, 1.0, [0., 0.]),
        ] {
            let p = add(add(n, mul(r, sr)), mul(u, su));
            verts.push(Vertex { pos: p, nrm: n, uv });
        }
        tris.push([base, base + 1, base + 2]);
        tris.push([base, base + 2, base + 3]);
    }
    Mesh { verts, tris }
}
pub(crate) fn uv_sphere(lat: usize, lon: usize) -> Mesh {
    let (mut verts, mut tris) = (vec![], vec![]);
    for i in 0..=lat {
        let th = std::f32::consts::PI * i as f32 / lat as f32;
        for j in 0..=lon {
            let ph = 2.0 * std::f32::consts::PI * j as f32 / lon as f32;
            let p = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            verts.push(Vertex {
                pos: p,
                nrm: p,
                uv: [j as f32 / lon as f32 * 2.0, i as f32 / lat as f32],
            });
        }
    }
    let at = |i: usize, j: usize| i * (lon + 1) + j;
    for i in 0..lat {
        for j in 0..lon {
            tris.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
            tris.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
        }
    }
    Mesh { verts, tris }
}
/// Every non-degenerate triangle must wind so its geometric normal agrees with the vertex normals.
pub(crate) fn winding_is_outward(m: &Mesh) -> bool {
    m.tris.iter().all(|t| {
        let [a, b, c] = t.map(|i| m.verts[i].pos);
        let n = cross(sub(b, a), sub(c, a));
        let len = dot(n, n).sqrt();
        len < 1e-6 || dot(n, m.verts[t[0]].nrm) > 0.0
    })
}
pub(crate) fn draw_mesh(
    f: &mut Frame,
    cam: &Camera,
    model: &M4,
    m: &Mesh,
    mat: &Material,
    set: Settings,
) {
    for t in &m.tris {
        f.draw(
            cam,
            model,
            [m.verts[t[0]], m.verts[t[1]], m.verts[t[2]]],
            mat,
            set,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_is_six_quads_and_a_sphere_a_grid_of_them() {
        let c = cube();
        assert_eq!((c.verts.len(), c.tris.len()), (24, 12));
        let s = uv_sphere(4, 6);
        assert_eq!((s.verts.len(), s.tris.len()), (5 * 7, 2 * 4 * 6));
    }

    #[test]
    fn flipping_one_triangle_breaks_outward_winding() {
        let mut c = cube();
        c.tris[3].swap(1, 2);
        assert!(!winding_is_outward(&c));
    }
}
