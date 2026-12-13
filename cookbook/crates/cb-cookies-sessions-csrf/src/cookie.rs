//! One cookie and its attributes: `Set-Cookie` serialization and parsing (Domain, Path, Max-Age, Expires, Secure,
//! HttpOnly, SameSite), and the request `Cookie` header. Unknown attributes are ignored, as RFC 6265 requires.

use axum::http::{HeaderMap, header};
use std::collections::HashMap;

use crate::dates::{fmt_http_date, parse_http_date};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum SameSite {
    Strict,
    Lax,
    None,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Cookie {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) domain: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) max_age: Option<i64>,
    pub(crate) expires: Option<i64>,
    pub(crate) secure: bool,
    pub(crate) http_only: bool,
    pub(crate) same_site: Option<SameSite>,
}

impl Cookie {
    pub(crate) fn new(name: &str, value: &str) -> Cookie {
        Cookie {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }
    pub(crate) fn serialize(&self) -> String {
        let mut s = format!("{}={}", self.name, self.value);
        if let Some(d) = &self.domain {
            s += &format!("; Domain={d}");
        }
        if let Some(p) = &self.path {
            s += &format!("; Path={p}");
        }
        if let Some(m) = self.max_age {
            s += &format!("; Max-Age={m}");
        }
        if let Some(e) = self.expires {
            s += &format!("; Expires={}", fmt_http_date(e));
        }
        if self.secure {
            s += "; Secure";
        }
        if self.http_only {
            s += "; HttpOnly";
        }
        if let Some(ss) = self.same_site {
            s += &format!("; SameSite={ss:?}");
        }
        s
    }
}

pub(crate) fn parse_set_cookie(s: &str) -> Option<Cookie> {
    let mut parts = s.split(';');
    let (name, value) = parts.next()?.split_once('=')?;
    if name.trim().is_empty() {
        return None;
    }
    let mut c = Cookie::new(name.trim(), value.trim());
    for attr in parts {
        let (k, v) = attr
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .unwrap_or((attr.trim(), ""));
        match k.to_ascii_lowercase().as_str() {
            "domain" => c.domain = Some(v.trim_start_matches('.').to_ascii_lowercase()),
            "path" => c.path = Some(v.to_string()),
            // RFC 6265 5.2.2: a DIGIT or "-" comes first, so "+5" is no Max-Age (`str::parse` would take it)
            "max-age" => c.max_age = v.parse().ok().filter(|_| !v.starts_with('+')),
            "expires" => c.expires = parse_http_date(v),
            "secure" => c.secure = true,
            "httponly" => c.http_only = true,
            "samesite" => {
                c.same_site = match v.to_ascii_lowercase().as_str() {
                    "strict" => Some(SameSite::Strict),
                    "lax" => Some(SameSite::Lax),
                    "none" => Some(SameSite::None),
                    _ => None,
                }
            }
            _ => {} // unknown attributes are ignored, as RFC 6265 requires
        }
    }
    Some(c)
}

/// Parse a request `Cookie: a=1; b=2` header into pairs.
fn parse_cookie_header(h: &str) -> Vec<(String, String)> {
    h.split(';')
        .filter_map(|p| p.trim().split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

pub(crate) fn cookies_of(h: &HeaderMap) -> HashMap<String, String> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(parse_cookie_header)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_are_case_insensitive_and_unknown_ones_are_ignored() {
        let c = parse_set_cookie(
            "id=42; DOMAIN=.Example.COM; path=/a; HTTPONLY; samesite=STRICT; Priority=High",
        )
        .unwrap();
        assert_eq!(
            c.domain.as_deref(),
            Some("example.com"),
            "leading dot dropped, lower case"
        );
        assert_eq!(c.path.as_deref(), Some("/a"));
        assert!(c.http_only && !c.secure);
        assert_eq!(c.same_site, Some(SameSite::Strict));
    }

    #[test]
    fn a_cookie_needs_a_name_and_an_equals_sign() {
        assert_eq!(parse_set_cookie("=v; Path=/"), None);
        assert_eq!(parse_set_cookie("novalue"), None);
        assert_eq!(parse_set_cookie("e=").unwrap().value, "");
    }

    #[test]
    fn max_age_is_digits_with_an_optional_minus() {
        assert_eq!(
            parse_set_cookie("a=1; Max-Age=60").unwrap().max_age,
            Some(60)
        );
        assert_eq!(
            parse_set_cookie("a=1; Max-Age=-1").unwrap().max_age,
            Some(-1)
        );
        assert_eq!(
            parse_set_cookie("a=1; Max-Age=+60").unwrap().max_age,
            None,
            "a plus sign is not allowed"
        );
    }

    #[test]
    fn the_request_header_splits_on_semicolons() {
        assert_eq!(
            parse_cookie_header("a=1; b=2;c=x=y"),
            vec![
                ("a".into(), "1".into()),
                ("b".into(), "2".into()),
                ("c".into(), "x=y".into())
            ]
        );
    }
}
