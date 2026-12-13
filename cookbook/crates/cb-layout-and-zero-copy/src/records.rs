//! A line of text parsed three ways: into owned strings, into borrowed slices, and from raw bytes.
//!
//! The format is `ts,side,price,qty,symbol`, for example `1700000000123,B,10025,300,AAPL`. All three parsers accept and
//! reject exactly the same lines and report the same error, so any difference between them is cost, not behaviour. The
//! tests check that with random valid lines and with lines damaged at random.
//!
//! **Owning** copies every field into a `String`: six allocations per line (one for the list, five for the fields).
//! **Borrowing** returns slices of the input: the only thing copied is the numbers, once they are parsed, and nothing is
//! allocated. **Bytes** is borrowing without UTF-8 validation: it works on `&[u8]`, so it never checks that the symbol is
//! text, which is a saving only when the caller already knows the input is ASCII or does not care.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    FieldCount,
    Ts,
    Side,
    Price,
    Qty,
    Symbol,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owned {
    pub ts: u64,
    pub side: Side,
    pub price: u32,
    pub qty: u32,
    pub symbol: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Borrowed<'a> {
    pub ts: u64,
    pub side: Side,
    pub price: u32,
    pub qty: u32,
    pub symbol: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorrowedBytes<'a> {
    pub ts: u64,
    pub side: Side,
    pub price: u32,
    pub qty: u32,
    pub symbol: &'a [u8],
}

impl Borrowed<'_> {
    pub fn to_owned_record(&self) -> Owned {
        Owned { ts: self.ts, side: self.side, price: self.price, qty: self.qty, symbol: self.symbol.to_string() }
    }
}

fn side(s: &str) -> Result<Side, ParseError> {
    match s {
        "B" => Ok(Side::Buy),
        "S" => Ok(Side::Sell),
        _ => Err(ParseError::Side),
    }
}

/// The straightforward version: split, copy each field into a `String`, then parse from those.
pub fn parse_owned(line: &str) -> Result<Owned, ParseError> {
    let f: Vec<String> = line.split(',').map(|s| s.to_string()).collect();
    if f.len() != 5 {
        return Err(ParseError::FieldCount);
    }
    let ts = f[0].parse::<u64>().map_err(|_| ParseError::Ts)?;
    let side = side(&f[1])?;
    let price = f[2].parse::<u32>().map_err(|_| ParseError::Price)?;
    let qty = f[3].parse::<u32>().map_err(|_| ParseError::Qty)?;
    if f[4].is_empty() {
        return Err(ParseError::Symbol);
    }
    Ok(Owned { ts, side, price, qty, symbol: f[4].clone() })
}

/// The same checks with no allocation. The result borrows from `line`.
pub fn parse_borrowed(line: &str) -> Result<Borrowed<'_>, ParseError> {
    let mut it = line.split(',');
    let (Some(a), Some(b), Some(c), Some(d), Some(e)) = (it.next(), it.next(), it.next(), it.next(), it.next()) else {
        return Err(ParseError::FieldCount);
    };
    if it.next().is_some() {
        return Err(ParseError::FieldCount);
    }
    let ts = a.parse::<u64>().map_err(|_| ParseError::Ts)?;
    let side = side(b)?;
    let price = c.parse::<u32>().map_err(|_| ParseError::Price)?;
    let qty = d.parse::<u32>().map_err(|_| ParseError::Qty)?;
    if e.is_empty() {
        return Err(ParseError::Symbol);
    }
    Ok(Borrowed { ts, side, price, qty, symbol: e })
}

/// Parses an unsigned decimal the way `u64::from_str` does: digits, with one optional leading `+`, no sign-only or empty
/// input, and an error on overflow.
fn number(b: &[u8], max: u64) -> Option<u64> {
    let b = match b {
        [b'+', rest @ ..] if !rest.is_empty() => rest,
        _ => b,
    };
    if b.is_empty() {
        return None;
    }
    let mut v = 0u64;
    for &c in b {
        let d = c.wrapping_sub(b'0');
        if d > 9 {
            return None;
        }
        v = v.checked_mul(10)?.checked_add(d as u64)?;
        if v > max {
            return None;
        }
    }
    Some(v)
}

