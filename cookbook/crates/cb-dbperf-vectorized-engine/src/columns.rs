use perf_measure::rng::Rng;

/// Four columns. `x` and `y` are uniform in 0..1000 so a threshold `c` selects `c / 10` percent.
pub struct Table {
    pub x: Vec<u32>,
    pub y: Vec<u32>,
    pub a: Vec<u32>,
    pub b: Vec<u32>,
}

impl Table {
    pub fn generate(n: usize, seed: u64) -> Table {
        let mut rng = Rng(seed);
        let mut t = Table { x: Vec::with_capacity(n), y: Vec::with_capacity(n), a: Vec::with_capacity(n), b: Vec::with_capacity(n) };
        for _ in 0..n {
            t.x.push(rng.below(1000) as u32);
            t.y.push(rng.below(1000) as u32);
            t.a.push(rng.below(1 << 16) as u32);
            t.b.push(rng.below(1 << 8) as u32);
        }
        t
    }
    pub fn len(&self) -> usize {
        self.x.len()
    }
}
