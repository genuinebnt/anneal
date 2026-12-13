//! Normalized keys: turn a multi-column ORDER BY into bytes whose memcmp order is the row order.
//!
//! Rules: signed ints flip the sign bit and go big-endian; floats flip the sign bit (or all bits if negative);
//! NULL is a leading flag byte; strings escape 0x00 as 0x00 0xFF and end with 0x00 0x00; DESC inverts every
//! byte of that column.

use std::cmp::Ordering;

#[derive(Clone, Debug)]
pub struct Row {
    pub a: i64,
    pub b: Option<f64>,
    pub s: String,
}

/// The comparator a naive engine would run: a ASC, b DESC NULLS FIRST, s ASC.
pub fn compare(x: &Row, y: &Row) -> Ordering {
    x.a.cmp(&y.a)
        .then_with(|| match (x.b, y.b) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(p), Some(q)) => q.total_cmp(&p),
        })
        .then_with(|| x.s.as_bytes().cmp(y.s.as_bytes()))
}

fn put_i64(out: &mut Vec<u8>, v: i64, desc: bool) {
    let mut b = ((v as u64) ^ (1 << 63)).to_be_bytes();
    if desc {
        b.iter_mut().for_each(|x| *x = !*x);
    }
    out.extend_from_slice(&b);
}

fn put_f64(out: &mut Vec<u8>, v: f64, desc: bool) {
    let bits = v.to_bits();
    let t = if bits >> 63 == 1 { !bits } else { bits ^ (1 << 63) };
    let mut b = t.to_be_bytes();
    if desc {
        b.iter_mut().for_each(|x| *x = !*x);
    }
    out.extend_from_slice(&b);
}

/// Encode a row. NULLs of `b` sort first under DESC: flag 0 for NULL, 1 for a value, then the inverted value.
pub fn encode(r: &Row) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + r.s.len());
    put_i64(&mut out, r.a, false);
    match r.b {
        None => out.push(0),
        Some(v) => {
            out.push(1);
            put_f64(&mut out, v, true);
        }
    }
    for &c in r.s.as_bytes() {
        out.push(c);
        if c == 0 {
            out.push(0xFF);
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// A fixed-width key for rows where only (a, b) order matters or ties are broken elsewhere:
/// a as 8 bytes, b as flag + 7 bytes of a truncated order-preserving float, packed into a u128 with the row index below.
/// Truncation loses ties only: equal keys fall back to the full comparator in `sort_packed`.
pub fn pack(r: &Row) -> u128 {
    let mut v = Vec::with_capacity(16);
    put_i64(&mut v, r.a, false);
    match r.b {
        None => v.push(0),
        Some(x) => {
            v.push(1);
            put_f64(&mut v, x, true);
        }
    }
    let mut buf = [0u8; 16];
    let n = v.len().min(16);
    buf[..n].copy_from_slice(&v[..n]);
    u128::from_be_bytes(buf)
}

/// Sort row indices by comparator (what a naive engine does).
pub fn sort_comparator(rows: &[Row]) -> Vec<u32> {
    let mut idx: Vec<u32> = (0..rows.len() as u32).collect();
    idx.sort_unstable_by(|&i, &j| compare(&rows[i as usize], &rows[j as usize]).then(i.cmp(&j)));
    idx
}

/// Sort by one packed u128 per row, then fix up runs of equal packed keys with the full comparator.
pub fn sort_packed(rows: &[Row]) -> Vec<u32> {
    let mut v: Vec<(u128, u32)> = rows.iter().enumerate().map(|(i, r)| (pack(r), i as u32)).collect();
    v.sort_unstable();
    let mut idx: Vec<u32> = v.iter().map(|x| x.1).collect();
    let mut s = 0;
    while s < v.len() {
        let mut e = s + 1;
        while e < v.len() && v[e].0 == v[s].0 {
            e += 1;
        }
        if e - s > 1 {
            idx[s..e].sort_unstable_by(|&i, &j| compare(&rows[i as usize], &rows[j as usize]).then(i.cmp(&j)));
        }
        s = e;
    }
    idx
}

/// Sort by full normalized key bytes, one allocation per row.
pub fn sort_bytes(rows: &[Row]) -> Vec<u32> {
    let k: Vec<Vec<u8>> = rows.iter().map(encode).collect();
    let mut idx: Vec<u32> = (0..rows.len() as u32).collect();
    idx.sort_unstable_by(|&i, &j| k[i as usize].cmp(&k[j as usize]).then(i.cmp(&j)));
    idx
}
