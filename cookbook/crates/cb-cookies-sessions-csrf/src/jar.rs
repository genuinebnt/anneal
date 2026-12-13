//! The browser's cookie jar, by the rules of RFC 6265: which `Set-Cookie` it stores (Domain must match, no public
//! suffix, Secure only from https, SameSite=None needs Secure), when a cookie expires (Max-Age beats Expires), and which
//! cookies it sends with a request (host, path, Secure, SameSite), longest path first.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::cookie::{Cookie, SameSite, parse_set_cookie};

/// What kind of request is the browser making? (for SameSite)
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Ctx {
    SameSite,
    CrossSiteNavGet,
    CrossSiteNavPost,
    CrossSiteSubrequest,
}

pub(crate) fn samesite_allows(ss: Option<SameSite>, ctx: Ctx) -> bool {
    matches!(
        (ss.unwrap_or(SameSite::Lax), ctx),
        (_, Ctx::SameSite) | (SameSite::None, _) | (SameSite::Lax, Ctx::CrossSiteNavGet)
    )
}

fn domain_match(host: &str, d: &str) -> bool {
    host == d || host.ends_with(&format!(".{d}"))
}

fn path_match(req: &str, cookie: &str) -> bool {
    req == cookie
        || (req.starts_with(cookie)
            && (cookie.ends_with('/') || req[cookie.len()..].starts_with('/')))
}

/// RFC 6265 5.1.4: directory of the request path.
fn default_path(req: &str) -> String {
    match req.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => req[..i].into(),
    }
}

struct Stored {
    c: Cookie,
    domain: String,
    host_only: bool,
    path: String,
    expires_at: Option<i64>,
    seq: u64,
}

pub(crate) struct Jar {
    items: Vec<Stored>,
    now: Arc<AtomicU64>,
    seq: u64,
}

impl Jar {
    pub(crate) fn new(now: Arc<AtomicU64>) -> Jar {
        Jar {
            items: vec![],
            now,
            seq: 0,
        }
    }
    fn now(&self) -> i64 {
        self.now.load(Ordering::SeqCst) as i64
    }
    /// Apply a Set-Cookie received from `host` for a request to `req_path`. Returns what happened.
    pub(crate) fn store(
        &mut self,
        host: &str,
        req_path: &str,
        https: bool,
        set_cookie: &str,
    ) -> Result<&'static str, &'static str> {
        let c = parse_set_cookie(set_cookie).ok_or("unparseable")?;
        let (domain, host_only) = match &c.domain {
            Some(d) if !d.contains('.') => {
                return Err("rejected: domain looks like a public suffix");
            }
            Some(d) if !domain_match(host, d) => {
                return Err("rejected: Domain does not match the request host");
            }
            Some(d) => (d.clone(), false),
            None => (host.to_string(), true),
        };
        if c.secure && !https {
            return Err("rejected: Secure cookie from an insecure origin");
        }
        if c.same_site == Some(SameSite::None) && !c.secure {
            return Err("rejected: SameSite=None requires Secure");
        }
        let path = c
            .path
            .clone()
            .filter(|p| p.starts_with('/'))
            .unwrap_or_else(|| default_path(req_path));
        let now = self.now();
        // Max-Age beats Expires (RFC 6265 5.3 step 3)
        let expires_at = match (c.max_age, c.expires) {
            (Some(m), _) => Some(now + m.max(-1)),
            (None, Some(e)) => Some(e),
            _ => None,
        };
        self.items
            .retain(|s| !(s.c.name == c.name && s.domain == domain && s.path == path));
        if expires_at.is_some_and(|e| e <= now) {
            return Ok("deleted (already expired)");
        }
        self.seq += 1;
        self.items.push(Stored {
            c,
            domain,
            host_only,
            path,
            expires_at,
            seq: self.seq,
        });
        Ok("stored")
    }
    /// The `Cookie` header value to send, if any.
    pub(crate) fn header(&self, host: &str, path: &str, https: bool, ctx: Ctx) -> Option<String> {
        let now = self.now();
        let mut hits: Vec<&Stored> = self
            .items
            .iter()
            .filter(|s| s.expires_at.is_none_or(|e| e > now))
            .filter(|s| {
                if s.host_only {
                    host == s.domain
                } else {
                    domain_match(host, &s.domain)
                }
            })
            .filter(|s| path_match(path, &s.path))
            .filter(|s| !s.c.secure || https)
            .filter(|s| samesite_allows(s.c.same_site, ctx))
            .collect();
        hits.sort_by(|a, b| b.path.len().cmp(&a.path.len()).then(a.seq.cmp(&b.seq))); // longer paths first
        (!hits.is_empty()).then(|| {
            hits.iter()
                .map(|s| format!("{}={}", s.c.name, s.c.value))
                .collect::<Vec<_>>()
                .join("; ")
        })
    }
    pub(crate) fn get(&self, name: &str) -> Option<String> {
        self.items
            .iter()
            .find(|s| s.c.name == name)
            .map(|s| s.c.value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_path_matches_only_on_a_segment_boundary() {
        assert!(path_match("/admin", "/admin"));
        assert!(path_match("/admin/users", "/admin"));
        assert!(path_match("/admin/users", "/admin/"));
        assert!(!path_match("/administrator", "/admin"));
        assert!(!path_match("/", "/admin"));
    }

    #[test]
    fn the_default_path_is_the_directory_of_the_request() {
        assert_eq!(default_path("/v1/items"), "/v1");
        assert_eq!(default_path("/items"), "/");
        assert_eq!(default_path(""), "/");
    }

    #[test]
    fn a_domain_matches_itself_and_its_subdomains_only() {
        assert!(domain_match("example.com", "example.com"));
        assert!(domain_match("api.example.com", "example.com"));
        assert!(!domain_match("badexample.com", "example.com"));
    }
}
