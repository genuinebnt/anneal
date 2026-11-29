//! RECIPE 6451 (language): implementing the std traits, part 3: formatting and conversions (`Display`, `Debug`, `Default`, `From`/`TryFrom`/`FromStr`, `Error::source`)
//! LEVEL: intermediate
//! Use in: domain values with a text form, newtypes, config parsing, error types.   Run: cargo run --release --example implementing_std_traits_formatting_and_conversions
#![allow(dead_code)]
//!
//! WHAT: part 3 of the std traits tour (part 1 is `implementing_std_traits.rs`). Formatting: a `Display` that honours
//! width, fill and precision flags, and a hand-written `Debug` that redacts a secret. Conversions: `Default`, `From`
//! for lossless conversions, `TryFrom` and `FromStr` with real error types, a `Display`/`FromStr` round trip, and an
//! error chain through `Error::source`.
//! WHY: users of your type expect `{:>8}`, `{:#?}`, `.parse()`, `.into()` and `?` to just work, and an error to say
//! what went wrong at each level.
//! HOW: every section prints a line and asserts the law, including seeded random tests (xorshift, no deps).
//!
//! COMMON USES: colour/version/id values with a text form, numeric newtypes (money, units), redacting secrets in logs,
//! error chains in CLIs.
//!
//! Read: The Rust API Guidelines, Interoperability https://rust-lang.github.io/api-guidelines/interoperability.html
use std::error::Error;
use std::fmt;
use std::hash::Hash;
use std::num::ParseIntError;
use std::str::FromStr;

/// Tiny seeded xorshift64 generator so the random tests are reproducible without dependencies.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 5. Display honouring formatter flags, custom Debug
// ---------------------------------------------------------------------------------------------------------------

/// Temperature that honours the number-formatting flags like built-in numbers do.
struct Temp(f64);
impl fmt::Display for Temp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prec = f.precision().unwrap_or(1);
        let digits = format!("{:.*}", prec, self.0.abs());
        // `{:#}` => a "~" prefix meaning approximate. pad_integral does the rest for numeric-like output:
        // width, fill, alignment (default right), `+` sign, and sign-aware `0` padding.
        let prefix = if f.alternate() { "~" } else { "" };
        f.pad_integral(!self.0.is_sign_negative(), prefix, &digits)
    }
}
/// Text-like type: `f.pad` honours width, fill, alignment AND precision (as truncation), like `str`.
struct Tag(&'static str);
impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.0)
    }
}
/// A type with a secret: Debug redacts it. `debug_struct` keeps `{:#?}` pretty printing working.
struct Account {
    user: String,
    token: String,
    attempts: u32,
}
impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account")
            .field("user", &self.user)
            .field(
                "token",
                &format_args!("<{} chars redacted>", self.token.len()),
            )
            .field("attempts", &self.attempts)
            .finish()
    }
}

fn formatting_demo() {
    let t = Temp(3.14159);
    assert_eq!(format!("{t}"), "3.1");
    assert_eq!(format!("{t:.2}"), "3.14");
    assert_eq!(format!("{t:8.2}|"), "    3.14|"); // numbers right-align by default
    assert_eq!(format!("{t:<8.2}|"), "3.14    |");
    assert_eq!(format!("{t:*^9.2}"), "**3.14***");
    assert_eq!(format!("{t:+.2}"), "+3.14");
    assert_eq!(format!("{t:#.2}"), "~3.14");
    assert_eq!(format!("{t:08.2}"), "00003.14");
    assert_eq!(format!("{:08.2}", Temp(-3.14159)), "-0003.14");
    assert_eq!(format!("{:+.1}", Temp(-2.0)), "-2.0");
    let tag = Tag("hello");
    assert_eq!(format!("{tag:>7}"), "  hello");
    assert_eq!(format!("{tag:-<7}"), "hello--");
    assert_eq!(format!("{tag:.3}"), "hel");
    assert_eq!(format!("{tag:^9.4}"), "  hell   ");
    // a naive `write!(f, "{}", self.0)` ignores all of the above; that is the common bug.
    struct Naive;
    impl fmt::Display for Naive {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "ab")
        }
    }
    assert_eq!(
        format!("{:>6}", Naive),
        "ab",
        "write! ignores width: pad yourself or use f.pad"
    );

    let a = Account {
        user: "ann".into(),
        token: "s3cr3t-token".into(),
        attempts: 2,
    };
    let dbg = format!("{a:?}");
    assert!(!dbg.contains("s3cr3t") && dbg.contains("12 chars redacted"));
    assert!(format!("{a:#?}").contains("\n    attempts: 2,"));
    println!("5. formatting: {t:*^9.2} {t:+.2} {t:#.2} {tag:-<7}| {dbg}");
}

// ---------------------------------------------------------------------------------------------------------------
// 6. Default, From / TryFrom / FromStr round trip, Error::source
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Rgb(u8, u8, u8);

impl Default for Rgb {
    // derive(Default) would give black (0,0,0) too, but writing it out documents that this is a deliberate choice;
    // use a manual impl whenever the "zero" value is not the right default (e.g. port 8080, timeout 30s).
    fn default() -> Self {
        Rgb(0, 0, 0)
    }
}
impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}
#[derive(Debug, PartialEq, Eq)]
enum ParseRgbError {
    MissingHash,
    Length(usize),
    BadDigit { pos: usize, ch: char },
}
impl fmt::Display for ParseRgbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHash => f.write_str("colour must start with '#'"),
            Self::Length(n) => write!(f, "expected 6 hex digits, found {n}"),
            Self::BadDigit { pos, ch } => write!(f, "invalid hex digit {ch:?} at position {pos}"),
        }
    }
}
impl Error for ParseRgbError {}

