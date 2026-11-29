//! Deterministic test data: a seeded generator, the vocabulary, random documents and random queries.

// ---------- deterministic corpus and query generation ----------

/// The seed the binary starts from.
pub const SEED: u64 = 0x9e37_79b9_7f4a_7c15;

/// A xorshift generator. One generator feeds the whole run, so every check sees the same numbers each time.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub(crate) const VOCAB: [&str; 24] = [
    "rust",
    "async",
    "tokio",
    "memory",
    "ordering",
    "atomic",
    "cast",
    "broadcast",
    "forecast",
    "typecast",
    "index",
    "search",
    "trigram",
    "segment",
    "merge",
    "query",
    "score",
    "token",
    "stream",
    "lock",
    "thread",
    "future",
    "café",
    "pin",
];

/// Random prose with capitals and punctuation so the tokenizer has real work to do.
pub fn gen_docs(rng: &mut Rng, n: usize) -> Vec<String> {
    (0..n)
        .map(|_| {
            let words: Vec<String> = (0..5 + rng.below(20))
                .map(|_| {
                    let w = VOCAB[rng.below(VOCAB.len())];
                    match rng.below(6) {
                        0 => w.to_uppercase(),
                        1 => format!("{w},"),
                        _ => w.to_string(),
                    }
                })
                .collect();
            words.join(" ")
        })
        .collect()
}

pub(crate) fn gen_query(rng: &mut Rng, depth: u32) -> String {
    let word = |rng: &mut Rng| VOCAB[rng.below(VOCAB.len())];
    match if depth == 0 {
        rng.below(3)
    } else {
        rng.below(7)
    } {
        0 => word(rng).to_string(),
        1 => format!("\"{} {}\"", word(rng), word(rng)),
        2 => format!("*{}*", &word(rng)[..3]),
        3 | 4 => {
            let op = ["AND", "OR", ""][rng.below(3)];
            format!(
                "({} {op} {})",
                gen_query(rng, depth - 1),
                gen_query(rng, depth - 1)
            )
        }
        _ => format!("NOT {}", gen_query(rng, depth - 1)),
    }
}
