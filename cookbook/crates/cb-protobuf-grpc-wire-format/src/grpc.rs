//! gRPC framing. Each message is [compressed flag: 1 byte][length: 4 bytes big endian][bytes], carried in HTTP/2 DATA
//! frames whose boundaries are unrelated to message boundaries, so the [`Deframer`] reassembles across any chunking.
//! Also the `grpc-timeout` header and the percent-encoded `grpc-message` trailer.

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Code {
    Ok = 0,
    Cancelled = 1,
    InvalidArgument = 3,
    DeadlineExceeded = 4,
    ResourceExhausted = 8,
    Internal = 13,
}
pub fn frame_message(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0]; // not compressed
    out.extend((payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}
/// Reassembles messages from arbitrary chunks.
#[derive(Default)]
pub struct Deframer {
    pub(crate) buffer: Vec<u8>,
}
impl Deframer {
    const MAX_MESSAGE: usize = 1 << 16;
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, Code> {
        self.buffer.extend_from_slice(chunk);
        let mut out = vec![];
        while self.buffer.len() >= 5 {
            if self.buffer[0] != 0 {
                return Err(Code::Internal); // compressed with no negotiated grpc-encoding, or a corrupt flag
            }
            let n = u32::from_be_bytes(self.buffer[1..5].try_into().unwrap()) as usize;
            if n > Self::MAX_MESSAGE {
                return Err(Code::ResourceExhausted); // refused from the 5-byte header, before buffering the body
            }
            if self.buffer.len() < 5 + n {
                break;
            }
            out.push(self.buffer[5..5 + n].to_vec());
            self.buffer.drain(..5 + n);
        }
        Ok(out)
    }
    /// A stream that ends in the middle of a message is broken.
    pub fn finish(&self) -> Result<(), Code> {
        if self.buffer.is_empty() {
            Ok(())
        } else {
            Err(Code::Internal)
        }
    }
}
const UNITS: [(char, u64); 6] = [
    ('n', 1),
    ('u', 1_000),
    ('m', 1_000_000),
    ('S', 1_000_000_000),
    ('M', 60_000_000_000),
    ('H', 3_600_000_000_000),
];
/// At most 8 digits: use the finest unit that fits, rounding UP so the deadline is never shortened to zero.
pub fn encode_timeout(nanos: u64) -> String {
    for (unit, size) in UNITS {
        let v = nanos.div_ceil(size);
        if v < 100_000_000 {
            return format!("{v}{unit}");
        }
    }
    "99999999H".to_string()
}
pub fn parse_timeout(s: &str) -> Option<u64> {
    let unit = s.chars().last()?;
    let digits = &s[..s.len() - unit.len_utf8()];
    if digits.is_empty() || digits.len() > 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let size = UNITS.iter().find(|u| u.0 == unit)?.1;
    Some(digits.parse::<u64>().ok()?.saturating_mul(size))
}
/// `grpc-message`: printable ASCII except '%' goes as is, every other byte as %XX.
pub(crate) fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if (0x20..=0x7e).contains(&b) && b != b'%' {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    // One hex digit at a time. `u8::from_str_radix` would also take a sign, so "%+1" would decode.
    let nibble = |j: usize| b.get(j).and_then(|&c| char::from(c).to_digit(16));
    while i < b.len() {
        let escaped = (b[i] == b'%')
            .then(|| nibble(i + 1).zip(nibble(i + 2)))
            .flatten()
            .map(|(hi, lo)| (hi * 16 + lo) as u8);
        out.push(escaped.unwrap_or(b[i])); // invalid escapes pass through rather than losing the error text
        i += if escaped.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_come_out_whole_whatever_the_chunking() {
        let mut wire = frame_message(b"hello");
        wire.extend(frame_message(b""));
        assert_eq!(
            &wire[..5],
            [0, 0, 0, 0, 5],
            "flag byte, then a 4-byte big-endian length"
        );
        let mut d = Deframer::default();
        let mut got = vec![];
        for b in &wire {
            got.extend(d.push(std::slice::from_ref(b)).unwrap());
        }
        assert_eq!(got, [b"hello".to_vec(), vec![]]);
        assert!(d.finish().is_ok());
    }

    #[test]
    fn a_stream_that_ends_mid_message_is_an_error() {
        let mut d = Deframer::default();
        d.push(&frame_message(b"hello")[..7]).unwrap();
        assert!(d.finish().is_err());
    }

    #[test]
    fn timeouts_use_at_most_eight_digits() {
        assert_eq!(encode_timeout(1_500_000), "1500000n");
        assert_eq!(parse_timeout("1500000n"), Some(1_500_000));
        assert_eq!(parse_timeout("2S"), Some(2_000_000_000));
        assert_eq!(parse_timeout("123456789m"), None, "nine digits");
        assert_eq!(parse_timeout("5x"), None);
    }

    #[test]
    fn a_bad_percent_escape_passes_through() {
        assert_eq!(percent_decode("50%25 done%0A"), "50% done\n");
        assert_eq!(
            percent_decode("%+1 and %-1"),
            "%+1 and %-1",
            "a sign is not a hex digit"
        );
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }
}
