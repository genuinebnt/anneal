//! Layer (a): ASN.1 DER (ITU-T X.690). Every value is TAG | LENGTH | VALUE. DER is the canonical subset of BER, and
//! canonical matters because signatures cover the exact bytes. The decoder is STRICT: it rejects non-minimal and
//! indefinite lengths, non-minimal integers, bad OIDs, nesting deeper than [`MAX_DEPTH`] and trailing bytes. The
//! encoder is its inverse.

#[derive(Debug, Clone, PartialEq)]
pub enum Der {
    Bool(bool),
    Int(Vec<u8>), // minimal two's complement, big-endian
    BitString { unused: u8, bytes: Vec<u8> },
    Octets(Vec<u8>),
    Null,
    Oid(Vec<u32>),
    Utf8(String),
    Printable(String),
    Ia5(String),
    UtcTime(String),
    GenTime(String),
    Seq(Vec<Der>),
    Set(Vec<Der>),
    Ctx(u8, Vec<Der>),    // [n] constructed (EXPLICIT tagging)
    CtxPrim(u8, Vec<u8>), // [n] primitive (IMPLICIT tagging)
}

#[derive(Debug, Clone, PartialEq)]
pub enum DerError {
    Truncated,
    BadLength(&'static str),
    BadTag(&'static str),
    Invalid(&'static str),
    Trailing,
    TooDeep,
}
const MAX_DEPTH: usize = 12;

impl Der {
    pub(crate) fn uint(v: u64) -> Der {
        Der::uint_bytes(&v.to_be_bytes())
    }
    /// Unsigned big-endian bytes -> canonical INTEGER (strip leading zeros, add one if the top bit is set).
    fn uint_bytes(b: &[u8]) -> Der {
        let s = match b.iter().position(|&x| x != 0) {
            Some(i) => &b[i..],
            None => &[],
        };
        let mut v = Vec::new();
        if s.is_empty() || s[0] & 0x80 != 0 {
            v.push(0);
        }
        v.extend(s);
        Der::Int(v)
    }
}

fn enc_len(n: usize, out: &mut Vec<u8>) {
    if n < 128 {
        out.push(n as u8);
    } else {
        let b = n.to_be_bytes();
        let s = b.iter().position(|&x| x != 0).unwrap();
        out.push(0x80 | (b.len() - s) as u8);
        out.extend(&b[s..]);
    }
}
pub(crate) fn tlv(id: u8, content: &[u8]) -> Vec<u8> {
    let mut v = vec![id];
    enc_len(content.len(), &mut v);
    v.extend(content);
    v
}
fn base128(mut n: u64, out: &mut Vec<u8>) {
    let mut tmp = vec![(n & 0x7f) as u8];
    n >>= 7;
    while n > 0 {
        tmp.push(0x80 | (n & 0x7f) as u8);
        n >>= 7;
    }
    tmp.reverse();
    out.extend(tmp);
}

pub fn encode(d: &Der) -> Vec<u8> {
    let list = |v: &[Der]| v.iter().flat_map(encode).collect::<Vec<u8>>();
    match d {
        Der::Bool(b) => tlv(0x01, &[if *b { 0xff } else { 0 }]),
        Der::Int(v) => tlv(0x02, v),
        Der::BitString { unused, bytes } => tlv(0x03, &[&[*unused][..], bytes].concat()),
        Der::Octets(v) => tlv(0x04, v),
        Der::Null => tlv(0x05, &[]),
        Der::Oid(a) => {
            let mut c = Vec::new();
            base128(a[0] as u64 * 40 + a[1] as u64, &mut c);
            for &x in &a[2..] {
                base128(x as u64, &mut c);
            }
            tlv(0x06, &c)
        }
        Der::Utf8(s) => tlv(0x0c, s.as_bytes()),
        Der::Printable(s) => tlv(0x13, s.as_bytes()),
        Der::Ia5(s) => tlv(0x16, s.as_bytes()),
        Der::UtcTime(s) => tlv(0x17, s.as_bytes()),
        Der::GenTime(s) => tlv(0x18, s.as_bytes()),
        Der::Seq(v) => tlv(0x30, &list(v)),
        Der::Set(v) => tlv(0x31, &list(v)),
        Der::Ctx(n, v) => tlv(0xa0 | n, &list(v)),
        Der::CtxPrim(n, v) => tlv(0x80 | n, v),
    }
}

fn printable_ok(s: &[u8]) -> bool {
    s.iter()
        .all(|&c| c.is_ascii_alphanumeric() || b" '()+,-./:=?".contains(&c))
}

/// Decode one TLV from the front of `input`; returns the value and the remaining bytes.
fn decode_one(input: &[u8], depth: usize) -> Result<(Der, &[u8]), DerError> {
    if depth > MAX_DEPTH {
        return Err(DerError::TooDeep);
    }
    let (&id, rest) = input.split_first().ok_or(DerError::Truncated)?;
    if id & 0x1f == 0x1f {
        return Err(DerError::BadTag("high-tag-number form not supported"));
    }
    let (&l0, rest) = rest.split_first().ok_or(DerError::Truncated)?;
    let (len, rest) = if l0 < 0x80 {
        (l0 as usize, rest)
    } else if l0 == 0x80 {
        return Err(DerError::BadLength("indefinite length is BER, not DER"));
    } else if l0 == 0xff {
        return Err(DerError::BadLength("reserved length octet"));
    } else {
        let n = (l0 & 0x7f) as usize;
        if n > 4 {
            return Err(DerError::BadLength("length too large"));
        }
        if rest.len() < n {
            return Err(DerError::Truncated);
        }
        let v = rest[..n].iter().fold(0usize, |a, &b| a << 8 | b as usize);
        if rest[0] == 0 || v < 128 {
            return Err(DerError::BadLength("non-minimal length encoding"));
        }
        (v, &rest[n..])
    };
    if rest.len() < len {
        return Err(DerError::Truncated);
    }
    let (c, rest) = rest.split_at(len);
    let constructed = id & 0x20 != 0;
    let tag = id & 0x1f;
    let children = |c: &[u8]| -> Result<Vec<Der>, DerError> {
        let mut out = Vec::new();
        let mut r = c;
        while !r.is_empty() {
            let (d, n) = decode_one(r, depth + 1)?;
            out.push(d);
            r = n;
        }
        Ok(out)
    };
    let prim = |ok: bool| {
        if ok {
            Ok(())
        } else {
            Err(DerError::BadTag(
                "wrong primitive/constructed form for this type",
            ))
        }
    };
    let v = match id >> 6 {
        0 => match tag {
            0x01 => {
                prim(!constructed)?;
                match c {
                    [0] => Der::Bool(false),
                    [0xff] => Der::Bool(true),
                    _ => return Err(DerError::Invalid("BOOLEAN must be 00 or FF")),
                }
            }
            0x02 => {
                prim(!constructed)?;
                if c.is_empty()
                    || (c.len() > 1
                        && ((c[0] == 0 && c[1] & 0x80 == 0) || (c[0] == 0xff && c[1] & 0x80 != 0)))
                {
                    return Err(DerError::Invalid("INTEGER empty or not minimal"));
                }
                Der::Int(c.to_vec())
            }
            0x03 => {
                prim(!constructed)?;
                let (&u, b) = c
                    .split_first()
                    .ok_or(DerError::Invalid("empty BIT STRING"))?;
                if u > 7
                    || (b.is_empty() && u != 0)
                    || b.last()
                        .is_some_and(|&l| u > 0 && l & ((1u8 << u) - 1) != 0)
                {
                    return Err(DerError::Invalid("bad BIT STRING padding"));
                }
                Der::BitString {
                    unused: u,
                    bytes: b.to_vec(),
                }
            }
            0x04 => {
                prim(!constructed)?;
                Der::Octets(c.to_vec())
            }
            0x05 => {
                prim(!constructed)?;
                if !c.is_empty() {
                    return Err(DerError::Invalid("NULL with content"));
                }
                Der::Null
            }
            0x06 => {
                prim(!constructed)?;
                let mut subs: Vec<u64> = Vec::new();
                let mut cur: u64 = 0;
                let mut start = true;
                for &b in c {
                    if start && b == 0x80 {
                        return Err(DerError::Invalid("OID subidentifier not minimal"));
                    }
                    start = false;
                    cur = cur
                        .checked_mul(128)
                        .ok_or(DerError::Invalid("OID arc overflow"))?
                        | (b & 0x7f) as u64;
                    if cur > u32::MAX as u64 + 80 {
                        return Err(DerError::Invalid("OID arc too large"));
                    }
                    if b & 0x80 == 0 {
                        subs.push(cur);
                        cur = 0;
                        start = true;
                    }
                }
                if !start || subs.is_empty() {
                    return Err(DerError::Invalid("OID truncated or empty"));
                }
                let f = subs[0];
                let (a, b) = if f < 40 {
                    (0, f)
                } else if f < 80 {
                    (1, f - 40)
                } else {
                    (2, f - 80)
                };
                let mut arcs = vec![
                    a as u32,
                    u32::try_from(b).map_err(|_| DerError::Invalid("OID arc too large"))?,
                ];
                for &s in &subs[1..] {
                    arcs.push(
                        u32::try_from(s).map_err(|_| DerError::Invalid("OID arc too large"))?,
                    );
                }
                Der::Oid(arcs)
            }
            0x0c | 0x13 | 0x16 | 0x17 | 0x18 => {
                prim(!constructed)?;
                let s =
                    std::str::from_utf8(c).map_err(|_| DerError::Invalid("string is not UTF-8"))?;
                match tag {
                    0x13 if !printable_ok(c) => {
                        return Err(DerError::Invalid("PrintableString charset"));
                    }
                    0x16 if !c.is_ascii() => {
                        return Err(DerError::Invalid("IA5String must be ASCII"));
                    }
                    0x17 if !(c.len() == 13
                        && c[..12].iter().all(u8::is_ascii_digit)
                        && c[12] == b'Z') =>
                    {
                        return Err(DerError::Invalid("UTCTime must be YYMMDDHHMMSSZ"));
                    }
                    0x18 if !(c.len() == 15
                        && c[..14].iter().all(u8::is_ascii_digit)
                        && c[14] == b'Z') =>
                    {
                        return Err(DerError::Invalid("GeneralizedTime must be YYYYMMDDHHMMSSZ"));
                    }
                    _ => {}
                }
                match tag {
                    0x0c => Der::Utf8(s.into()),
                    0x13 => Der::Printable(s.into()),
                    0x16 => Der::Ia5(s.into()),
                    0x17 => Der::UtcTime(s.into()),
                    _ => Der::GenTime(s.into()),
                }
            }
            0x10 => {
                prim(constructed)?;
                Der::Seq(children(c)?)
            }
            0x11 => {
                prim(constructed)?;
                Der::Set(children(c)?)
            }
            _ => return Err(DerError::BadTag("unsupported universal tag")),
        },
        2 if constructed => Der::Ctx(tag, children(c)?),
        2 => Der::CtxPrim(tag, c.to_vec()),
        _ => return Err(DerError::BadTag("application/private class not supported")),
    };
    Ok((v, rest))
}

pub fn decode(input: &[u8]) -> Result<Der, DerError> {
    let (d, rest) = decode_one(input, 0)?;
    if rest.is_empty() {
        Ok(d)
    } else {
        Err(DerError::Trailing)
    }
}

pub(crate) fn oid_str(a: &[u32]) -> String {
    a.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_are_minimal_two_s_complement() {
        assert_eq!(encode(&Der::Int(vec![0x7f])), [0x02, 0x01, 0x7f]);
        assert!(
            decode(&[0x02, 0x02, 0x00, 0x7f]).is_err(),
            "a leading 00 is only allowed before a set top bit"
        );
        assert!(decode(&[0x02, 0x02, 0x00, 0x80]).is_ok());
    }

    #[test]
    fn a_long_form_length_that_fits_the_short_form_is_rejected() {
        assert!(decode(&[0x04, 0x01, 0xaa]).is_ok());
        assert!(
            decode(&[0x04, 0x81, 0x01, 0xaa]).is_err(),
            "0x81 0x01 says 1 the long way"
        );
        assert!(
            decode(&[0x30, 0x80, 0x00, 0x00]).is_err(),
            "indefinite length is BER, not DER"
        );
    }

    #[test]
    fn trailing_bytes_and_deep_nesting_are_errors() {
        assert_eq!(decode(&[0x05, 0x00, 0x00]), Err(DerError::Trailing));
        let mut d = Der::Null;
        for _ in 0..MAX_DEPTH + 1 {
            d = Der::Seq(vec![d]);
        }
        assert_eq!(decode(&encode(&d)), Err(DerError::TooDeep));
    }
}
