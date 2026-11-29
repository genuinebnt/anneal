//! The pipeline. Model and view-projection matrices take a triangle to clip space; Sutherland-Hodgman clips it against
//! the near plane there; the perspective divide and the viewport give snapped pixel coordinates; the raster core
//! covers pixels; the z-buffer keeps the nearest; attributes are interpolated affinely or perspective-correct; and
//! the pixel is shaded flat, Gouraud or Phong.

use crate::math::{M4, V3, add, cross, dot, mat_mul, mat_vec, mul, norm, sub};
use crate::raster::{P, SUB, area2, bresenham, raster, snap};
use crate::texture::{Filter, Texture, Wrap};

#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub(crate) pos: V3,
    pub(crate) nrm: V3,
    pub(crate) uv: [f32; 2],
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shading {
    Flat,
    Gouraud,
    Phong,
}
pub(crate) struct Material<'a> {
    pub(crate) base: V3,
    pub(crate) tex: Option<&'a Texture>,
    pub(crate) filter: Filter,
    pub(crate) wrap: Wrap,
    pub(crate) shading: Shading,
}
#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub(crate) cull: bool,
    pub(crate) perspective: bool,
    pub(crate) wire: bool,
}
pub(crate) struct Camera {
    pub(crate) view: M4,
    pub(crate) proj: M4,
    pub(crate) eye: V3,
}

const LIGHT: V3 = [0.5, 0.8, 0.6];
const NA: usize = 10; // attrs: world pos 0..3, normal 3..6, uv 6..8, diffuse+ambient 8, specular 9

/// (ambient + diffuse, specular) for a surface point.
fn light(n: V3, pos: V3, eye: V3) -> (f32, f32) {
    let l = norm(LIGHT);
    let d = dot(n, l).max(0.0);
    let hv = norm(add(l, norm(sub(eye, pos))));
    let s = if d > 0.0 {
        dot(n, hv).max(0.0).powf(40.0) * 0.6
    } else {
        0.0
    };
    (0.18 + 0.82 * d, s)
}

/// A vertex in clip space plus its attributes.
#[derive(Clone, Copy)]
pub(crate) struct CV {
    clip: [f32; 4],
    a: [f32; NA],
}
fn lerp_cv(p: &CV, q: &CV, t: f32) -> CV {
    let mut r = *p;
    for i in 0..4 {
        r.clip[i] = p.clip[i] + (q.clip[i] - p.clip[i]) * t;
    }
    for i in 0..NA {
        r.a[i] = p.a[i] + (q.a[i] - p.a[i]) * t;
    }
    r
}
/// Sutherland-Hodgman against the near plane z >= -w (signed distance d = z + w).
fn clip_near(poly: &[CV]) -> Vec<CV> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (cur, nxt) = (&poly[i], &poly[(i + 1) % poly.len()]);
        let (dc, dn) = (cur.clip[2] + cur.clip[3], nxt.clip[2] + nxt.clip[3]);
        if dc >= 0.0 {
            out.push(*cur);
        }
        if (dc >= 0.0) != (dn >= 0.0) {
            out.push(lerp_cv(cur, nxt, dc / (dc - dn)));
        }
    }
    out
}

/// A vertex after the perspective divide and viewport transform.
#[derive(Clone, Copy)]
struct SV {
    p: P,
    z: f32,
    invw: f32,
    a: [f32; NA],
}

pub(crate) struct Frame {
    w: usize,
    h: usize,
    pub(crate) color: Vec<V3>,
    pub(crate) depth: Vec<f32>,
    wires: Vec<(P, P, f32, f32)>,
    pub(crate) frags: usize, // fragments that passed coverage (before depth test)
}
impl Frame {
    pub(crate) fn new(w: usize, h: usize, bg: V3) -> Frame {
        Frame {
            w,
            h,
            color: vec![bg; w * h],
            depth: vec![f32::INFINITY; w * h],
            wires: vec![],
            frags: 0,
        }
    }

    pub(crate) fn draw(
        &mut self,
        cam: &Camera,
        model: &M4,
        tri: [Vertex; 3],
        mat: &Material,
        set: Settings,
    ) {
        let vp = mat_mul(&cam.proj, &cam.view);
        let wp: Vec<V3> = tri
            .iter()
            .map(|v| {
                let r = mat_vec(model, [v.pos[0], v.pos[1], v.pos[2], 1.0]);
                [r[0], r[1], r[2]]
            })
            .collect();
        let wn: Vec<V3> = tri
            .iter()
            .map(|v| {
                let r = mat_vec(model, [v.nrm[0], v.nrm[1], v.nrm[2], 0.0]);
                norm([r[0], r[1], r[2]])
            })
            .collect();
        let face_n = norm(cross(sub(wp[1], wp[0]), sub(wp[2], wp[0])));
        let centroid = mul(add(add(wp[0], wp[1]), wp[2]), 1.0 / 3.0);
        let flat = light(face_n, centroid, cam.eye);
        let mut cvs = Vec::new();
        for i in 0..3 {
            let (d, s) = match mat.shading {
                Shading::Flat => flat,
                _ => light(wn[i], wp[i], cam.eye),
            };
            let c = mat_vec(&vp, [wp[i][0], wp[i][1], wp[i][2], 1.0]);
            let a = [
                wp[i][0],
                wp[i][1],
                wp[i][2],
                wn[i][0],
                wn[i][1],
                wn[i][2],
                tri[i].uv[0],
                tri[i].uv[1],
                d,
                s,
            ];
            cvs.push(CV { clip: c, a });
        }
        let poly = clip_near(&cvs);
        if poly.len() < 3 {
            return;
        }
        let (fw, fh) = (self.w as f32, self.h as f32);
        let sv: Vec<SV> = poly
            .iter()
            .map(|c| {
                let iw = 1.0 / c.clip[3];
                let (nx, ny, nz) = (c.clip[0] * iw, c.clip[1] * iw, c.clip[2] * iw);
                SV {
                    p: (
                        snap((nx * 0.5 + 0.5) * fw),
                        snap((1.0 - (ny * 0.5 + 0.5)) * fh),
                    ),
                    z: nz,
                    invw: iw,
                    a: c.a,
                }
            })
            .collect();
        // screen-space orientation: front faces (CCW in NDC) have NEGATIVE area because y is flipped
        let a0 = area2([sv[0].p, sv[1].p, sv[2].p]);
        if set.cull && a0 > 0 {
            return;
        }
        if set.wire {
            for i in 0..sv.len() {
                let (p, q) = (&sv[i], &sv[(i + 1) % sv.len()]);
                self.wires.push((p.p, q.p, p.z, q.z));
            }
        }
        for i in 1..sv.len() - 1 {
            let mut t = [sv[0], sv[i], sv[i + 1]];
            let a = area2([t[0].p, t[1].p, t[2].p]);
            if a == 0 {
                continue;
            }
            if a < 0 {
                t.swap(1, 2);
            }
            self.fill(&t, cam, mat, set);
        }
    }

