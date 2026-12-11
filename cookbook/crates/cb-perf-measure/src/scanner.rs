//! The workload: a log scanner, written four ways, each step motivated by a measurement.
//!
//! **The job.** A service writes one line per event:
//!
//! ```text
//! 2026-03-14T09:26:53.589Z ERROR payments 412ms card declined, retrying
//! ```
//!
//! The report says, for each module, how many `ERROR` or `WARN` lines there were and their total latency. About 90% of
//! real log lines are `INFO` or `DEBUG`, so a fast scanner is mostly a fast way to discard lines.
//!
//! **The contract** (every variant must obey it exactly; `tests/oracle.rs` checks them against each other):
//!
//! - Lines end at `\n`. Fields are separated by runs of ASCII whitespace (space, tab, form feed, `\r`).
//! - Field 1 is a timestamp (not parsed), field 2 the level, field 3 the module, field 4 the latency. Anything after
//!   field 4 is free text and is ignored. A line with fewer than 4 fields is skipped.
//! - A level counts if it equals `ERROR` or `WARN` ignoring ASCII case.
//! - A latency is one or more ASCII digits followed by `ms`. Anything else (a sign, a space, an empty number, a number
//!   above `u64::MAX`) skips the line.
//! - The report is sorted by module name (bytewise). Totals saturate instead of wrapping.
//!
//! **The variants** and what the measurement said before each one was written:
//!
//! | Variant | Change | Why |
//! |---|---|---|
//! | `naive` | the first version anyone writes | the baseline |
//! | `borrowed` | `&str` fields instead of `String` | the ablation showed about 80% of the time went to the `Vec<String>` of fields |
//! | `bytes` | work on bytes, FxHash instead of SipHash | a guess that hashing and UTF-8 handling led the profile. **The measurement said no**: no change, kept as the honest negative |
//! | `skipping` | reject a line on its level, then find the next newline with 8 bytes at a time | 90% of lines are rejected, so the cost of rejecting dominates |

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stat {
    pub count: u64,
    pub total_ms: u64,
}

pub type Report = Vec<(String, Stat)>;

fn finish<K: AsRef<[u8]> + std::hash::Hash, S>(map: HashMap<K, Stat, S>) -> Report {
    let mut out: Report = map.into_iter().map(|(k, v)| (String::from_utf8_lossy(k.as_ref()).into_owned(), v)).collect();
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    out
}

fn add(map: &mut HashMap<String, Stat>, module: String, ms: u64) {
    let s = map.entry(module).or_default();
    s.count += 1;
    s.total_ms = s.total_ms.saturating_add(ms);
}

/// `digits` then `ms`; `None` for anything else.
fn parse_latency(tok: &str) -> Option<u64> {
    let digits = tok.strip_suffix("ms")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None; // `parse` alone would accept a leading `+`
    }
    digits.parse().ok()
}

// ---------------------------------------------------------------------------------------------------------------
// 1. naive: what the first draft looks like

pub fn naive(text: &str) -> Report {
    let mut map: HashMap<String, Stat> = HashMap::new();
    for line in text.lines() {
        let line = line.to_string();
        let fields: Vec<String> = line.split_ascii_whitespace().map(|f| f.to_string()).collect();
        if fields.len() < 4 {
            continue;
        }
        let level = fields[1].to_uppercase();
        if level != "ERROR" && level != "WARN" {
            continue;
        }
        let Some(ms) = parse_latency(&fields[3]) else { continue };
        add(&mut map, fields[2].clone(), ms);
    }
    let mut out: Report = map.into_iter().collect();
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    out
}

// ---------------------------------------------------------------------------------------------------------------
// 2. borrowed: no allocation per line

pub fn borrowed(text: &str) -> Report {
    let mut map: HashMap<&str, Stat> = HashMap::new();
    for line in text.lines() {
        let mut f = line.split_ascii_whitespace();
        let (Some(_), Some(level), Some(module), Some(lat)) = (f.next(), f.next(), f.next(), f.next()) else { continue };
        if !level.eq_ignore_ascii_case("ERROR") && !level.eq_ignore_ascii_case("WARN") {
            continue;
        }
        let Some(ms) = parse_latency(lat) else { continue };
        let s = map.entry(module).or_default();
        s.count += 1;
        s.total_ms = s.total_ms.saturating_add(ms);
    }
    finish(map.into_iter().map(|(k, v)| (k.as_bytes(), v)).collect::<HashMap<_, _>>())
}

