//! The camera: a pinhole with a vertical field of view, plus an optional thin lens. With a lens, each ray starts
//! on the lens disk and aims at the point where the pinhole ray crosses the focus plane, so only that plane is
//! sharp (depth of field).

use crate::math::{Rng, Vec3, random_in_disk, v3};
use crate::shapes::Ray;

pub(crate) struct Camera {
    pub(crate) pos: Vec3,
    pub(crate) fwd: Vec3,
    pub(crate) right: Vec3,
    pub(crate) up: Vec3,
    pub(crate) half_h: f64,
    pub(crate) aspect: f64,
    pub(crate) aperture: f64,
    pub(crate) focus: f64,
}
impl Camera {
    pub(crate) fn new(
        pos: Vec3,
        target: Vec3,
        fov_deg: f64,
        aspect: f64,
        aperture: f64,
        focus: f64,
    ) -> Camera {
        assert!(
            (target - pos).length() > 0.0,
            "a camera cannot look at the point where it stands"
        );
        let fwd = (target - pos).norm();
        // Looking straight up or down, "up is +y" says nothing about which way the picture is turned: use -z.
        let up = if fwd.cross(v3(0.0, 1.0, 0.0)).length() > 1e-9 {
            v3(0.0, 1.0, 0.0)
        } else {
            v3(0.0, 0.0, -1.0)
        };
        let right = fwd.cross(up).norm();
        Camera {
            pos,
            fwd,
            right,
            up: right.cross(fwd),
            half_h: (fov_deg.to_radians() / 2.0).tan(),
            aspect,
            aperture,
            focus,
        }
    }
    /// (s, t) in [0,1]^2, t = 0 at the top.
    pub(crate) fn ray(&self, s: f64, t: f64, rng: &mut Rng) -> Ray {
        let dir = self.fwd
            + self.right * ((2.0 * s - 1.0) * self.half_h * self.aspect)
            + self.up * ((1.0 - 2.0 * t) * self.half_h);
        if self.aperture <= 0.0 {
            return Ray {
                o: self.pos,
                d: dir.norm(),
            };
        }
        let target = self.pos + dir * self.focus; // where the pinhole ray crosses the focus plane
        let (lx, ly) = random_in_disk(rng);
        let o = self.pos
            + self.right * (lx * self.aperture / 2.0)
            + self.up * (ly * self.aperture / 2.0);
        Ray {
            o,
            d: (target - o).norm(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_centre_ray_points_at_the_target() {
        let cam = Camera::new(v3(0.0, 1.0, 5.0), v3(0.0, 1.0, 0.0), 40.0, 1.5, 0.0, 5.0);
        let r = cam.ray(0.5, 0.5, &mut Rng(1));
        assert!(r.o.near(v3(0.0, 1.0, 5.0), 1e-12));
        assert!(r.d.near(v3(0.0, 0.0, -1.0), 1e-12));
        let top = cam.ray(0.5, 0.0, &mut Rng(1));
        assert!(top.d.y > 0.0, "t = 0 is the top of the picture");
    }
}
