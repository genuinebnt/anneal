//! W3C Trace Context: the `traceparent` header (version, trace id, parent span id, flags) and the `tracestate`
//! list of vendor entries. Parsing is strict where the spec is strict (lowercase hex, exact length for version 00,
//! version ff forbidden, all-zero ids invalid) and lenient where it asks for forward compatibility.

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct TraceParent {
    pub version: u8,
    pub trace_id: u128,
    pub parent_id: u64,
    pub flags: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TpError {
    TooShort,
    BadLength,
    BadSeparator,
    ForbiddenVersion,
    NotLowerHex(&'static str),
    ZeroTraceId,
    ZeroParentId,
}

/// Lowercase hex only: `u128::from_str_radix` would also accept uppercase and a leading '+'.
fn hex_exact(s: &str, what: &'static str) -> Result<u128, TpError> {
    if s.is_empty() || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(TpError::NotLowerHex(what));
    }
    Ok(u128::from_str_radix(s, 16).expect("validated hex"))
}

impl TraceParent {
    pub fn parse(h: &str) -> Result<TraceParent, TpError> {
        if h.len() < 55 {
            return Err(TpError::TooShort);
        }
        if !h.is_ascii() {
            return Err(TpError::NotLowerHex("non-ascii"));
        }
        let b = h.as_bytes();
        if b[2] != b'-' || b[35] != b'-' || b[52] != b'-' {
            return Err(TpError::BadSeparator);
        }
        let version = hex_exact(&h[0..2], "version")? as u8;
        if version == 0xff {
            return Err(TpError::ForbiddenVersion);
        }
        if version == 0 && h.len() != 55 {
            return Err(TpError::BadLength);
        }
        // Higher versions may append fields, but only after a '-' (forward compatibility).
        if version != 0 && h.len() > 55 && b[55] != b'-' {
            return Err(TpError::BadLength);
        }
        let trace_id = hex_exact(&h[3..35], "trace-id")?;
        let parent_id = hex_exact(&h[36..52], "parent-id")? as u64;
        let flags = hex_exact(&h[53..55], "flags")? as u8;
        if trace_id == 0 {
            return Err(TpError::ZeroTraceId);
        }
        if parent_id == 0 {
            return Err(TpError::ZeroParentId);
        }
        Ok(TraceParent {
            version,
            trace_id,
            parent_id,
            flags,
        })
    }

    pub fn sampled(&self) -> bool {
        self.flags & 1 == 1
    }
}

impl std::fmt::Display for TraceParent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:02x}-{:032x}-{:016x}-{:02x}",
            self.version, self.trace_id, self.parent_id, self.flags
        )
    }
}

/// `tracestate`: ordered list, most recently updated first, at most 32 members, unique keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraceState(pub(crate) Vec<(String, String)>);

fn key_chars_ok(s: &str, first_digit_ok: bool) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if c.is_ascii_lowercase() || (first_digit_ok && c.is_ascii_digit()) => {}
        _ => return false,
    }
    it.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '*' | '/'))
}

fn valid_key(k: &str) -> bool {
    match k.split_once('@') {
        Some((tenant, system)) => {
            (1..=241).contains(&tenant.len())
                && (1..=14).contains(&system.len())
                && key_chars_ok(tenant, true)
                && key_chars_ok(system, false)
        }
        None => (1..=256).contains(&k.len()) && key_chars_ok(k, false),
    }
}

fn valid_value(v: &str) -> bool {
    (1..=256).contains(&v.len())
        && v.bytes()
            .all(|b| (0x20..=0x7e).contains(&b) && b != b',' && b != b'=')
        && !v.ends_with(' ')
}

impl TraceState {
    pub fn parse(h: &str) -> Result<TraceState, &'static str> {
        let mut out: Vec<(String, String)> = Vec::new();
        for member in h.split(',').map(str::trim).filter(|m| !m.is_empty()) {
            let (k, v) = member.split_once('=').ok_or("member without '='")?;
            if !valid_key(k) || !valid_value(v) {
                return Err("invalid key or value");
            }
            if out.iter().any(|(ek, _)| ek == k) {
                return Err("duplicate key");
            }
            out.push((k.to_string(), v.to_string()));
        }
        if out.len() > 32 {
            return Err("more than 32 members");
        }
        Ok(TraceState(out))
    }

    /// Vendor update: remove the old entry, put the new one first, drop the rightmost beyond 32.
    pub fn set_front(&mut self, k: &str, v: &str) {
        assert!(valid_key(k) && valid_value(v));
        self.0.retain(|(ek, _)| ek != k);
        self.0.insert(0, (k.to_string(), v.to_string()));
        self.0.truncate(32);
    }

    pub fn header(&self) -> String {
        self.0
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn keys(&self) -> Vec<&str> {
        self.0.iter().map(|(k, _)| k.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

    #[test]
    fn a_higher_version_may_append_fields_after_a_dash() {
        let v2 = format!("02{}-later-fields", &GOOD[2..]);
        assert_eq!(TraceParent::parse(&v2).map(|t| t.version), Ok(2));
        assert_eq!(
            TraceParent::parse(&format!("{GOOD}-x")),
            Err(TpError::BadLength),
            "but not version 00"
        );
    }

    #[test]
    fn non_ascii_input_is_rejected_without_slicing_a_char() {
        let h = format!("{}é{}", &GOOD[..10], &GOOD[12..]);
        assert_eq!(
            TraceParent::parse(&h),
            Err(TpError::NotLowerHex("non-ascii"))
        );
    }

    #[test]
    fn multi_tenant_keys_have_their_own_limits() {
        assert!(valid_key("tenant1@vendor"));
        assert!(!valid_key("tenant@Vendor"), "uppercase system id");
        assert!(
            !valid_key("t@vendorname-toolong"),
            "system id over 14 characters"
        );
        assert!(valid_key(&"k".repeat(256)) && !valid_key(&"k".repeat(257)));
    }
}