// ---------------------------------------------------------------------------------------------------------------
// 3. bytes: byte slices and a cheap hash

/// The multiply-and-rotate hash used by rustc (FxHash). Fast for short keys; **not** safe against an attacker who
/// chooses the keys, which is fine for module names read from your own logs.
#[derive(Default, Clone, Copy)]
pub struct Fx(u64);

const FX_K: u64 = 0x517c_c1b7_2722_0a95;

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(FX_K);
        }
        for &b in chunks.remainder() {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(FX_K);
        }
    }
    fn write_u8(&mut self, b: u8) {
        self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(FX_K);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

type FxMap<'a> = HashMap<&'a [u8], Stat, BuildHasherDefault<Fx>>;

#[inline]
fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0C | b'\r' | b'\n')
}

/// The next token in `line[*i..]`, moving `*i` past it.
#[inline]
fn token<'a>(line: &'a [u8], i: &mut usize) -> Option<&'a [u8]> {
    while *i < line.len() && is_ws(line[*i]) {
        *i += 1;
    }
    if *i == line.len() {
        return None;
    }
    let start = *i;
    while *i < line.len() && !is_ws(line[*i]) {
        *i += 1;
    }
    Some(&line[start..*i])
}

fn latency_bytes(tok: &[u8]) -> Option<u64> {
    let digits = tok.strip_suffix(b"ms")?;
    if digits.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for &b in digits {
        if !b.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add((b - b'0') as u64)?;
    }
    Some(v)
}

#[inline]
fn level_matches(level: &[u8]) -> bool {
    level.eq_ignore_ascii_case(b"ERROR") || level.eq_ignore_ascii_case(b"WARN")
}

pub fn bytes(text: &str) -> Report {
    let b = text.as_bytes();
    let mut map = FxMap::default();
    let mut start = 0;
    while start < b.len() {
        let end = b[start..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| start + p);
        let line = &b[start..end];
        start = end + 1;
        let mut i = 0;
        let (Some(_), Some(level), Some(module), Some(lat)) = (token(line, &mut i), token(line, &mut i), token(line, &mut i), token(line, &mut i)) else { continue };
        if !level_matches(level) {
            continue;
        }
        let Some(ms) = latency_bytes(lat) else { continue };
        let s = map.entry(module).or_default();
        s.count += 1;
        s.total_ms = s.total_ms.saturating_add(ms);
    }
    finish(map)
}

// ---------------------------------------------------------------------------------------------------------------
// 4. skipping: decide from the level alone, and find newlines eight bytes at a time

const LO: u64 = 0x0101_0101_0101_0101;
const HI: u64 = 0x8080_8080_8080_8080;

/// The index of the first `\n` at or after `from`, or `None`. SWAR: XOR with `\n` turns the target byte into zero, and
/// `(x - LO) & !x & HI` has a high bit set exactly where a byte of `x` is zero (it can flag bytes above a real zero,
/// so the first set bit is the one to trust, which is what `trailing_zeros` finds on a little-endian load).
pub fn find_newline(b: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    let pattern = LO * b'\n' as u64;
    while i + 8 <= b.len() {
        let x = u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) ^ pattern;
        let zero = x.wrapping_sub(LO) & !x & HI;
        if zero != 0 {
            return Some(i + (zero.trailing_zeros() / 8) as usize);
        }
        i += 8;
    }
    b[i..].iter().position(|&c| c == b'\n').map(|p| i + p)
}