/// Borrowing from bytes: no UTF-8 validation and no allocation. The comma search is a plain byte loop.
pub fn parse_bytes(line: &[u8]) -> Result<BorrowedBytes<'_>, ParseError> {
    let mut parts: [&[u8]; 5] = [&[]; 5];
    let mut n = 0;
    let mut start = 0;
    for (i, &c) in line.iter().enumerate() {
        if c == b',' {
            if n == 4 {
                return Err(ParseError::FieldCount);
            }
            parts[n] = &line[start..i];
            n += 1;
            start = i + 1;
        }
    }
    if n != 4 {
        return Err(ParseError::FieldCount);
    }
    parts[4] = &line[start..];
    let ts = number(parts[0], u64::MAX).ok_or(ParseError::Ts)?;
    let side = match parts[1] {
        b"B" => Side::Buy,
        b"S" => Side::Sell,
        _ => return Err(ParseError::Side),
    };
    let price = number(parts[2], u32::MAX as u64).ok_or(ParseError::Price)? as u32;
    let qty = number(parts[3], u32::MAX as u64).ok_or(ParseError::Qty)? as u32;
    if parts[4].is_empty() {
        return Err(ParseError::Symbol);
    }
    Ok(BorrowedBytes { ts, side, price, qty, symbol: parts[4] })
}

/// `n` valid lines separated by newlines.
pub fn lines(n: usize, seed: u64) -> String {
    let mut r = perf_measure::rng::Rng(seed);
    let syms = ["AAPL", "MSFT", "GOOG", "AMZN", "TSLA", "NVDA", "META", "BRK.B"];
    let mut out = String::with_capacity(n * 36);
    for i in 0..n {
        let x = r.next_u64();
        out.push_str(&format!("{},{},{},{},{}\n", 1_700_000_000_000u64 + i as u64 * 7, if x & 1 == 0 { 'B' } else { 'S' }, (x >> 8) as u32 % 100_000, (x >> 40) as u32 % 10_000, syms[(x >> 20) as usize % syms.len()]));
    }
    out
}

/// A checksum over parsed records, so the compiler cannot drop the parse, and so the three parsers can be compared by value.
fn fold(ts: u64, side: Side, price: u32, qty: u32, sym_len: usize) -> u64 {
    ts ^ ((side == Side::Buy) as u64) ^ ((price as u64) << 20) ^ ((qty as u64) << 40) ^ sym_len as u64
}

pub fn run_owned(text: &str) -> (u64, u64) {
    let (mut ok, mut sum) = (0u64, 0u64);
    for l in text.lines() {
        if let Ok(r) = parse_owned(l) {
            ok += 1;
            sum = sum.wrapping_add(fold(r.ts, r.side, r.price, r.qty, r.symbol.len()));
        }
    }
    (ok, sum)
}

pub fn run_borrowed(text: &str) -> (u64, u64) {
    let (mut ok, mut sum) = (0u64, 0u64);
    for l in text.lines() {
        if let Ok(r) = parse_borrowed(l) {
            ok += 1;
            sum = sum.wrapping_add(fold(r.ts, r.side, r.price, r.qty, r.symbol.len()));
        }
    }
    (ok, sum)
}

