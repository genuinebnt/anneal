//! Fixtures shared by the LSP test files: the navigation program, position helpers and a
//! random-edit generator.

use super::Rng;
use super::lsp_position;
use serde_json::{Value, json};

pub const NAV: &str = "struct Point { x: int, y: int }
enum Shape { Circle(int), Rect { w: int, h: int } }
fn area(s: Shape) -> int {
    match s {
        Shape::Circle(r) => r * r * 3,
        Shape::Rect { w, h } => w * h,
    }
}
fn helper(n: int) -> int { n + 1 }
fn twice(n: int) -> int { helper(helper(n)) }
fn main() {
    let mut p = Point { x: 1, y: 2 };
    p.x = helper(p.y);
    let total = twice(p.x) + area(Shape::Circle(2));
    println(to_str(total));
}
";

pub fn at(src: &str, needle: &str, nth: usize) -> Value {
    let off = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} missing"))
        .0;
    let (l, c) = lsp_position(src, off);
    json!({"line": l, "character": c})
}

pub fn td(uri: &str) -> Value {
    json!({"uri": uri})
}

pub fn pos_params(uri: &str, src: &str, needle: &str, nth: usize) -> Value {
    json!({"textDocument": td(uri), "position": at(src, needle, nth)})
}

pub fn line_of(v: &Value) -> u64 {
    v["range"]["start"]["line"].as_u64().unwrap()
}

pub fn random_edit(rng: &mut Rng, text: &str) -> (usize, usize, usize, usize, String) {
    let lines: Vec<&str> = text.split('\n').collect();
    let pick = |rng: &mut Rng| {
        let l = rng.below(lines.len());
        let cs: Vec<char> = lines[l].chars().collect();
        let ci = rng.below(cs.len() + 1);
        (l, cs[..ci].iter().map(|c| c.len_utf16()).sum::<usize>())
    };
    let (a, b) = (pick(rng), pick(rng));
    let (s, e) = if a <= b { (a, b) } else { (b, a) };
    // Keep ranges short so the document does not collapse to nothing.
    let e = if e.0 > s.0 + 2 { (s.0 + 2, 0) } else { e };
    let pool = [
        "",
        "",
        "x",
        "😀",
        "\n",
        "fn ",
        "}",
        " é ",
        "let a = 1;",
        "\r\n",
        "(",
        "\"",
        "/*",
    ];
    (s.0, s.1, e.0, e.1, rng.pick(&pool).to_string())
}
