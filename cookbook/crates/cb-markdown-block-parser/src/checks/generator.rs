//! Seeded random documents for the round-trip check: lines of inline Markdown mixed with stray punctuation, and
//! block documents nested by prefixing whole sub-documents.

use crate::printer::prefix_lines;

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
}
/// A random line of inline Markdown: well-formed constructs mixed with stray punctuation.
fn gen_inline(r: &mut Rng, depth: usize) -> String {
    let mut parts = vec![];
    for _ in 0..1 + r.below(5) {
        let p = match if depth > 2 { 0 } else { r.below(14) } {
            1 => format!("*{}*", gen_inline(r, depth + 1)),
            2 => format!("**{}**", gen_inline(r, depth + 1)),
            3 => format!("_{}_", gen_inline(r, depth + 1)),
            4 => format!("__{}__", gen_inline(r, depth + 1)),
            5 => format!(
                "`{}`",
                r.pick(&["x", "a*b", "``", " y ", "<z>", "[l](u)", "\\"])
            ),
            6 => format!(
                "[{}]({}{})",
                gen_inline(r, depth + 1),
                r.pick(&["/u", "a%20b", "<a b>", "", "/x(1)", "u?a=1&b=2"]),
                r.pick(&["", " \"t\"", " 'q \"r\"'"])
            ),
            7 => format!("![{}](/i.png)", gen_inline(r, depth + 1)),
            8 => r
                .pick(&[
                    "[ref]",
                    "[Ref][]",
                    "[text][ref]",
                    "<http://e.com/a_b*c>",
                    "<me@x.org>",
                ])
                .to_string(),
            9 => r
                .pick(&[
                    "\\*", "&amp;", "&copy;", "&#42;", "&nope;", "a_b_c", "2*3*4", "<br>", "x<y",
                    "R&D", "100%",
                ])
                .to_string(),
            10 => r
                .pick(&[
                    "*", "**", "_", "[", "]", "(", ")", "!", "#", "+", "-", ">", "=", "~", "`",
                    "\\", "1.", "2)", "|", "\"",
                ])
                .to_string(),
            _ => r
                .pick(&[
                    "word",
                    "two words",
                    "x",
                    "é",
                    "end.",
                    "(paren)",
                    "\"quoted\"",
                    "a, b",
                ])
                .to_string(),
        };
        parts.push(p);
    }
    let sep = r.pick(&[" ", " ", " ", ""]);
    parts.join(sep)
}
/// A random block document, built from lines; nesting comes from prefixing whole sub-documents.
pub(crate) fn gen_doc(r: &mut Rng, depth: usize) -> String {
    let mut blocks = vec![];
    for _ in 0..1 + r.below(if depth == 0 { 6 } else { 3 }) {
        let b = match r.below(if depth < 3 { 12 } else { 7 }) {
            0 => format!("{} {}", "#".repeat(1 + r.below(6)), gen_inline(r, 0)),
            1 => format!("{}\n{}", gen_inline(r, 0), r.pick(&["===", "---"])),
            2 => r.pick(&["***", "- - -", "___"]).to_string(),
            3 => format!(
                "{}{}\n{}\n{}",
                r.pick(&["```", "~~~~"]),
                r.pick(&["", "rust", " a b"]),
                r.pick(&["let x = 1;", "  indented\n\n``` not a fence", "<tag>"]),
                "~~~~\n```"
            ),
            4 => format!(
                "    {}\n    {}",
                gen_inline(r, 3),
                r.pick(&["code", "- not a list"])
            ),
            5 => r
                .pick(&[
                    "<div>\n*raw*\n</div>",
                    "<!-- note -->",
                    "[ref]: /url \"Title\"",
                    "[ref]: <a b>",
                ])
                .to_string(),
            6 => (0..1 + r.below(3))
                .map(|_| gen_inline(r, 0))
                .collect::<Vec<_>>()
                .join(r.pick(&["\n", "\\\n", "  \n"])),
            7 | 8 => prefix_lines(&gen_doc(r, depth + 1), "> ", "> "),
            _ => {
                let marker = r.pick(&["-", "*", "+", "1.", "7)"]);
                let items: Vec<String> = (0..1 + r.below(3))
                    .map(|_| {
                        let body = format!(
                            "{}{}",
                            r.pick(&["", "", "", "[ ] ", "[x] "]),
                            gen_doc(r, depth + 1)
                        );
                        let first = format!("{marker} ");
                        prefix_lines(&body, &first, &" ".repeat(first.len()))
                    })
                    .collect();
                items.join(r.pick(&["\n", "\n\n"]))
            }
        };
        blocks.push(b);
    }
    blocks.join(r.pick(&["\n\n", "\n\n", "\n"]))
}
