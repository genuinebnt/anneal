//! Seeded random input: expressions generated from the grammar, and mutations of their source text for the fuzz
//! check (deleted, swapped and inserted characters).

use crate::ast::{BIN_OPS, Expr, UnOp};
use crate::eval::{FUNCS, MEMBERS, VARS};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}

fn gen_leaf(r: &mut Rng) -> Expr {
    if r.below(2) == 0 {
        Expr::Num(r.below(10) as i64)
    } else {
        Expr::Var(VARS[r.below(VARS.len())].to_string())
    }
}
fn gen_box(r: &mut Rng, d: u32) -> Box<Expr> {
    Box::new(gen_expr(r, d))
}
pub(crate) fn gen_expr(r: &mut Rng, d: u32) -> Expr {
    if d == 0 || r.below(100) < 15 {
        return gen_leaf(r);
    }
    let d = d - 1;
    match r.below(100) {
        0..=49 => Expr::Bin(
            BIN_OPS[r.below(BIN_OPS.len())],
            gen_box(r, d),
            gen_box(r, d),
        ),
        50..=62 => Expr::Un(
            if r.below(2) == 0 {
                UnOp::Neg
            } else {
                UnOp::Not
            },
            gen_box(r, d),
        ),
        63..=72 => Expr::Tern(gen_box(r, d), gen_box(r, d), gen_box(r, d)),
        73..=80 => {
            let f = FUNCS[r.below(FUNCS.len())];
            let n = match f {
                "abs" => 1,
                "sum" => r.below(4),
                _ => 1 + r.below(3),
            };
            Expr::Call(
                Box::new(Expr::Var(f.into())),
                (0..n).map(|_| gen_expr(r, d)).collect(),
            )
        }
        81..=88 => Expr::Index(gen_box(r, d), gen_box(r, d)),
        _ => Expr::Member(gen_box(r, d), MEMBERS[r.below(MEMBERS.len())].into()),
    }
}

/// Mutate a valid source into (usually) invalid input: delete, insert, replace, swap or duplicate a slice.
pub(crate) fn mutate(r: &mut Rng, src: &str) -> String {
    const ALPHABET: &[&str] = &[
        "(",
        ")",
        "[",
        "]",
        "+",
        "-",
        "*",
        "**",
        "/",
        "%",
        "&",
        "|",
        "!",
        "=",
        "<",
        ">",
        "?",
        ":",
        ",",
        ".",
        ";",
        "a",
        "1",
        " ",
        "$",
        "\u{e9}",
        "\u{20ac}",
        "99999999999999999999",
    ];
    let mut cs: Vec<char> = src.chars().collect();
    for _ in 0..1 + r.below(3) {
        if cs.is_empty() {
            cs.push('1');
        }
        let i = r.below(cs.len());
        match r.below(5) {
            0 => {
                cs.remove(i);
            }
            1 | 2 => {
                let ins: Vec<char> = ALPHABET[r.below(ALPHABET.len())].chars().collect();
                cs.splice(i..i, ins);
            }
            3 => {
                let j = r.below(cs.len());
                cs.swap(i, j);
            }
            _ => {
                let end = (i + 1 + r.below(4)).min(cs.len());
                let dup: Vec<char> = cs[i..end].to_vec();
                cs.splice(i..i, dup);
            }
        }
    }
    cs.into_iter().collect()
}
