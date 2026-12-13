//! `application/x-www-form-urlencoded`: split on `&` and `=`, `+` is a space, and percent-escapes are decoded strictly
//! (a bad `%zz`, a cut-off `%` or bytes that are not UTF-8 are errors, never guesses). Repeated keys keep their order.

use serde_json::{Map, Value, json};
fn pct_decode(s: &str, plus: bool) -> Result<String, String> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        match b[i] {
            b'+' if plus => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                // One hex digit at a time. `u8::from_str_radix` would also take a sign, so "%+1" would pass.
                let nibble = |j: usize| b.get(j).and_then(|&c| char::from(c).to_digit(16));
                let h = nibble(i + 1)
                    .zip(nibble(i + 2))
                    .map(|(hi, lo)| (hi * 16 + lo) as u8);
                out.push(h.ok_or(format!("bad percent-escape at byte {i}"))?);
                i += 3;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "decoded bytes are not valid UTF-8".to_string())
}
pub(crate) fn pct_encode_form(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else if b == b' ' {
                "+".into()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
pub(crate) fn parse_urlencoded(body: &str) -> Result<Vec<(String, String)>, String> {
    body.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            Ok((pct_decode(k, true)?, pct_decode(v, true)?))
        })
        .collect()
}
pub(crate) fn group(pairs: Vec<(String, String)>) -> Value {
    let mut m: Map<String, Value> = Map::new();
    for (k, v) in pairs {
        m.entry(k)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(json!(v)); // repeated keys => ordered list
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_is_strict() {
        assert_eq!(pct_decode("a%20b+c", true).unwrap(), "a b c");
        assert_eq!(
            pct_decode("a+b", false).unwrap(),
            "a+b",
            "`+` is a space only in forms"
        );
        assert!(pct_decode("%4", true).is_err());
        assert!(pct_decode("%ff", true).is_err(), "not UTF-8");
        assert!(
            pct_decode("%+1", true).is_err(),
            "a sign is not a hex digit"
        );
        assert!(pct_decode("%-1", false).is_err());
    }

    #[test]
    fn repeated_keys_keep_their_order() {
        let pairs = parse_urlencoded("b=2&a=1&b=3&&").unwrap();
        assert_eq!(group(pairs), json!({"b": ["2", "3"], "a": ["1"]}));
    }
}
