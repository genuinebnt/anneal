//! String tag columns: each distinct string once (the dictionary), then (index, run) pairs as varints.

use std::collections::HashMap;

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn get_varint(b: &[u8], pos: &mut usize) -> Option<u64> {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let byte = *b.get(*pos)?;
        *pos += 1;
        v |= ((byte & 0x7f) as u64).checked_shl(shift)?;
        if byte & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}
pub(crate) fn encode_tags(col: &[String]) -> Vec<u8> {
    let mut dict: Vec<&str> = Vec::new();
    let mut ids: HashMap<&str, u64> = HashMap::new();
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for s in col {
        let id = *ids.entry(s.as_str()).or_insert_with(|| {
            dict.push(s.as_str());
            dict.len() as u64 - 1
        });
        match runs.last_mut() {
            Some((rid, n)) if *rid == id => *n += 1,
            _ => runs.push((id, 1)),
        }
    }
    let mut out = Vec::new();
    put_varint(&mut out, dict.len() as u64);
    for d in &dict {
        put_varint(&mut out, d.len() as u64);
        out.extend_from_slice(d.as_bytes());
    }
    put_varint(&mut out, runs.len() as u64);
    for (id, n) in runs {
        put_varint(&mut out, id);
        put_varint(&mut out, n);
    }
    out
}
pub(crate) fn decode_tags(b: &[u8]) -> Option<Vec<String>> {
    let mut pos = 0;
    let nd = get_varint(b, &mut pos)? as usize;
    let mut dict = Vec::new();
    for _ in 0..nd {
        let len = get_varint(b, &mut pos)? as usize;
        let s = std::str::from_utf8(b.get(pos..pos.checked_add(len)?)?).ok()?;
        dict.push(s.to_string());
        pos += len;
    }
    let nr = get_varint(b, &mut pos)?;
    let mut out = Vec::new();
    for _ in 0..nr {
        let (id, n) = (get_varint(b, &mut pos)? as usize, get_varint(b, &mut pos)?);
        out.extend(std::iter::repeat_n(dict.get(id)?.clone(), n as usize));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_round_trip_at_byte_boundaries() {
        for v in [0, 127, 128, 16_383, 16_384, u64::MAX] {
            let mut b = Vec::new();
            put_varint(&mut b, v);
            let mut pos = 0;
            assert_eq!(get_varint(&b, &mut pos), Some(v));
            assert_eq!(pos, b.len());
        }
    }

    #[test]
    fn a_long_run_of_one_tag_costs_a_few_bytes() {
        let col = vec!["web-01".to_string(); 10_000];
        let b = encode_tags(&col);
        assert!(b.len() < 20, "{} bytes", b.len());
        assert_eq!(decode_tags(&b).unwrap(), col);
    }
}
