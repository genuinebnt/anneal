//! Layers 3 and 4: two ways to get more than the bytes into a parse. A borrowed field (`&str`, `Cow<str>`) points into
//! the input instead of copying it. A `DeserializeSeed` is a value that carries state into the parse: an interning
//! pool, or a column count that is only known at runtime.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;
use std::rc::Rc;

use serde::de::{self, DeserializeSeed, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

// ---------------------------------------------------------------------------------------- 3. borrowed (zero-copy)

#[derive(Debug, Deserialize)]
pub(crate) struct Msg<'a> {
    pub(crate) from: &'a str, // a plain `&str` field borrows automatically; fails if the input needs unescaping
    #[serde(borrow)]
    pub(crate) subject: Cow<'a, str>, // Cow needs #[serde(borrow)]: borrows when possible, allocates when it must (escapes)
    #[serde(borrow)]
    pub(crate) to: Vec<&'a str>,
}
pub(crate) fn within(s: &str, input: &str) -> bool {
    let (base, p) = (input.as_ptr() as usize, s.as_ptr() as usize);
    p >= base && p + s.len() <= base + input.len()
}

// ---------------------------------------------------------------------------------------- 4. DeserializeSeed

/// Plain `Deserialize` has no way to receive context (it is a static trait method). A seed is a value that carries
/// context and implements `deserialize(self, d)`, so state can flow *into* the parse.
pub(crate) struct Interner(pub(crate) RefCell<HashSet<Rc<str>>>);
struct InternSeed<'a>(&'a Interner);
impl<'de> DeserializeSeed<'de> for InternSeed<'_> {
    type Value = Rc<str>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Rc<str>, D::Error> {
        let s = String::deserialize(d)?;
        let mut pool = (self.0).0.borrow_mut();
        if let Some(existing) = pool.get(s.as_str()) {
            return Ok(Rc::clone(existing)); // share one allocation among all equal strings
        }
        let rc: Rc<str> = Rc::from(s);
        pool.insert(Rc::clone(&rc));
        Ok(rc)
    }
}
pub(crate) struct InternList<'a>(pub(crate) &'a Interner);
impl<'de> DeserializeSeed<'de> for InternList<'_> {
    type Value = Vec<Rc<str>>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        struct V<'a>(&'a Interner);
        impl<'de> Visitor<'de> for V<'_> {
            type Value = Vec<Rc<str>>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list of strings")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::with_capacity(a.size_hint().unwrap_or(0).min(1024));
                while let Some(x) = a.next_element_seed(InternSeed(self.0))? {
                    out.push(x);
                }
                Ok(out)
            }
        }
        d.deserialize_seq(V(self.0))
    }
}
/// Schema-driven validation: the number of columns is known only at runtime (from a header), so a static type
/// cannot express "every row has `cols` entries". The seed checks it while parsing, with a precise message.
pub(crate) struct Rows {
    pub(crate) cols: usize,
}
impl<'de> DeserializeSeed<'de> for Rows {
    type Value = Vec<Vec<f64>>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        struct V(usize);
        impl<'de> Visitor<'de> for V {
            type Value = Vec<Vec<f64>>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "rows of exactly {} numbers", self.0)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut rows = Vec::new();
                while let Some(row) = a.next_element::<Vec<f64>>()? {
                    if row.len() != self.0 {
                        return Err(de::Error::custom(format!(
                            "row {} has {} columns, schema says {}",
                            rows.len(),
                            row.len(),
                            self.0
                        )));
                    }
                    rows.push(row);
                }
                Ok(rows)
            }
        }
        d.deserialize_seq(V(self.cols))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning_shares_one_allocation_across_two_parses() {
        let interner = Interner(RefCell::new(HashSet::new()));
        let mut de = serde_json::Deserializer::from_str(r#"["k","k"]"#);
        let a = InternList(&interner).deserialize(&mut de).unwrap();
        let mut de = serde_json::Deserializer::from_str(r#"["k"]"#);
        let b = InternList(&interner).deserialize(&mut de).unwrap();
        assert!(Rc::ptr_eq(&a[0], &b[0]) && Rc::ptr_eq(&a[0], &a[1]));
        assert_eq!(interner.0.borrow().len(), 1);
    }

    #[test]
    fn a_schema_seed_accepts_no_rows() {
        let mut de = serde_json::Deserializer::from_str("[]");
        assert!(Rows { cols: 3 }.deserialize(&mut de).unwrap().is_empty());
    }
}