    fn fill(&mut self, t: &[SV; 3], cam: &Camera, mat: &Material, set: Settings) {
        let (w, h) = (self.w as i32, self.h as i32);
        let Frame {
            color,
            depth,
            frags,
            ..
        } = self;
        raster([t[0].p, t[1].p, t[2].p], w, h, |x, y, e, area| {
            *frags += 1;
            let l: [f32; 3] = [0, 1, 2].map(|i| (e[i] as f64 / area as f64) as f32);
            let z = l[0] * t[0].z + l[1] * t[1].z + l[2] * t[2].z;
            let idx = (y * w + x) as usize;
            #[allow(clippy::neg_cmp_op_on_partial_ord)] // `!(z < d)` also rejects a NaN depth
            if !(z < depth[idx]) || z > 1.0 {
                return;
            }
            depth[idx] = z;
            let mut a = [0.0f32; NA];
            if set.perspective {
                let ws: [f32; 3] = [0, 1, 2].map(|i| l[i] * t[i].invw);
                let inv = 1.0 / (ws[0] + ws[1] + ws[2]);
                for k in 0..NA {
                    a[k] = (ws[0] * t[0].a[k] + ws[1] * t[1].a[k] + ws[2] * t[2].a[k]) * inv;
                }
            } else {
                for k in 0..NA {
                    a[k] = l[0] * t[0].a[k] + l[1] * t[1].a[k] + l[2] * t[2].a[k];
                }
            }
            let base = match mat.tex {
                Some(tx) => tx.sample(a[6], a[7], mat.filter, mat.wrap),
                None => mat.base,
            };
            let (d, s) = if mat.shading == Shading::Phong {
                light(norm([a[3], a[4], a[5]]), [a[0], a[1], a[2]], cam.eye)
            } else {
                (a[8], a[9])
            };
            color[idx] = [base[0] * d + s, base[1] * d + s, base[2] * d + s];
        });
    }

    /// Wireframe overlay with a depth test (small bias so lines on a surface win over it).
    pub(crate) fn flush_wires(&mut self, col: V3) {
        let wires = std::mem::take(&mut self.wires);
        for (p, q, z0, z1) in wires {
            let (x0, y0, x1, y1) = (
                (p.0.div_euclid(SUB)) as i32,
                (p.1.div_euclid(SUB)) as i32,
                (q.0.div_euclid(SUB)) as i32,
                (q.1.div_euclid(SUB)) as i32,
            );
            let n = ((x1 - x0).abs().max((y1 - y0).abs())).max(1) as f32;
            let mut i = 0.0;
            bresenham(x0, y0, x1, y1, |x, y| {
                let z = z0 + (z1 - z0) * (i / n);
                i += 1.0;
                if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
                    let idx = y as usize * self.w + x as usize;
                    if z - 0.004 <= self.depth[idx] {
                        self.color[idx] = col;
                    }
                }
            });
        }
    }

    pub(crate) fn to_rgb8(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(self.w * self.h * 3);
        for c in &self.color {
            for k in 0..3 {
                o.push((c[k].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cv(z: f32, w: f32) -> CV {
        CV {
            clip: [0.0, 0.0, z, w],
            a: [0.0; NA],
        }
    }

    #[test]
    fn near_plane_clipping_keeps_drops_or_cuts() {
        let front = [cv(0.0, 1.0), cv(0.5, 1.0), cv(0.2, 1.0)];
        assert_eq!(clip_near(&front).len(), 3, "all in front: unchanged");
        let behind = [cv(-2.0, 1.0), cv(-3.0, 1.0), cv(-5.0, 1.0)];
        assert!(clip_near(&behind).is_empty(), "all behind: dropped");
        let one_behind = [cv(0.0, 1.0), cv(0.5, 1.0), cv(-3.0, 1.0)];
        let q = clip_near(&one_behind);
        assert_eq!(q.len(), 4, "one corner behind: a quad");
        assert!(
            q.iter().all(|v| v.clip[2] + v.clip[3] >= -1e-6),
            "every vertex on or before the plane"
        );
    }

    #[test]
    fn light_is_ambient_only_facing_away() {
        let away = mul(norm(LIGHT), -1.0);
        assert_eq!(light(away, [0.0; 3], [0.0, 0.0, 5.0]), (0.18, 0.0));
    }
}
