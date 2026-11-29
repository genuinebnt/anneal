//! Layer 1: hand-written `Serialize` and `Deserialize`. Each type's wire form differs from its fields: a duration is
//! text like "1h30m", a colour is "#rrggbb" (or a tuple in a binary format), a flag set is a list of names. A `Visitor`
//! says which shapes of input it accepts, and its `expecting` text ends every error message.

use std::borrow::Cow;
use std::fmt::{self, Display};

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Duration in whole seconds, written "1h30m5s". Fields are one integer; the wire form is text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HumanDuration(pub(crate) u64);

impl Display for HumanDuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m, s) = (self.0 / 3600, self.0 / 60 % 60, self.0 % 60);
        if self.0 == 0 {
            return f.write_str("0s");
        }
        if h > 0 {
            write!(f, "{h}h")?;
        }
        if m > 0 {
            write!(f, "{m}m")?;
        }
        if s > 0 {
            write!(f, "{s}s")?;
        }
        Ok(())
    }
}
pub(crate) fn parse_duration(s: &str) -> Option<u64> {
    let (mut total, mut num, mut last_rank) = (0u64, None::<u64>, 0u8);
    for c in s.chars() {
        if let Some(d) = c.to_digit(10) {
            num = Some(num.unwrap_or(0).checked_mul(10)?.checked_add(d as u64)?);
        } else {
            let (rank, mult) = match c {
                'h' => (1, 3600),
                'm' => (2, 60),
                's' => (3, 1),
                _ => return None,
            };
            if rank <= last_rank {
                return None; // units must appear once, largest first
            }
            last_rank = rank;
            total = total.checked_add(num.take()?.checked_mul(mult)?)?;
        }
    }
    (num.is_none() && last_rank > 0).then_some(total)
}

impl Serialize for HumanDuration {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // is_human_readable lets one type serve JSON (text) and compact binary formats (raw integer)
        if s.is_human_readable() {
            s.collect_str(self)
        } else {
            s.serialize_u64(self.0)
        }
    }
}
impl<'de> Deserialize<'de> for HumanDuration {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = HumanDuration;
            // `expecting` completes the sentence "invalid type: X, expected ..." in every error message
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a duration like \"1h30m\" or a number of seconds")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<HumanDuration, E> {
                parse_duration(v)
                    .map(HumanDuration)
                    .ok_or_else(|| E::invalid_value(de::Unexpected::Str(v), &self))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<HumanDuration, E> {
                Ok(HumanDuration(v))
            }
        }
        // deserialize_any: JSON can tell string from number; a non-self-describing format would have to pick one
        d.deserialize_any(V)
    }
}

/// Colour accepted as "#rrggbb", `[r,g,b]` or `{"r":..,"g":..,"b":..}`; written as hex text (human) or a 3-tuple (binary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Color(pub(crate) u8, pub(crate) u8, pub(crate) u8);
impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            s.collect_str(&format_args!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2))
        } else {
            let mut t = s.serialize_tuple(3)?;
            t.serialize_element(&self.0)?;
            t.serialize_element(&self.1)?;
            t.serialize_element(&self.2)?;
            t.end()
        }
    }
}
impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Color;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a colour as \"#rrggbb\", [r, g, b] or {r, g, b}")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Color, E> {
                let h = v
                    .strip_prefix('#')
                    .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
                let h = h.ok_or_else(|| E::invalid_value(de::Unexpected::Str(v), &self))?;
                let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap();
                Ok(Color(p(0), p(2), p(4)))
            }
            // Called by formats that can lend a slice of their input. Delegating keeps one parser; a type that
            // wants zero-copy overrides this one (and `visit_str` copies).
            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Color, E> {
                self.visit_str(v)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Color, A::Error> {
                let mut next = |i| {
                    a.next_element()?
                        .ok_or_else(|| de::Error::invalid_length(i, &"3 components"))
                };
                Ok(Color(next(0)?, next(1)?, next(2)?))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Color, A::Error> {
                let (mut r, mut g, mut b) = (None, None, None);
                while let Some(k) = a.next_key::<String>()? {
                    let slot = match k.as_str() {
                        "r" => &mut r,
                        "g" => &mut g,
                        "b" => &mut b,
                        other => return Err(de::Error::unknown_field(other, &["r", "g", "b"])),
                    };
                    if slot.replace(a.next_value::<u8>()?).is_some() {
                        return Err(de::Error::duplicate_field("r/g/b")); // serde's own derive reports duplicates too
                    }
                }
                Ok(Color(
                    r.ok_or_else(|| de::Error::missing_field("r"))?,
                    g.ok_or_else(|| de::Error::missing_field("g"))?,
                    b.ok_or_else(|| de::Error::missing_field("b"))?,
                ))
            }
        }
        if d.is_human_readable() {
            d.deserialize_any(V)
        } else {
            d.deserialize_tuple(3, V)
        }
    }
}

/// Bitflags-like permission set written as `["read","exec"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Perms(pub(crate) u8);
const PERM_NAMES: [&str; 3] = ["read", "write", "exec"];
impl Serialize for Perms {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // collect first: a `filter` iterator has no exact length, and length-prefixed formats (like ours) need one
        let names: Vec<_> = PERM_NAMES
            .iter()
            .enumerate()
            .filter(|(i, _)| self.0 >> i & 1 == 1)
            .map(|(_, n)| n)
            .collect();
        s.collect_seq(names)
    }
}
impl<'de> Deserialize<'de> for Perms {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Perms;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list of permission names")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Perms, A::Error> {
                let mut bits = 0u8;
                while let Some(name) = a.next_element::<Cow<str>>()? {
                    let i = PERM_NAMES
                        .iter()
                        .position(|n| *n == name)
                        .ok_or_else(|| de::Error::unknown_variant(&name, &PERM_NAMES))?;
                    bits |= 1 << i;
                }
                Ok(Perms(bits))
            }
        }
        d.deserialize_seq(V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_print_largest_unit_first_and_skip_zero_units() {
        assert_eq!(HumanDuration(3661).to_string(), "1h1m1s");
        assert_eq!(HumanDuration(7200).to_string(), "2h");
        assert_eq!(HumanDuration(0).to_string(), "0s");
    }

    #[test]
    fn the_parser_reads_what_display_writes() {
        for secs in [1, 59, 60, 61, 3599, 3600, 86_400, 90_061] {
            assert_eq!(parse_duration(&HumanDuration(secs).to_string()), Some(secs));
        }
        assert_eq!(parse_duration("2h30m"), Some(9000));
    }

    #[test]
    fn perms_list_names_in_bit_order() {
        assert_eq!(
            serde_json::to_string(&Perms(0b111)).unwrap(),
            r#"["read","write","exec"]"#
        );
        assert_eq!(serde_json::to_string(&Perms(0)).unwrap(), "[]");
        assert_eq!(
            serde_json::from_str::<Perms>(r#"["exec","read"]"#).unwrap(),
            Perms(0b101)
        );
    }
}
