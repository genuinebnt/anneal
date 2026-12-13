//! Structural index of JSON lines: the byte positions of every `{ } [ ] : ,` and newline that is not inside a string.
//! Unlike CSV's doubled quote, a JSON quote is escaped by a backslash, and a backslash escapes a backslash, so whether a
//! quote ends a string depends on the parity of the run of backslashes before it. The block version finds the escaped
//! bytes of 64 at once with an addition that carries along each run (the method of simdjson), then treats quotes the same
//! way the CSV index does. A backslash escapes the next byte wherever it stands; in valid JSON it stands only in strings.

/// Byte-at-a-time state machine. This is the oracle.
pub fn scalar(buf: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    let (mut inside, mut escaped) = (false, false);
    for (i, &b) in buf.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' => escaped = true,
            b'"' => inside = !inside,
            b'{' | b'}' | b'[' | b']' | b':' | b',' | b'\n' if !inside => out.push(i as u32),
            _ => {}
        }
    }
    out
}

/// Bitmasks of one 64-byte block: bit i is set when byte i is a quote, a backslash, or structural (a newline included).
pub type Masks = (u64, u64, u64);

pub fn classify_portable(b: &[u8; 64]) -> Masks {
    let (mut q, mut back, mut s) = (0u64, 0u64, 0u64);
    for (i, &x) in b.iter().enumerate() {
        q |= ((x == b'"') as u64) << i;
        back |= ((x == b'\\') as u64) << i;
        s |= (matches!(x, b'{' | b'}' | b'[' | b']' | b':' | b',' | b'\n') as u64) << i;
    }
    (q, back, s)
}

/// `[` and `]` differ from `{` and `}` only in bit 5, so setting it lets two comparisons find all four brackets.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn classify_neon(b: &[u8; 64]) -> Masks {
    use crate::index::bitmask64;
    use std::arch::aarch64::*;
    // SAFETY: NEON is part of the AArch64 baseline; the four loads read the 64 bytes of `b`.
    unsafe {
        let v = [vld1q_u8(b.as_ptr()), vld1q_u8(b.as_ptr().add(16)), vld1q_u8(b.as_ptr().add(32)), vld1q_u8(b.as_ptr().add(48))];
        let eq = |ch: u8| {
            let c = vdupq_n_u8(ch);
            bitmask64([vceqq_u8(v[0], c), vceqq_u8(v[1], c), vceqq_u8(v[2], c), vceqq_u8(v[3], c)])
        };
        let structural = |x: uint8x16_t| {
            let folded = vorrq_u8(x, vdupq_n_u8(0x20));
            let brackets = vorrq_u8(vceqq_u8(folded, vdupq_n_u8(b'{')), vceqq_u8(folded, vdupq_n_u8(b'}')));
            let separators = vorrq_u8(vceqq_u8(x, vdupq_n_u8(b':')), vceqq_u8(x, vdupq_n_u8(b',')));
            vorrq_u8(vorrq_u8(brackets, separators), vceqq_u8(x, vdupq_n_u8(b'\n')))
        };
        let s = bitmask64([structural(v[0]), structural(v[1]), structural(v[2]), structural(v[3])]);
        (eq(b'"'), eq(b'\\'), s)
    }
}

/// The bytes of this block that a backslash escapes. `carry` is 1 when the previous block ended with an escaping backslash.
#[inline(always)]
fn escaped(backslash: u64, carry: &mut u64) -> u64 {
    const EVEN: u64 = 0x5555_5555_5555_5555;
    let backslash = backslash & !*carry; // an escaped backslash escapes nothing
    let follows = (backslash << 1) | *carry;
    // Adding the starts of the runs that begin on an odd bit to the runs themselves carries each past its run.
    let odd_starts = backslash & !EVEN & !follows;
    let (sum, overflow) = odd_starts.overflowing_add(backslash);
    *carry = u64::from(overflow);
    (EVEN ^ (sum << 1)) & follows
}

#[inline(always)]
fn drive(buf: &[u8], classify: impl Fn(&[u8; 64]) -> Masks) -> Vec<u32> {
    let mut out = Vec::with_capacity(buf.len() / 8);
    let (mut in_string, mut carry) = (0u64, 0u64);
    let mut step = |base: usize, b: &[u8; 64], out: &mut Vec<u32>| {
        let (q, back, s) = classify(b);
        let esc = escaped(back, &mut carry);
        let inside = crate::index::prefix_xor(q & !esc) ^ in_string;
        in_string = ((inside >> 63) & 1).wrapping_neg();
        let mut m = s & !inside & !esc;
        while m != 0 {
            out.push((base + m.trailing_zeros() as usize) as u32);
            m &= m - 1;
        }
    };
    let (blocks, rest) = buf.as_chunks::<64>();
    for (i, b) in blocks.iter().enumerate() {
        step(i * 64, b, &mut out);
    }
    if !rest.is_empty() {
        let mut tail = [0u8; 64]; // zero padding matches nothing
        tail[..rest.len()].copy_from_slice(rest);
        step(blocks.len() * 64, &tail, &mut out);
    }
    out
}

pub fn portable(buf: &[u8]) -> Vec<u32> {
    drive(buf, classify_portable)
}

/// `None` where there is no NEON.
pub fn neon(buf: &[u8]) -> Option<Vec<u32>> {
    #[cfg(target_arch = "aarch64")]
    return Some(drive(buf, classify_neon));
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = buf;
        None
    }
}
