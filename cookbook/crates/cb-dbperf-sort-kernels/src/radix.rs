//! LSD radix sort on u64 with 8-bit digits. A pass whose digit is the same for every key is skipped.

/// Sort `v` ascending. Returns how many of the 8 passes ran.
pub fn lsd_u64(v: &mut Vec<u64>) -> usize {
    let n = v.len();
    if n < 2 {
        return 0;
    }
    // One scan builds all 8 histograms.
    let mut hist = vec![[0usize; 256]; 8];
    for &x in v.iter() {
        for (d, h) in hist.iter_mut().enumerate() {
            h[((x >> (8 * d)) & 255) as usize] += 1;
        }
    }
    let mut buf = vec![0u64; n];
    let mut passes = 0;
    for (d, h) in hist.iter().enumerate() {
        if h.iter().any(|&c| c == n) {
            continue; // every key has the same byte here
        }
        let mut pos = [0usize; 256];
        let mut s = 0;
        for i in 0..256 {
            pos[i] = s;
            s += h[i];
        }
        for &x in v.iter() {
            let b = ((x >> (8 * d)) & 255) as usize;
            buf[pos[b]] = x;
            pos[b] += 1;
        }
        std::mem::swap(v, &mut buf);
        passes += 1;
    }
    passes
}
