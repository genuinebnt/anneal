//! Seeded test data: random terms built from syllables (some with accents), typos made from real terms, random
//! queries of every kind, the curated dictionary of the HTTP transcript, and the `check` line printer.

use std::collections::HashSet;
use std::io::Write;

use crate::index::Hit;
use crate::terms::Terms;
use crate::text::{Kind, normalize};

pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub(crate) const SYL: &[&str] = &[
    "ra", "ru", "ro", "re", "ri", "sta", "sto", "ste", "tra", "tro", "lo", "mi", "ne", "ka", "zo",
    "qua", "an", "el", "on", "ix", "fra", "gri", "bla", "cho", "dé", "mü", "ñu", "çe", "øl", "zi",
    "ba", "po", "vi", "su",
];

pub(crate) fn gen_terms(rng: &mut Rng, n: usize) -> Vec<(String, u32)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in [
        "Café",
        "Crème Brûlée",
        "naïve",
        "Zoë",
        "Straße",
        "Ångström",
        "日本語",
        "東京",
        "Łódź",
        "über",
    ] {
        seen.insert(normalize(t));
        out.push((t.to_string(), 1 + rng.below(50) as u32));
    }
    while out.len() < n {
        let mut w = String::new();
        for _ in 0..(2 + rng.below(3)) {
            w.push_str(SYL[rng.below(SYL.len())]);
        }
        if rng.below(6) == 0 {
            w.push(' ');
            w.push_str(SYL[rng.below(SYL.len())]);
            w.push_str(SYL[rng.below(SYL.len())]);
        }
        if rng.below(5) == 0 {
            w = w
                .chars()
                .next()
                .unwrap()
                .to_uppercase()
                .chain(w.chars().skip(1))
                .collect();
        }
        if seen.insert(normalize(&w)) {
            out.push((w, 1 + rng.below(50) as u32));
        }
    }
    out
}

pub(crate) fn mutate(rng: &mut Rng, s: &str) -> String {
    let mut c: Vec<char> = s.chars().collect();
    if c.len() < 2 {
        return s.to_string();
    }
    let i = rng.below(c.len() - 1);
    match rng.below(4) {
        0 => c.swap(i, i + 1),
        1 => {
            c.remove(i);
        }
        2 => c.insert(i, (b'a' + rng.below(26) as u8) as char),
        _ => c[i] = (b'a' + rng.below(26) as u8) as char,
    }
    c.into_iter().collect()
}

pub(crate) fn gen_query(rng: &mut Rng, terms: &Terms) -> String {
    let t = &terms.list[rng.below(terms.list.len())];
    let chars: Vec<char> = t.norm.chars().collect();
    let take = |rng: &mut Rng, lo: usize| -> String {
        let n = (lo + rng.below(chars.len().max(lo))).min(chars.len());
        chars[..n].iter().collect()
    };
    match rng.below(7) {
        0 | 1 => take(rng, 1), // plain prefix
        2 => {
            let w = take(rng, 3);
            mutate(rng, &w)
        } // typo in a (partial) word
        3 => {
            let a = rng.below(chars.len().saturating_sub(2).max(1));
            let b = (a + 3 + rng.below(3)).min(chars.len());
            chars[a..b].iter().collect() // infix
        }
        4 => t
            .text
            .to_uppercase()
            .chars()
            .take(1 + rng.below(4))
            .collect(), // upper-case, accents kept
        5 => (0..1 + rng.below(5))
            .map(|_| (b'a' + rng.below(26) as u8) as char)
            .collect(), // noise
        _ => [
            "日",
            "東京",
            "ł",
            "ü",
            "Ångs",
            "cafe\u{301}",
            "crème",
            "naive",
            "stras",
        ][rng.below(9)]
        .to_string(),
    }
}

/// Prints one check line, `[ok]` or `[FAIL]`, and fails on `FAIL`.
pub(crate) fn check(out: &mut dyn Write, name: &str, cond: bool) {
    say!(out, "  [{}] {name}", if cond { "ok" } else { "FAIL" });
    assert!(cond, "check failed: {name}");
}

pub(crate) fn ids(a: &[Hit]) -> Vec<(u32, Kind, u8)> {
    a.iter().map(|h| (h.id, h.kind, h.dist)).collect()
}

pub(crate) fn curated() -> Vec<(String, u32)> {
    [
        ("rust", 90),
        ("rustup", 30),
        ("rustc", 25),
        ("ruby", 60),
        ("rubygems", 10),
        ("runtime", 20),
        ("rubric", 3),
        ("python", 120),
        ("pytorch", 40),
        ("javascript", 150),
        ("typescript", 100),
        ("java", 130),
        ("kotlin", 35),
        ("golang", 50),
        ("swift", 45),
        ("haskell", 15),
        ("erlang", 12),
        ("elixir", 18),
        ("react", 80),
        ("redis", 70),
        ("postgres", 75),
        ("café", 5),
        ("cafeteria", 2),
        ("Crème Brûlée", 4),
        ("naïve bayes", 6),
    ]
    .iter()
    .map(|(t, c)| (t.to_string(), *c))
    .collect()
}
