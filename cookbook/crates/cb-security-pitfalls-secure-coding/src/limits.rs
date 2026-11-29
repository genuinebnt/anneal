//! Sizes and limits. Arithmetic that wraps or truncates before a comparison, a length field that asks for gigabytes,
//! a decompression bomb, recursion as deep as the sender likes, and a reused buffer that leaks the last request in
//! entirely safe Rust.
const MAX_BYTES: u32 = 4096;
/// `wrapping_mul` is what `*` does in a release build without overflow checks.
pub(crate) fn vuln_table_bytes(count: u32, item: u32) -> Option<u32> {
    let total = count.wrapping_mul(item);
    (total <= MAX_BYTES).then_some(total)
}
pub(crate) fn fixed_table_bytes(count: u32, item: u32) -> Option<u32> {
    count.checked_mul(item).filter(|&t| t <= MAX_BYTES)
}
pub(crate) fn vuln_accept_length(len: usize) -> bool {
    (len as u16) <= 1024 // truncates BEFORE comparing
}
pub(crate) fn fixed_accept_length(len: usize) -> bool {
    u16::try_from(len).is_ok_and(|l| l <= 1024)
}
/// Returns the bytes it WOULD reserve (we do not really allocate gigabytes in a test).
pub(crate) fn vuln_reservation(input: &[u8]) -> Option<u64> {
    Some(u64::from(u32::from_be_bytes(
        input.get(..4)?.try_into().ok()?,
    )))
}
pub(crate) fn fixed_reservation(input: &[u8]) -> Option<u64> {
    let claimed = vuln_reservation(input)?;
    (claimed <= (input.len() - 4) as u64).then_some(claimed) // cannot claim more than actually arrived
}
/// Run-length decoding of (count, byte) pairs, with an output cap enforced BEFORE growing.
pub(crate) fn rle_decode(input: &[u8], cap: usize) -> Option<Vec<u8>> {
    if !input.len().is_multiple_of(2) {
        return None; // a count without its byte: `as_chunks` would drop it silently
    }
    let mut out = vec![];
    for pair in input.as_chunks::<2>().0 {
        if out.len() + usize::from(pair[0]) > cap {
            return None;
        }
        out.resize(out.len() + usize::from(pair[0]), pair[1]);
    }
    Some(out)
}
/// Recursive-descent depth of "[[[...]]]". `limit = None` recurses as deep as the INPUT says.
fn nesting(s: &[u8], at: &mut usize, depth: u32, limit: Option<u32>) -> Option<u32> {
    if limit.is_some_and(|l| depth > l) {
        return None;
    }
    let mut deepest = depth;
    while s.get(*at) == Some(&b'[') {
        *at += 1;
        deepest = deepest.max(nesting(s, at, depth + 1, limit)?);
        if s.get(*at) != Some(&b']') {
            return None;
        }
        *at += 1;
    }
    Some(deepest)
}
/// The depth of the WHOLE input. `nesting` stops at the first byte it does not understand, so "[]garbage"
/// would pass if nobody checked how far it got.
pub(crate) fn nesting_depth(s: &[u8], limit: Option<u32>) -> Option<u32> {
    let mut at = 0;
    let depth = nesting(s, &mut at, 0, limit)?;
    (at == s.len()).then_some(depth)
}
/// A server that reuses one buffer. The reply length comes from the CLIENT (the Heartbleed shape).
pub(crate) struct EchoServer {
    buffer: [u8; 128],
}
impl EchoServer {
    pub(crate) fn new() -> Self {
        EchoServer { buffer: [0; 128] }
    }
    fn receive(&mut self, payload: &[u8]) -> usize {
        self.buffer[..payload.len()].copy_from_slice(payload);
        payload.len()
    }
    /// Entirely safe Rust, in bounds, and it still leaks the previous request.
    pub(crate) fn vuln_echo(&mut self, payload: &[u8], claimed: usize) -> Option<&[u8]> {
        self.receive(payload);
        self.buffer.get(..claimed)
    }
    pub(crate) fn fixed_echo(&mut self, payload: &[u8], claimed: usize) -> Option<&[u8]> {
        if payload.len() > self.buffer.len() {
            return None; // `receive` would panic: refuse before copying
        }
        let received = self.receive(payload);
        self.buffer[..received].get(..claimed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_exactly_at_the_cap_is_allowed() {
        assert_eq!(rle_decode(&[4, b'x'], 4).unwrap(), b"xxxx");
        assert_eq!(rle_decode(&[4, b'x', 1, b'y'], 4), None);
        assert_eq!(rle_decode(&[], 0).unwrap(), b"");
    }

    #[test]
    fn depth_limits_count_levels_not_brackets() {
        assert_eq!(nesting_depth(b"", Some(0)), Some(0));
        assert_eq!(nesting_depth(b"[]", Some(1)), Some(1));
        assert_eq!(nesting_depth(b"[[]]", Some(1)), None);
        assert_eq!(fixed_table_bytes(0, u32::MAX), Some(0));
    }
}
