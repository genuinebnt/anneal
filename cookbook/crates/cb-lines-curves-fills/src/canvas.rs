//! The canvas every primitive draws on: floating-point RGB pixels, a bounds-checked `put`, alpha `blend`, and the
//! conversion to 8-bit bytes for the image writers.

pub(crate) type Pt = (f64, f64);

pub(crate) type Rgb = [f32; 3];
pub(crate) struct Canvas {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) px: Vec<Rgb>,
}
impl Canvas {
    pub(crate) fn new(w: usize, h: usize, c: Rgb) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![c; w * h],
        }
    }
    pub(crate) fn inb(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h
    }
    pub(crate) fn get(&self, x: i32, y: i32) -> Rgb {
        self.px[y as usize * self.w + x as usize]
    }
    pub(crate) fn put(&mut self, x: i32, y: i32, c: Rgb) {
        if self.inb(x, y) {
            let w = self.w;
            self.px[y as usize * w + x as usize] = c;
        }
    }
    pub(crate) fn blend(&mut self, x: i32, y: i32, c: Rgb, a: f64) {
        if self.inb(x, y) {
            let a = a.clamp(0.0, 1.0) as f32;
            let w = self.w;
            let p = &mut self.px[y as usize * w + x as usize];
            for k in 0..3 {
                p[k] = p[k] * (1.0 - a) + c[k] * a;
            }
        }
    }
    pub(crate) fn to_rgb8(&self) -> Vec<u8> {
        self.px
            .iter()
            .flat_map(|c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
            .collect()
    }
}
