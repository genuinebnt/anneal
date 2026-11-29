//! The primitives, from scratch with std only, so you can see them: SHA-256 (its constants derived from the roots of
//! primes), SHA-1, HMAC, PBKDF2-HMAC-SHA256, HOTP and TOTP, a constant-time compare, hex and base32. The checks prove
//! them against published vectors. Production code uses maintained crates (`argon2`, `hmac`, `sha2`, `totp-rs`).

fn md_pad(data: &[u8]) -> Vec<u8> {
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    m
}

/// floor(root_n(p * 2^(32*n))) mod 2^32 = first 32 fractional bits of the n-th root of p. Integer-only, exact.
fn frac_root(p: u128, n: u32) -> u32 {
    let (mut lo, mut hi) = (0u128, 1u128 << 40);
    let target = p << (32 * n);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if mid.checked_pow(n).is_some_and(|v| v <= target) {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    lo as u32
}
fn first_primes(n: usize) -> Vec<u128> {
    let mut v = vec![];
    let mut c = 2u128;
    while v.len() < n {
        if v.iter().all(|p| !c.is_multiple_of(*p)) {
            v.push(c);
        }
        c += 1;
    }
    v
}
pub(crate) fn sha256(data: &[u8]) -> Vec<u8> {
    let primes = first_primes(64);
    let k: Vec<u32> = primes.iter().map(|p| frac_root(*p, 3)).collect(); // cube roots of the first 64 primes
    let mut h: Vec<u32> = primes[..8].iter().map(|p| frac_root(*p, 2)).collect(); // square roots of the first 8
    for chunk in md_pad(data).chunks(64) {
        let mut w = [0u32; 64];
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes(b.try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]];
        for i in 0..64 {
            let [a, b, c, d, e, f, g, hh] = v;
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (hv, x) in h.iter_mut().zip(v) {
            *hv = hv.wrapping_add(x);
        }
    }
    h.iter().flat_map(|x| x.to_be_bytes()).collect()
}
pub(crate) fn sha1(data: &[u8]) -> Vec<u8> {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for chunk in md_pad(data).chunks(64) {
        let mut w = [0u32; 80];
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes(b.try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a827999u32),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (hv, x) in h.iter_mut().zip([a, b, c, d, e]) {
            *hv = hv.wrapping_add(x);
        }
    }
    h.iter().flat_map(|x| x.to_be_bytes()).collect()
}
pub(crate) fn hmac(hash: fn(&[u8]) -> Vec<u8>, key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut k = if key.len() > 64 {
        hash(key)
    } else {
        key.to_vec()
    };
    k.resize(64, 0);
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(msg);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend(hash(&inner));
    hash(&outer)
}
pub(crate) fn pbkdf2_sha256(pw: &[u8], salt: &[u8], iters: u32, dk_len: usize) -> Vec<u8> {
    let mut out = vec![];
    for block in 1u32.. {
        if out.len() >= dk_len {
            break;
        }
        let mut s = salt.to_vec();
        s.extend_from_slice(&block.to_be_bytes());
        let mut u = hmac(sha256, pw, &s);
        let mut t = u.clone();
        for _ in 1..iters {
            u = hmac(sha256, pw, &u);
            t.iter_mut().zip(&u).for_each(|(a, b)| *a ^= b);
        }
        out.extend(t);
    }
    out.truncate(dk_len);
    out
}
pub(crate) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    // no early exit: time depends on length only. Production: `subtle::ConstantTimeEq`.
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub(crate) fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}
const B32: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
pub(crate) fn b32_encode(data: &[u8]) -> String {
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0);
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            out.push(B32[((buf >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}
pub(crate) fn b32_decode(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (vec![], 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = B32.iter().position(|x| *x == c.to_ascii_uppercase())? as u32;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            out.push((buf >> (bits - 8)) as u8);
            bits -= 8;
        }
    }
    Some(out)
}
pub(crate) fn hotp(key: &[u8], counter: u64, digits: u32) -> u32 {
    let mac = hmac(sha1, key, &counter.to_be_bytes());
    let o = (mac[19] & 0xf) as usize; // dynamic truncation (RFC 4226 section 5.3)
    let bin = u32::from_be_bytes([mac[o] & 0x7f, mac[o + 1], mac[o + 2], mac[o + 3]]);
    bin % 10u32.pow(digits)
}
pub(crate) fn totp(key: &[u8], unix: u64, digits: u32) -> u32 {
    hotp(key, unix / 30, digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sha256_constants_come_from_the_roots_of_primes() {
        // the first word of the initial hash value, and the first round constant, as FIPS 180-4 lists them
        assert_eq!(frac_root(2, 2), 0x6a09e667);
        assert_eq!(frac_root(2, 3), 0x428a2f98);
    }

    #[test]
    fn sha1_of_nothing() {
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    #[test]
    fn base32_and_hex_round_trip() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(b32_decode(&b32_encode(&bytes)).unwrap(), bytes);
        assert_eq!(unhex(&hex(&bytes)), bytes);
        assert!(b32_decode("not base32!").is_none());
    }
}
