//! A seeded generator of random, valid DER structures, for the round-trip check and the fuzz.

use crate::Rng;
use crate::der::Der;

fn digits(r: &mut Rng, n: usize) -> String {
    (0..n).map(|_| (b'0' + r.below(10) as u8) as char).collect()
}

pub(crate) fn gen_der(r: &mut Rng, depth: usize) -> Der {
    let kinds = if depth >= 4 { 12 } else { 16 };
    match r.below(kinds) {
        0 => Der::Bool(r.below(2) == 0),
        1 => {
            let n = 1 + r.below(20);
            let mut b = r.bytes(n);
            while b.len() > 1
                && ((b[0] == 0 && b[1] & 0x80 == 0) || (b[0] == 0xff && b[1] & 0x80 != 0))
            {
                b.remove(0); // canonicalise: drop redundant leading 00/FF bytes
            }
            Der::Int(b)
        }
        2 => {
            let n = r.below(10);
            let mut bytes = r.bytes(n);
            let unused = if bytes.is_empty() {
                0
            } else {
                r.below(8) as u8
            };
            if let Some(l) = bytes.last_mut() {
                *l &= !((1u16 << unused) - 1) as u8;
            }
            Der::BitString { unused, bytes }
        }
        3 => {
            let n = r.below(300); // lengths past 127 and 255 exercise long-form lengths
            Der::Octets(r.bytes(n))
        }
        4 => Der::Null,
        5 => {
            let first = r.below(3) as u32;
            let second = if first < 2 {
                r.below(40) as u32
            } else {
                r.below(1_000_000) as u32
            };
            let mut a = vec![first, second];
            for _ in 0..r.below(8) {
                a.push(if r.below(3) == 0 {
                    r.next() as u32
                } else {
                    r.below(300) as u32
                });
            }
            Der::Oid(a)
        }
        6 => Der::Utf8(
            [
                "",
                "h\u{e9}llo",
                "\u{65e5}\u{672c}",
                "plain",
                "crab \u{1F980}",
            ][r.below(5)]
            .repeat(1 + r.below(3)),
        ),
        7 => {
            let n = r.below(30);
            Der::Printable(
                (0..n)
                    .map(|_| b"ABCxyz019 '()+,-./:=?"[r.below(21)] as char)
                    .collect(),
            )
        }
        8 => {
            let n = r.below(40);
            Der::Ia5((0..n).map(|_| (32 + r.below(95)) as u8 as char).collect())
        }
        9 => Der::UtcTime(format!("{}Z", digits(r, 12))),
        10 => Der::GenTime(format!("{}Z", digits(r, 14))),
        11 => {
            let n = r.below(40);
            Der::CtxPrim(r.below(31) as u8, r.bytes(n))
        }
        12 | 13 => {
            let n = r.below(5);
            Der::Seq((0..n).map(|_| gen_der(r, depth + 1)).collect())
        }
        14 => {
            let n = r.below(4);
            Der::Set((0..n).map(|_| gen_der(r, depth + 1)).collect())
        }
        _ => {
            let n = r.below(4);
            Der::Ctx(
                r.below(31) as u8,
                (0..n).map(|_| gen_der(r, depth + 1)).collect(),
            )
        }
    }
}