impl FromStr for Rgb {
    type Err = ParseRgbError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex = s.strip_prefix('#').ok_or(ParseRgbError::MissingHash)?;
        let n = hex.chars().count();
        if n != 6 {
            return Err(ParseRgbError::Length(n));
        }
        // from_str_radix would accept "+1" and similar, so validate digits ourselves for strictness
        if let Some((i, ch)) = hex.char_indices().find(|(_, c)| !c.is_ascii_hexdigit()) {
            return Err(ParseRgbError::BadDigit { pos: i + 1, ch });
        }
        let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).expect("validated above");
        Ok(Rgb(p(0), p(2), p(4)))
    }
}
// Infallible conversions are `From` (and give you `Into` for free). Never implement Into directly.
impl From<[u8; 3]> for Rgb {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Rgb(r, g, b)
    }
}
impl From<Rgb> for u32 {
    fn from(c: Rgb) -> u32 {
        (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32
    }
}
// Fallible: not every u32 is a colour, so TryFrom with a real error type.
#[derive(Debug, PartialEq, Eq)]
struct OutOfRange(u32);
impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x} does not fit in 24 bits", self.0)
    }
}
impl Error for OutOfRange {}
impl TryFrom<u32> for Rgb {
    type Error = OutOfRange;
    fn try_from(v: u32) -> Result<Self, OutOfRange> {
        if v > 0xff_ffff {
            return Err(OutOfRange(v));
        }
        Ok(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}
impl TryFrom<&str> for Rgb {
    type Error = ParseRgbError;
    fn try_from(s: &str) -> Result<Self, Self::Error> {
        s.parse() // delegate: one parser, many entry points
    }
}

/// Wrapping lower-level errors: `source()` exposes the cause so reporters can print the whole chain.
#[derive(Debug)]
enum ConfigError {
    BadColour { line: usize, source: ParseRgbError },
    BadWidth { line: usize, source: ParseIntError },
    Shape(usize),
}
impl fmt::Display for ConfigError {
    // convention: Display describes THIS level only; the cause is reached via source(), not repeated here.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadColour { line, .. } => write!(f, "line {line}: bad colour"),
            Self::BadWidth { line, .. } => write!(f, "line {line}: bad width"),
            Self::Shape(line) => write!(f, "line {line}: expected `colour width`"),
        }
    }
}
impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::BadColour { source, .. } => Some(source),
            Self::BadWidth { source, .. } => Some(source),
            Self::Shape(_) => None,
        }
    }
}
fn parse_line(line: usize, s: &str) -> Result<(Rgb, u32), ConfigError> {
    let mut it = s.split_whitespace();
    let (Some(c), Some(w), None) = (it.next(), it.next(), it.next()) else {
        return Err(ConfigError::Shape(line));
    };
    let colour = c
        .parse()
        .map_err(|source| ConfigError::BadColour { line, source })?;
    let width = w
        .parse()
        .map_err(|source| ConfigError::BadWidth { line, source })?;
    Ok((colour, width))
}
fn chain(e: &dyn Error) -> Vec<String> {
    let mut out = vec![e.to_string()];
    let mut cur = e.source();
    while let Some(s) = cur {
        out.push(s.to_string());
        cur = s.source();
    }
    out
}

fn conversion_demo() {
    let mut rng = Rng(99);
    for _ in 0..2000 {
        let c = Rgb(rng.next() as u8, rng.next() as u8, rng.next() as u8);
        assert_eq!(c.to_string().parse::<Rgb>(), Ok(c), "parse(format(x)) == x");
        assert_eq!(Rgb::try_from(u32::from(c)), Ok(c), "u32 round trip");
        assert_eq!(Rgb::from([c.0, c.1, c.2]), c);
        assert_eq!(Rgb::try_from(c.to_string().as_str()), Ok(c));
    }
    assert_eq!("ff0000".parse::<Rgb>(), Err(ParseRgbError::MissingHash));
    assert_eq!("#ff00".parse::<Rgb>(), Err(ParseRgbError::Length(4)));
    assert_eq!(
        "#ff00zz".parse::<Rgb>(),
        Err(ParseRgbError::BadDigit { pos: 5, ch: 'z' })
    );
    assert_eq!(
        "#+1+1+1".parse::<Rgb>(),
        Err(ParseRgbError::BadDigit { pos: 1, ch: '+' })
    );
    assert_eq!(Rgb::try_from(0x1_00_00_00), Err(OutOfRange(0x100_0000)));
    assert_eq!(Rgb::default().to_string(), "#000000");

    assert_eq!(parse_line(1, "#00ff00 3").unwrap(), (Rgb(0, 255, 0), 3));
    let e = parse_line(2, "#00ff0 3").unwrap_err();
    assert_eq!(
        chain(&e),
        vec!["line 2: bad colour", "expected 6 hex digits, found 5"]
    );
    let e = parse_line(3, "#00ff00 -4").unwrap_err();
    assert_eq!(chain(&e).len(), 2, "ParseIntError is the source");
    assert!(parse_line(4, "#00ff00").unwrap_err().source().is_none());
    // trait objects: `?` converts into Box<dyn Error> thanks to the Error impl
    fn boxed() -> Result<(), Box<dyn Error>> {
        parse_line(5, "x 1")?;
        Ok(())
    }
    assert!(boxed().is_err());
    println!(
        "6. conversions: 2000 round trips ok; error chain = {:?}",
        chain(&parse_line(2, "#00ff0 3").unwrap_err())
    );
}

fn main() {
    formatting_demo();
    conversion_demo();
    println!("all trait laws verified");
}
