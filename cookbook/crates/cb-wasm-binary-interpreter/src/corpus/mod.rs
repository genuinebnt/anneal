//! Data the checks run on: the hand-written test modules and the random expression generator. Both the demo binary
//! and the tests use them, and so does the fuzzer, which mutates the test modules.

pub mod modules;
pub(crate) mod random_expr;

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 11) % n as u64) as usize
    }
    pub(crate) fn interesting32(&mut self) -> i32 {
        let pool = [0, 1, -1, 2, 31, 32, 33, i32::MAX, i32::MIN, 255, -256];
        if self.below(3) == 0 {
            pool[self.below(pool.len())]
        } else {
            self.next() as i32 >> self.below(30)
        }
    }
    pub(crate) fn interesting64(&mut self) -> i64 {
        let pool = [
            0,
            1,
            -1,
            63,
            64,
            65,
            i64::MAX,
            i64::MIN,
            i32::MAX as i64,
            i32::MIN as i64,
        ];
        if self.below(3) == 0 {
            pool[self.below(pool.len())]
        } else {
            self.next() as i64 >> self.below(60)
        }
    }
}
