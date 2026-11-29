//! A scene: primitives, planes, materials, lights and the environment, with the closest-hit query (BVH or brute
//! force, the same answer either way: a tie in `t` goes to the smaller primitive index) and the shadow query. The
//! mesh helpers build quads, rotated boxes and icospheres out of triangles.

use std::collections::HashMap;

use crate::bvh::{Bvh, box_hit};
use crate::math::{Vec3, v3};
use crate::shapes::{Env, Light, Material, Plane, Prim, Ray, Shape};

pub(crate) struct Scene {
    pub(crate) prims: Vec<Prim>,
    pub(crate) planes: Vec<Plane>,
    pub(crate) mats: Vec<Material>,
    pub(crate) lights: Vec<Light>,
    pub(crate) env: Env,
    pub(crate) bvh: Bvh,
}
#[derive(Clone, Copy)]
pub(crate) struct Hit {
    pub(crate) t: f64,
    pub(crate) p: Vec3,
    pub(crate) n: Vec3, // outward geometric normal
    pub(crate) mat: usize,
}
impl Scene {
    pub(crate) fn new(mats: Vec<Material>, env: Env) -> Scene {
        Scene {
            prims: vec![],
            planes: vec![],
            mats,
            lights: vec![],
            env,
            bvh: Bvh::empty(),
        }
    }
    pub(crate) fn finish(&mut self) {
        self.bvh = Bvh::build(&self.prims);
    }
    /// Closest primitive: smaller t wins, equal t -> smaller index (same answer with or without the BVH).
    pub(crate) fn closest(
        &self,
        r: &Ray,
        tmin: f64,
        tmax: f64,
        use_bvh: bool,
        any: bool,
    ) -> Option<(f64, usize, bool)> {
        let mut best: Option<(f64, usize)> = None;
        let mut limit = tmax;
        let consider = |t: f64, i: usize, best: &mut Option<(f64, usize)>, limit: &mut f64| {
            if best.is_none_or(|(bt, bi)| t < bt || (t == bt && i < bi)) {
                *best = Some((t, i));
                *limit = t.next_up(); // keep equal-t candidates alive for the tie rule
            }
        };
        if use_bvh {
            if !self.bvh.nodes.is_empty() {
                let inv = v3(1.0 / r.d.x, 1.0 / r.d.y, 1.0 / r.d.z);
                let mut stack = [0u32; 64];
                let mut sp = 1;
                while sp > 0 {
                    sp -= 1;
                    let node = &self.bvh.nodes[stack[sp] as usize];
                    if !box_hit(node.lo, node.hi, r.o, inv, limit) {
                        continue;
                    }
                    if node.n > 0 {
                        for k in node.a..node.a + node.n {
                            let pi = self.bvh.order[k as usize] as usize;
                            if let Some(t) = self.prims[pi].intersect(r, tmin, limit) {
                                consider(t, pi, &mut best, &mut limit);
                                if any {
                                    return Some((t, pi, false));
                                }
                            }
                        }
                    } else {
                        // visit the child on the ray's side first so `limit` shrinks early
                        let me = stack[sp] as usize;
                        let (l, rr) = (me as u32 + 1, node.a);
                        let (first, second) = if r.d.get(node.axis as usize) >= 0.0 {
                            (l, rr)
                        } else {
                            (rr, l)
                        };
                        stack[sp] = second;
                        stack[sp + 1] = first;
                        sp += 2;
                    }
                }
            }
        } else {
            for (i, p) in self.prims.iter().enumerate() {
                if let Some(t) = p.intersect(r, tmin, limit) {
                    consider(t, i, &mut best, &mut limit);
                    if any {
                        return Some((t, i, false));
                    }
                }
            }
        }
        let mut out = best.map(|(t, i)| (t, i, false));
        for (i, pl) in self.planes.iter().enumerate() {
            let den = pl.n.dot(r.d);
            if den.abs() > 1e-12 {
                let t = (pl.k - pl.n.dot(r.o)) / den;
                if t > tmin && t < out.map_or(tmax, |o| o.0) {
                    out = Some((t, i, true));
                }
            }
        }
        out
    }
    pub(crate) fn intersect(&self, r: &Ray, tmin: f64, tmax: f64, use_bvh: bool) -> Option<Hit> {
        let (t, i, is_plane) = self.closest(r, tmin, tmax, use_bvh, false)?;
        let p = r.at(t);
        Some(if is_plane {
            Hit {
                t,
                p,
                n: self.planes[i].n,
                mat: self.planes[i].mat,
            }
        } else {
            Hit {
                t,
                p,
                n: self.prims[i].normal_at(p),
                mat: self.prims[i].mat,
            }
        })
    }
    pub(crate) fn occluded(&self, r: &Ray, tmax: f64, use_bvh: bool) -> bool {
        self.closest(r, 1e-4, tmax, use_bvh, true).is_some()
    }
}
// ---------- mesh helpers ----------
pub(crate) fn add_quad(s: &mut Scene, a: Vec3, b: Vec3, c: Vec3, d: Vec3, mat: usize) {
    s.prims.push(Prim {
        shape: Shape::Tri { a, b, c },
        mat,
    });
    s.prims.push(Prim {
        shape: Shape::Tri { a, b: c, c: d },
        mat,
    });
}
/// Axis-aligned box rotated about the y axis by `yaw` around its base centre.
pub(crate) fn add_box(s: &mut Scene, base: Vec3, size: Vec3, yaw: f64, mat: usize) {
    let (sn, cs) = yaw.sin_cos();
    let p = |x: f64, y: f64, z: f64| {
        let (lx, lz) = ((x - 0.5) * size.x, (z - 0.5) * size.z);
        base + v3(lx * cs + lz * sn, y * size.y, -lx * sn + lz * cs)
    };
    let c = |i: usize| p((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64);
    for q in [
        [0, 1, 3, 2],
        [4, 6, 7, 5],
        [0, 4, 5, 1],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 5, 7, 3],
    ] {
        add_quad(s, c(q[0]), c(q[1]), c(q[2]), c(q[3]), mat);
    }
}
/// Icosphere: icosahedron subdivided `levels` times (20 * 4^levels triangles), projected onto the sphere.
pub(crate) fn add_icosphere(s: &mut Scene, centre: Vec3, radius: f64, levels: u32, mat: usize) {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let mut verts: Vec<Vec3> = [
        (-1.0, t, 0.0),
        (1.0, t, 0.0),
        (-1.0, -t, 0.0),
        (1.0, -t, 0.0),
        (0.0, -1.0, t),
        (0.0, 1.0, t),
        (0.0, -1.0, -t),
        (0.0, 1.0, -t),
        (t, 0.0, -1.0),
        (t, 0.0, 1.0),
        (-t, 0.0, -1.0),
        (-t, 0.0, 1.0),
    ]
    .iter()
    .map(|&(x, y, z)| v3(x, y, z).norm())
    .collect();
    let mut faces: Vec<[usize; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..levels {
        let mut cache: HashMap<(usize, usize), usize> = HashMap::new();
        let mut mid = |verts: &mut Vec<Vec3>, a: usize, b: usize| -> usize {
            *cache.entry((a.min(b), a.max(b))).or_insert_with(|| {
                verts.push(((verts[a] + verts[b]) * 0.5).norm());
                verts.len() - 1
            })
        };
        let mut next = Vec::with_capacity(faces.len() * 4);
        for [a, b, c] in faces {
            let (ab, bc, ca) = (
                mid(&mut verts, a, b),
                mid(&mut verts, b, c),
                mid(&mut verts, c, a),
            );
            next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        faces = next;
    }
    for [a, b, c] in faces {
        let (pa, mut pb, mut pc) = (verts[a], verts[b], verts[c]);
        if (pb - pa).cross(pc - pa).dot(pa + pb + pc) < 0.0 {
            std::mem::swap(&mut pb, &mut pc); // make the winding outward-facing
        }
        let f = |p: Vec3| centre + p * radius;
        s.prims.push(Prim {
            shape: Shape::Tri {
                a: f(pa),
                b: f(pb),
                c: f(pc),
            },
            mat,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;
    use crate::shapes::Material;

    fn empty() -> Scene {
        Scene::new(vec![Material::Lambert(Vec3::ONE)], Env::Black)
    }

    #[test]
    fn an_icosphere_has_twenty_times_four_to_the_level_triangles() {
        for levels in 0..3 {
            let mut s = empty();
            add_icosphere(&mut s, Vec3::ZERO, 2.0, levels, 0);
            assert_eq!(s.prims.len(), 20 * 4usize.pow(levels));
        }
        let mut s = empty();
        add_box(&mut s, Vec3::ZERO, Vec3::ONE, 0.3, 0);
        assert_eq!(s.prims.len(), 12, "six faces, two triangles each");
    }

    #[test]
    fn a_tie_goes_to_the_smaller_index_with_or_without_the_bvh() {
        let mut s = empty();
        for _ in 0..6 {
            add_quad(
                &mut s,
                v3(-1.0, -1.0, -3.0),
                v3(1.0, -1.0, -3.0),
                v3(1.0, 1.0, -3.0),
                v3(-1.0, 1.0, -3.0),
                0,
            );
        }
        s.finish();
        let r = Ray {
            o: Vec3::ZERO,
            d: v3(0.2, 0.1, -1.0).norm(), // crosses the first triangle of each quad
        };
        let brute = s.closest(&r, 1e-4, 1e30, false, false);
        assert_eq!(brute.map(|(_, i, plane)| (i, plane)), Some((0, false)));
        assert_eq!(s.closest(&r, 1e-4, 1e30, true, false), brute);
        assert!(s.occluded(&r, 10.0, true) && !s.occluded(&r, 2.0, true));
    }
}