pub fn skipping(text: &str) -> Report {
    let b = text.as_bytes();
    let mut map = FxMap::default();
    let mut start = 0;
    while start < b.len() {
        let end = find_newline(b, start).unwrap_or(b.len());
        let line = &b[start..end];
        start = end + 1;
        let mut i = 0;
        // Skip the timestamp and read the level; most lines stop here.
        let (Some(_), Some(level)) = (token(line, &mut i), token(line, &mut i)) else { continue };
        if !level_matches(level) {
            continue;
        }
        let (Some(module), Some(lat)) = (token(line, &mut i), token(line, &mut i)) else { continue };
        let Some(ms) = latency_bytes(lat) else { continue };
        let s = map.entry(module).or_default();
        s.count += 1;
        s.total_ms = s.total_ms.saturating_add(ms);
    }
    finish(map)
}

/// All variants by name, in the order they were written.
pub type Scan = fn(&str) -> Report;

pub const VARIANTS: [(&str, Scan); 4] = [("naive", naive), ("borrowed", borrowed), ("bytes", bytes), ("skipping", skipping)];

// ---------------------------------------------------------------------------------------------------------------
// Input generation

pub const MODULES: [&str; 12] = ["auth", "payments", "search", "cart", "inventory", "shipping", "email", "ledger", "gateway", "cache", "reports", "billing"];
const WORDS: [&str; 16] = ["request", "completed", "retrying", "timeout", "connection", "reset", "user", "session", "card", "declined", "slow", "query", "cache", "miss", "upstream", "closed"];