pub fn run_bytes(text: &[u8]) -> (u64, u64) {
    let (mut ok, mut sum) = (0u64, 0u64);
    for l in text.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        if let Ok(r) = parse_bytes(l) {
            ok += 1;
            sum = sum.wrapping_add(fold(r.ts, r.side, r.price, r.qty, r.symbol.len()));
        }
    }
    (ok, sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use perf_measure::rng::Rng;

    fn same(line: &str) {
        let o = parse_owned(line);
        let b = parse_borrowed(line);
        let y = parse_bytes(line.as_bytes());
        assert_eq!(o.as_ref().map(|r| (r.ts, r.side, r.price, r.qty, r.symbol.as_str())), b.as_ref().map(|r| (r.ts, r.side, r.price, r.qty, r.symbol)), "owned vs borrowed: {line:?}");
        assert_eq!(b.as_ref().map(|r| (r.ts, r.side, r.price, r.qty, r.symbol.as_bytes())), y.as_ref().map(|r| (r.ts, r.side, r.price, r.qty, r.symbol)), "borrowed vs bytes: {line:?}");
        assert_eq!(o.is_err(), b.is_err());
        if let (Err(a), Err(c), Err(d)) = (o, b, y) {
            assert_eq!(a, c, "{line:?}");
            assert_eq!(c, d, "{line:?}");
        }
    }

    #[test]
    fn a_valid_line_parses_to_the_expected_record() {
        let r = parse_borrowed("1700000000123,B,10025,300,AAPL").unwrap();
        assert_eq!((r.ts, r.side, r.price, r.qty, r.symbol), (1_700_000_000_123, Side::Buy, 10025, 300, "AAPL"));
        assert_eq!(parse_owned("1,S,2,3,X").unwrap(), Owned { ts: 1, side: Side::Sell, price: 2, qty: 3, symbol: "X".into() });
    }

    #[test]
    fn each_error_is_reported_in_field_order() {
        assert_eq!(parse_borrowed("1,B,2,3"), Err(ParseError::FieldCount));
        assert_eq!(parse_borrowed("1,B,2,3,X,Y"), Err(ParseError::FieldCount));
        assert_eq!(parse_borrowed("x,B,2,3,X"), Err(ParseError::Ts));
        assert_eq!(parse_borrowed("1,Q,2,3,X"), Err(ParseError::Side));
        assert_eq!(parse_borrowed("1,B,4294967296,3,X"), Err(ParseError::Price));
        assert_eq!(parse_borrowed("1,B,2,-3,X"), Err(ParseError::Qty));
        assert_eq!(parse_borrowed("1,B,2,3,"), Err(ParseError::Symbol));
        assert_eq!(parse_borrowed(""), Err(ParseError::FieldCount));
    }

    #[test]
    fn the_three_parsers_agree_on_edge_cases() {
        for l in ["", ",", ",,,,", "+1,B,+2,+3,X", "+,B,1,1,X", "18446744073709551615,B,1,1,X", "18446744073709551616,B,1,1,X", "1,B,4294967295,4294967295,é", "01,B,007,00,X", "1,b,1,1,X", " 1,B,1,1,X", "1,B,1,1,X,", "1,BB,1,1,X"] {
            same(l);
        }
    }

    #[test]
    fn the_three_parsers_agree_on_random_valid_and_damaged_lines() {
        let text = lines(300, 5);
        let mut r = Rng(11);
        let alphabet: Vec<char> = "0123456789,BSAXé+- ".chars().collect();
        for l in text.lines() {
            same(l);
            for _ in 0..8 {
                let mut cs: Vec<char> = l.chars().collect();
                match r.below(3) {
                    0 if !cs.is_empty() => {
                        cs.remove(r.below(cs.len() as u64) as usize);
                    }
                    1 => cs.insert(r.below(cs.len() as u64 + 1) as usize, alphabet[r.below(alphabet.len() as u64) as usize]),
                    _ if !cs.is_empty() => {
                        let i = r.below(cs.len() as u64) as usize;
                        cs[i] = alphabet[r.below(alphabet.len() as u64) as usize];
                    }
                    _ => {}
                }
                same(&cs.into_iter().collect::<String>());
            }
        }
    }

    #[test]
    fn the_batch_runners_agree() {
        let t = lines(1000, 2);
        assert_eq!(run_owned(&t), (1000, run_owned(&t).1));
        assert_eq!(run_owned(&t), run_borrowed(&t));
        assert_eq!(run_owned(&t), run_bytes(t.as_bytes()));
    }
}
