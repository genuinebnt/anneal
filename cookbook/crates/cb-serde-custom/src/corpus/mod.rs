//! The data the checks use: a small seeded generator and a nested `Item` that touches every part of the serde data
//! model (integers, floats, strings, options, sequences, maps, every enum variant shape, the hand-written types).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::impls::{Color, HumanDuration, Perms};

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Shape {
    Dot,
    Circle(f64),
    Rect { w: u32, h: u32 },
    Poly(Vec<(i16, i16)>),
    Pair(u8, String),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Item {
    id: u64,
    delta: i64,
    name: String,
    ratio: f64,
    ok: bool,
    tags: Vec<String>,
    shape: Shape,
    attrs: BTreeMap<String, Option<i32>>,
    color: Color,
    ttl: HumanDuration,
    perms: Perms,
    note: Option<String>,
    unit: (),
    pub(crate) child: Option<Box<Item>>,
}
fn rand_string(r: &mut Rng) -> String {
    const ALPHA: [&str; 8] = ["a", "b", "z", "0", "-", "é", "日", "😀"];
    (0..r.below(10))
        .map(|_| ALPHA[r.below(8) as usize])
        .collect()
}
pub(crate) fn rand_item(r: &mut Rng, depth: u32) -> Item {
    Item {
        id: r.next() >> r.below(64),
        delta: (r.next() as i64) >> r.below(64),
        name: rand_string(r),
        ratio: (r.below(1 << 20) as f64 - 524_288.0) / 8.0, // exactly representable: JSON round-trips it bit-for-bit
        ok: r.below(2) == 0,
        tags: (0..r.below(4)).map(|_| rand_string(r)).collect(),
        shape: match r.below(5) {
            0 => Shape::Dot,
            1 => Shape::Circle(r.below(100) as f64 / 4.0),
            2 => Shape::Rect {
                w: r.next() as u32,
                h: r.below(300) as u32,
            },
            3 => Shape::Poly(
                (0..r.below(4))
                    .map(|_| (r.next() as i16, r.next() as i16))
                    .collect(),
            ),
            _ => Shape::Pair(r.next() as u8, rand_string(r)),
        },
        attrs: (0..r.below(3))
            .map(|_| (rand_string(r), (r.below(2) == 0).then(|| r.next() as i32)))
            .collect(),
        color: Color(r.next() as u8, r.next() as u8, r.next() as u8),
        ttl: HumanDuration(r.below(100_000)),
        perms: Perms(r.below(8) as u8),
        note: (r.below(2) == 0).then(|| rand_string(r)),
        unit: (),
        child: (depth > 0 && r.below(2) == 0).then(|| Box::new(rand_item(r, depth - 1))),
    }
}
