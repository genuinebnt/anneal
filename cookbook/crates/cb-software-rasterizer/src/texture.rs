//! Textures: a checkerboard image, wrapped by repeat or clamp, sampled nearest or bilinear (texel centres at +0.5).

use crate::math::{V3, add, mul};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Wrap {
    Repeat,
    Clamp,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Filter {
    Nearest,
    Bilinear,
}
pub(crate) struct Texture {
    w: usize,
    h: usize,
    data: Vec<V3>,
}
impl Texture {
    pub(crate) fn checker(size: usize, cells: usize, a: V3, b: V3) -> Texture {
        let mut data = Vec::with_capacity(size * size);
        for y in 0..size {
            for x in 0..size {
                data.push(if (x * cells / size + y * cells / size).is_multiple_of(2) {
                    a
                } else {
                    b
                });
            }
        }
        Texture {
            w: size,
            h: size,
            data,
        }
    }
    pub(crate) fn texel(&self, x: i64, y: i64, wrap: Wrap) -> V3 {
        let (w, h) = (self.w as i64, self.h as i64);
        let (x, y) = match wrap {
            Wrap::Repeat => (x.rem_euclid(w), y.rem_euclid(h)),
            Wrap::Clamp => (x.clamp(0, w - 1), y.clamp(0, h - 1)),
        };
        self.data[(y * w + x) as usize]
    }
    pub(crate) fn sample(&self, u: f32, v: f32, filter: Filter, wrap: Wrap) -> V3 {
        let (fx, fy) = (u * self.w as f32, v * self.h as f32);
        match filter {
            Filter::Nearest => self.texel(fx.floor() as i64, fy.floor() as i64, wrap),
            Filter::Bilinear => {
                let (fx, fy) = (fx - 0.5, fy - 0.5); // texel centres sit at +0.5
                let (x0, y0) = (fx.floor(), fy.floor());
                let (tx, ty) = (fx - x0, fy - y0);
                let (x0, y0) = (x0 as i64, y0 as i64);
                let top = add(
                    mul(self.texel(x0, y0, wrap), 1.0 - tx),
                    mul(self.texel(x0 + 1, y0, wrap), tx),
                );
                let bot = add(
                    mul(self.texel(x0, y0 + 1, wrap), 1.0 - tx),
                    mul(self.texel(x0 + 1, y0 + 1, wrap), tx),
                );
                add(mul(top, 1.0 - ty), mul(bot, ty))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checker_alternates_every_cell() {
        let t = Texture::checker(8, 4, [1.0; 3], [0.0; 3]);
        assert_eq!(t.texel(0, 0, Wrap::Clamp), [1.0; 3]);
        assert_eq!(t.texel(2, 0, Wrap::Clamp), [0.0; 3]);
        assert_eq!(t.texel(2, 2, Wrap::Clamp), [1.0; 3]);
    }

    #[test]
    fn repeat_wraps_negative_coordinates_and_clamp_holds_the_edge() {
        let t = Texture::checker(8, 4, [1.0; 3], [0.0; 3]);
        assert_eq!(t.texel(-1, 0, Wrap::Repeat), t.texel(7, 0, Wrap::Repeat));
        assert_eq!(t.texel(-1, 0, Wrap::Clamp), t.texel(0, 0, Wrap::Clamp));
        assert_eq!(t.texel(99, 99, Wrap::Clamp), t.texel(7, 7, Wrap::Clamp));
    }
}
