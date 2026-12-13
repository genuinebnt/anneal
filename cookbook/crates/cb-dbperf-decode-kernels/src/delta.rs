//! Delta coding. `stride` is the distance between a value and the one it is a difference from: 1 is the usual sequence
//! (every value waits for the one before: a dependency chain), 8 matches the 8 lanes (eight independent chains).

pub fn encode(values: &[u32], stride: usize) -> Vec<u32> {
    (0..values.len()).map(|i| if i < stride { values[i] } else { values[i].wrapping_sub(values[i - stride]) }).collect()
}

pub fn decode(deltas: &[u32], stride: usize, out: &mut Vec<u32>) {
    out.clear();
    out.extend_from_slice(deltas);
    for i in stride..out.len() {
        out[i] = out[i].wrapping_add(out[i - stride]);
    }
}

/// Stride 8 written so each step handles all eight chains with one wide add.
pub fn decode_stride8(deltas: &[u32], out: &mut Vec<u32>) {
    out.clear();
    out.extend_from_slice(deltas);
    let n = out.len();
    let mut i = 8;
    while i + 8 <= n {
        let (head, tail) = out.split_at_mut(i);
        let prev = &head[i - 8..i];
        for l in 0..8 {
            tail[l] = tail[l].wrapping_add(prev[l]);
        }
        i += 8;
    }
    while i < n {
        out[i] = out[i].wrapping_add(out[i - 8]);
        i += 1;
    }
}