/// `lines` log lines. About 70% INFO, 20% DEBUG, 5% WARN, 5% ERROR. With `messy` set, 3% of lines are malformed and some
/// use CRLF, tabs or lower-case levels, which the contract allows or rejects.
pub fn generate(lines: usize, seed: u64, messy: bool) -> String {
    use crate::rng::Rng;
    let mut rng = Rng(seed);
    let mut out = String::with_capacity(lines * 90);
    for n in 0..lines {
        let level = match rng.below(100) {
            0..=69 => "INFO ",
            70..=89 => "DEBUG",
            90..=94 => "WARN ",
            _ => "ERROR",
        };
        let module = rng.pick(&MODULES);
        let ms = 1 + rng.below(2000);
        let words = 3 + rng.below(8);
        let mut msg = String::new();
        for w in 0..words {
            if w > 0 {
                msg.push(' ');
            }
            msg.push_str(rng.pick(&WORDS));
        }
        let ts = format!("2026-03-14T09:{:02}:{:02}.{:03}Z", (n / 3600) % 60, (n / 60) % 60, n % 1000);
        let mut line = format!("{ts} {level} {module} {ms}ms {msg}");
        if messy {
            match rng.below(100) {
                0 => line = format!("{ts} {level} {module}"), // too few fields
                1 => line = format!("{ts} {level} {module} {ms}s {msg}"), // wrong unit
                2 => line = format!("{ts} {level} {module} +{ms}ms {msg}"), // sign
                3..=5 => line = line.replace(' ', "\t"),
                6..=8 => line = line.replace("ERROR", "error").replace("WARN ", "Warn"),
                9..=11 => line.push('\r'),
                12 => line = String::new(),
                _ => {}
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(count: u64, total_ms: u64) -> Stat {
        Stat { count, total_ms }
    }

    const SAMPLE: &str = "\
2026-03-14T09:00:00.000Z INFO auth 5ms ok
2026-03-14T09:00:00.001Z ERROR payments 412ms card declined
2026-03-14T09:00:00.002Z WARN payments 8ms slow
2026-03-14T09:00:00.003Z DEBUG auth 1ms x
2026-03-14T09:00:00.004Z error auth 10ms lower case counts
2026-03-14T09:00:00.005Z ERROR auth 7s wrong unit
2026-03-14T09:00:00.006Z ERROR auth
";

    #[test]
    fn every_variant_reports_the_worked_example() {
        let want: Report = vec![("auth".into(), stat(1, 10)), ("payments".into(), stat(2, 420))];
        for (name, f) in VARIANTS {
            assert_eq!(f(SAMPLE), want, "{name}");
        }
    }

    #[test]
    fn edge_cases_agree_with_the_contract() {
        let cases: &[(&str, Report)] = &[
            ("", vec![]),
            ("\n\n\n", vec![]),
            ("a ERROR m 1ms", vec![("m".into(), stat(1, 1))]), // no trailing newline
            ("a ERROR m 1ms\r\n", vec![("m".into(), stat(1, 1))]), // CRLF
            ("a\tERROR\tm\t2ms\n", vec![("m".into(), stat(1, 2))]), // tabs
            ("   a   ERROR   m   3ms   text\n", vec![("m".into(), stat(1, 3))]), // runs of spaces
            ("a ERROR m +3ms\n", vec![]), // sign rejected
            ("a ERROR m ms\n", vec![]), // empty number
            ("a ERROR m 3 ms\n", vec![]), // space inside
            ("a ERROR m 99999999999999999999ms\n", vec![]), // above u64::MAX
            ("a ERROR m 18446744073709551615ms\na ERROR m 5ms\n", vec![("m".into(), stat(2, u64::MAX))]), // saturates
            ("a ERRORS m 1ms\na ERRO m 1ms\n", vec![]), // level must match whole
            ("a WARN é 1ms\na WARN e 1ms\n", vec![("e".into(), stat(1, 1)), ("é".into(), stat(1, 1))]), // non-ASCII module, bytewise order
            ("a ERROR m 1ms\u{a0}x\n", vec![]), // NBSP is not a separator
            ("a ERROR m 0ms\n", vec![("m".into(), stat(1, 0))]),
            ("\u{c}a\u{c}ERROR\u{c}m\u{c}1ms\n", vec![("m".into(), stat(1, 1))]), // form feed
        ];
        for (input, want) in cases {
            for (name, f) in VARIANTS {
                assert_eq!(&f(input), want, "{name} on {input:?}");
            }
        }
    }

    #[test]
    fn find_newline_matches_a_plain_search_at_every_offset_and_length() {
        let mut rng = crate::rng::Rng(11);
        for len in 0..70 {
            for _ in 0..30 {
                let b: Vec<u8> = (0..len).map(|_| if rng.below(9) == 0 { b'\n' } else { rng.below(256) as u8 | 0x01 | (0x80 * rng.below(2) as u8) }).collect();
                for from in 0..=len {
                    let want = b[from..].iter().position(|&c| c == b'\n').map(|p| from + p);
                    assert_eq!(find_newline(&b, from), want, "{b:?} from {from}");
                }
            }
        }
    }

    /// The classic SWAR trap: `(x - LO) & !x & HI` can flag a byte *above* a real zero byte (a 0x01 next to it borrows).
    /// Taking the lowest set bit is correct; taking any other would not be.
    #[test]
    fn find_newline_survives_the_borrow_trap() {
        let mut b = vec![0x0Bu8; 16]; // 0x0B ^ 0x0A == 0x01, the byte that falsely looks like zero after a borrow
        b[3] = b'\n';
        assert_eq!(find_newline(&b, 0), Some(3));
        b[3] = 0x0B;
        b[4] = b'\n';
        assert_eq!(find_newline(&b, 0), Some(4));
    }

    #[test]
    fn generated_input_is_deterministic_and_has_the_stated_mix() {
        assert_eq!(generate(500, 1, true), generate(500, 1, true));
        assert_ne!(generate(500, 1, true), generate(500, 2, true));
        let text = generate(20_000, 3, false);
        assert_eq!(text.lines().count(), 20_000);
        let r = naive(&text);
        let total: u64 = r.iter().map(|(_, s)| s.count).sum();
        assert!((1_500..2_500).contains(&total), "{total} of 20000 lines matched (expected about 10%)");
        assert_eq!(r.len(), MODULES.len());
    }

    #[test]
    fn fx_hash_is_deterministic_and_spreads_short_keys() {
        let h = |b: &[u8]| {
            let mut x = Fx::default();
            x.write(b);
            x.finish()
        };
        assert_eq!(h(b"auth"), h(b"auth"));
        let all: std::collections::HashSet<u64> = MODULES.iter().map(|m| h(m.as_bytes())).collect();
        assert_eq!(all.len(), MODULES.len());
    }
}
