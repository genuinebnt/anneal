//! The posting codec. A posting list is stored as gaps (each doc id and position minus the one before it), and each
//! gap as a LEB128 varint, so most numbers take one byte. Decoding trusts nothing: a truncated varint, an
//! overflow, a value that does not move forward or trailing bytes is an error, never a panic.

// ---------- varint + delta posting codec ----------

/// LEB128 varint (see bytes): 7 bits per byte, high bit = continuation.
fn put_varint(mut n: u32, out: &mut Vec<u8>) {
    while n >= 0x80 {
        out.push((n & 0x7f) as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

pub(crate) fn get_varint(buf: &[u8], pos: &mut usize) -> Result<u32, &'static str> {
    let mut value = 0u32;
    for shift in (0..35).step_by(7) {
        let b = *buf.get(*pos).ok_or("truncated varint")?;
        *pos += 1;
        if shift == 28 && b > 0x0f {
            return Err("varint overflows u32"); // the fifth byte has room for 4 more bits only
        }
        value |= u32::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("varint too long")
}

/// One document's occurrences of a term. `tf` is just `positions.len()`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Posting {
    pub(crate) doc: u32,
    pub(crate) positions: Vec<u32>,
}

/// Layout: `n_docs, then per doc: doc_delta, tf, pos_delta * tf`. Both docs and positions are ascending, so
/// every stored number is a small gap rather than a large absolute value.
pub(crate) fn encode_postings(list: &[Posting]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(list.len() as u32, &mut out);
    let mut prev_doc = 0;
    for p in list {
        put_varint(p.doc - prev_doc, &mut out);
        prev_doc = p.doc;
        put_varint(p.positions.len() as u32, &mut out);
        let mut prev_pos = 0;
        for &pos in &p.positions {
            put_varint(pos - prev_pos, &mut out);
            prev_pos = pos;
        }
    }
    out
}

/// Adds a decoded gap. Only the first gap of a list may be 0: later ones must move strictly forward.
fn add_gap(prev: u32, gap: u32, first: bool) -> Result<u32, &'static str> {
    if gap == 0 && !first {
        return Err("values are not ascending");
    }
    prev.checked_add(gap).ok_or("value overflows u32")
}

pub(crate) fn decode_postings(buf: &[u8]) -> Result<Vec<Posting>, &'static str> {
    let mut pos = 0;
    let n = get_varint(buf, &mut pos)?;
    let (mut doc, mut list) = (0u32, Vec::new());
    for i in 0..n {
        doc = add_gap(doc, get_varint(buf, &mut pos)?, i == 0)?;
        let tf = get_varint(buf, &mut pos)?;
        if tf == 0 {
            return Err("posting without positions");
        }
        let (mut p, mut positions) = (0u32, Vec::new());
        for j in 0..tf {
            p = add_gap(p, get_varint(buf, &mut pos)?, j == 0)?;
            positions.push(p);
        }
        list.push(Posting { doc, positions });
    }
    if pos == buf.len() {
        Ok(list)
    } else {
        Err("trailing bytes")
    }
}

/// What the same postings would cost as a flat `Vec<u32>` of `[doc, tf, positions...]`.
pub(crate) fn plain_size(list: &[Posting]) -> usize {
    list.iter().map(|p| 4 * (2 + p.positions.len())).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(n: u32) -> Vec<u8> {
        let mut out = Vec::new();
        put_varint(n, &mut out);
        out
    }

    #[test]
    fn small_numbers_take_one_byte_and_u32_max_five() {
        assert_eq!(varint(0), [0]);
        assert_eq!(varint(127), [127]);
        assert_eq!(varint(128), [0x80, 1]);
        assert_eq!(varint(u32::MAX).len(), 5);
        let mut at = 0;
        assert_eq!(get_varint(&varint(300), &mut at), Ok(300));
        assert_eq!(at, 2);
    }

    #[test]
    fn gaps_make_postings_small() {
        let list = vec![
            Posting {
                doc: 1000,
                positions: vec![3, 4, 9],
            },
            Posting {
                doc: 1001,
                positions: vec![0],
            },
        ];
        let bytes = encode_postings(&list);
        // count, then (doc gap of 1000 = 2 bytes, tf, three position gaps), then (gap 1, tf, one position)
        assert_eq!(bytes.len(), 1 + (2 + 1 + 3) + (1 + 1 + 1));
        assert!(bytes.len() < plain_size(&list));
        assert_eq!(decode_postings(&bytes).unwrap(), list);
    }

    #[test]
    fn decoding_rejects_trailing_bytes_and_an_empty_buffer() {
        let mut bytes = encode_postings(&[Posting {
            doc: 5,
            positions: vec![1],
        }]);
        bytes.push(0);
        assert_eq!(decode_postings(&bytes), Err("trailing bytes"));
        assert_eq!(decode_postings(&[]), Err("truncated varint"));
        assert_eq!(decode_postings(&[0]), Ok(vec![]));
    }
}
