// Three shapes with an integer area, reached three ways: a generic function (static dispatch), a trait object
// (dynamic dispatch) and a closed enum.

pub trait Shape {
    fn area(&self) -> u64;
}

pub struct Square(pub u32);
pub struct Rect(pub u32, pub u32);
pub struct Tri(pub u32, pub u32);

impl Shape for Square {
    fn area(&self) -> u64 {
        self.0 as u64 * self.0 as u64
    }
}
impl Shape for Rect {
    fn area(&self) -> u64 {
        self.0 as u64 * self.1 as u64
    }
}
impl Shape for Tri {
    fn area(&self) -> u64 {
        self.0 as u64 * self.1 as u64 / 2
    }
}

pub enum Any {
    Square(Square),
    Rect(Rect),
    Tri(Tri),
}

impl Any {
    #[inline]
    pub fn area(&self) -> u64 {
        match self {
            Any::Square(s) => s.area(),
            Any::Rect(r) => r.area(),
            Any::Tri(t) => t.area(),
        }
    }
}

#[no_mangle]
pub fn dsp_total_dyn(v: &[Box<dyn Shape>]) -> u64 {
    v.iter().map(|s| s.area()).sum()
}

#[no_mangle]
pub fn dsp_total_enum(v: &[Any]) -> u64 {
    v.iter().map(|s| s.area()).sum()
}

#[no_mangle]
pub fn dsp_total_square(v: &[Square]) -> u64 {
    total_generic(v)
}

pub fn total_generic<S: Shape>(v: &[S]) -> u64 {
    v.iter().map(|s| s.area()).sum()
}
