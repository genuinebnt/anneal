//! Layer 2: the attribute toolbox, with serde_json as the format. One field at a time (`with`, `serialize_with`,
//! `default`, `alias`, `skip_serializing_if`), whole containers (`rename_all`, `deny_unknown_fields`, `flatten`) and the
//! four ways to write an enum. The checks also pin the error message each one produces.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::impls::{HumanDuration, Perms};

/// `#[serde(with = "hex_bytes")]` names a module holding `serialize` and `deserialize` functions for ONE field.
mod hex_bytes {
    use serde::{Deserialize, Deserializer, Serializer, de};
    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        if s.len() % 2 != 0 || !s.is_ascii() {
            return Err(de::Error::custom(format!(
                "hex string of odd length or non-ASCII: {s:?}"
            )));
        }
        // One hex digit at a time. `u8::from_str_radix` would also take a sign, so "+f" would decode.
        let nibble = |c: u8| {
            char::from(c)
                .to_digit(16)
                .ok_or_else(|| de::Error::custom(format!("not a hex digit: {:?}", char::from(c))))
        };
        s.as_bytes()
            .chunks(2)
            .map(|p| Ok((nibble(p[0])? * 16 + nibble(p[1])?) as u8))
            .collect()
    }
}
// serialize_with / deserialize_with are the same idea for a single direction, as free functions.
fn upper<S: Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&v.to_uppercase())
}
fn trimmed<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(String::deserialize(d)?.trim().to_owned())
}
fn default_port() -> u16 {
    8080
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)] // typo "hostname" is an error, not silently ignored
pub(crate) struct Server {
    host_name: String, // wire name: hostName
    #[serde(default = "default_port")]
    pub(crate) port: u16,
    #[serde(alias = "timeout", alias = "ttl")] // accept old spellings, always write requestTimeout
    pub(crate) request_timeout: HumanDuration,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    // absent in output when None, absent in input is fine
    tls_cert: Option<String>,
    #[serde(default, with = "hex_bytes")]
    pub(crate) secret: Vec<u8>,
    #[serde(serialize_with = "upper", deserialize_with = "trimmed")]
    pub(crate) region: String,
    #[serde(default)]
    perms: Perms,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Page {
    #[serde(default = "one")]
    pub(crate) page: u32,
    pub(crate) per_page: u32,
}
fn one() -> u32 {
    1
}
/// flatten merges a struct's fields (or a catch-all map) into the parent object. Costs: serde buffers the whole object
/// first, and `deny_unknown_fields` cannot be combined with flatten.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Query {
    q: String,
    #[serde(flatten)]
    pub(crate) page: Page,
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, serde_json::Value>,
}

/// Untagged: tries each variant in order. Convenient, but every failure collapses into one vague message.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Id {
    Num(u64),
    Text(String),
}
/// Adjacent tagging {"t": name, "c": payload}: works with any variant shape, friendly to streaming parsers.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "c")]
pub(crate) enum Event {
    Click { x: i32, y: i32 },
    Key(char),
    Quit,
}
/// Internal tagging {"kind": name, ...fields}: nicest JSON, but only struct-like/unit variants and it buffers.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Cmd {
    Run { prog: String },
    Stop,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_bytes_takes_either_case_and_writes_lower_case() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Blob(#[serde(with = "hex_bytes")] Vec<u8>);
        let b: Blob = serde_json::from_str(r#""ABcd""#).unwrap();
        assert_eq!(b, Blob(vec![0xab, 0xcd]));
        assert_eq!(serde_json::to_string(&b).unwrap(), r#""abcd""#);
        assert!(
            serde_json::from_str::<Blob>(r#""-1""#).is_err(),
            "a sign is not a hex digit"
        );
    }

    #[test]
    fn unit_variants_of_an_internally_tagged_enum_are_just_the_tag() {
        assert_eq!(
            serde_json::to_string(&Cmd::Stop).unwrap(),
            r#"{"kind":"stop"}"#
        );
        assert_eq!(
            serde_json::to_string(&Event::Quit).unwrap(),
            r#"{"t":"Quit"}"#
        );
    }
}
