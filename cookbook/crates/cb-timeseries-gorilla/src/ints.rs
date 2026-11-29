//! Integer columns: zigzag maps signed to unsigned, then simple8b packs many small values into one 64-bit word.
//! Deltas (order 1) or deltas of deltas (order 2) make the values small first.

// (values per word, bits per value); selector 0/1 = runs of zeros (zero payload bits).
const SEL: [(usize, u32); 16] = [
    (240, 0),
    (120, 0),
    (60, 1),
    (30, 2),
    (20, 3),
    (15, 4),
    (12, 5),
    (10, 6),
    (8, 7),
    (7, 8),
    (6, 10),
    (5, 12),
    (4, 15),
    (3, 20),
    (2, 30),
    (1, 60),
];
pub(crate) fn simple8b_pack(vals: &[u64]) -> Option<Vec<u64>> {
    if vals.iter().any(|&v| v >= 1 << 60) {
        return None;
    }
    let (mut out, mut i) = (Vec::new(), 0);
    while i < vals.len() {
        for (s, &(n, bits)) in SEL.iter().enumerate() {
            if n > vals.len() - i {
                continue;
            }
            let chunk = &vals[i..i + n];
            let fits = if bits == 0 {
                chunk.iter().all(|&v| v == 0)
            } else {
                chunk.iter().all(|&v| v < 1 << bits)
            };
            if fits {
                let mut word = (s as u64) << 60;
                if bits > 0 {
                    for (j, &v) in chunk.iter().enumerate() {
                        word |= v << (j as u32 * bits);
                    }
                }
                out.push(word);
                i += n;
                break;
            }
        }
    }
    Some(out)
}
pub(crate) fn simple8b_unpack(words: &[u64], count: usize) -> Option<Vec<u64>> {
    let mut out = Vec::with_capacity(count);
    for &word in words {
        let (n, bits) = SEL[(word >> 60) as usize];
        for j in 0..n {
            out.push(if bits == 0 {
                0
            } else {
                (word >> (j as u32 * bits)) & ((1 << bits) - 1)
            });
        }
    }
    (out.len() == count).then_some(out)
}
pub(crate) fn zigzag(x: i64) -> u64 {
    ((x << 1) ^ (x >> 63)) as u64
}
pub(crate) fn unzigzag(u: u64) -> i64 {
    ((u >> 1) as i64) ^ -((u & 1) as i64)
}
/// `order` 1 = delta, 2 = delta-of-delta (right for timestamps). Layout: count u32 | order u8 | mode u8 | first i64 | payload.
pub(crate) fn encode_ints(vals: &[i64], order: u8) -> Vec<u8> {
    // Exact formulation: out[0]=vals[0]; residuals r1[i]=v[i]-v[i-1] (i>=1); order 2: r2[i]=r1[i]-r1[i-1] (i>=2), r2[1]=r1[1].
    let mut resid: Vec<i64> = Vec::new();
    if !vals.is_empty() {
        let r1: Vec<i64> = vals.windows(2).map(|p| p[1].wrapping_sub(p[0])).collect();
        resid = if order >= 2 {
            r1.iter()
                .enumerate()
                .map(|(i, &x)| if i == 0 { x } else { x.wrapping_sub(r1[i - 1]) })
                .collect()
        } else {
            r1
        };
    }
    let zz: Vec<u64> = resid.iter().map(|&x| zigzag(x)).collect();
    let mut out = (vals.len() as u32).to_le_bytes().to_vec();
    out.push(order);
    out.extend_from_slice(&vals.first().copied().unwrap_or(0).to_le_bytes());
    match simple8b_pack(&zz) {
        Some(words) => {
            out.push(0);
            words
                .iter()
                .for_each(|w| out.extend_from_slice(&w.to_le_bytes()));
        }
        None => {
            out.push(1);
            zz.iter()
                .for_each(|w| out.extend_from_slice(&w.to_le_bytes()));
        }
    }
    out
}
pub(crate) fn decode_ints(b: &[u8]) -> Option<Vec<i64>> {
    if b.len() < 14 {
        return None;
    }
    let count = u32::from_le_bytes(b[0..4].try_into().ok()?) as usize;
    let (order, first, mode) = (b[4], i64::from_le_bytes(b[5..13].try_into().ok()?), b[13]);
    let words: Vec<u64> = b[14..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| u64::from_le_bytes(*c))
        .collect();
    if count == 0 {
        return Some(vec![]);
    }
    let zz = if mode == 0 {
        simple8b_unpack(&words, count - 1)?
    } else {
        words
    };
    if zz.len() != count - 1 {
        return None;
    }
    let mut r: Vec<i64> = zz.into_iter().map(unzigzag).collect();
    if order >= 2 {
        for i in 1..r.len() {
            r[i] = r[i].wrapping_add(r[i - 1]);
        }
    }
    let mut out = vec![first];
    for x in r {
        out.push(out.last().unwrap().wrapping_add(x));
    }
    Some(out)
}
