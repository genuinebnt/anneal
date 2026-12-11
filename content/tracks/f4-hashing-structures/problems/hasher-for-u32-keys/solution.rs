use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// A hasher for maps keyed by `u32`. `HashMap` calls `write_u32` once per key, then `finish`.
#[derive(Default)]
pub struct U32Hasher {
    state: u64,
}

impl Hasher for U32Hasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state = (self.state.rotate_left(5) ^ b as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.state = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn finish(&self) -> u64 {
        self.state.rotate_left(26)
    }
}

/// A `HashMap` with `u32` keys that uses it.
pub type FastMap<V> = HashMap<u32, V, BuildHasherDefault<U32Hasher>>;
