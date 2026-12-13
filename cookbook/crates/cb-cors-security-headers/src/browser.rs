//! A small model of what the browser enforces. The server runs every request it gets; the browser decides whether a
//! request needs a preflight first, and whether script may read the answer. curl and reqwest skip all of this.

use crate::transcript::Exch;

const SAFELISTED_HEADERS: [&str; 4] = [
    "accept",
    "accept-language",
    "content-language",
    "content-type",
];

/// Does `fetch()` need a preflight? (simplified from the Fetch standard)
pub(crate) fn needs_preflight(method: &str, headers: &[(&str, &str)]) -> bool {
    !["GET", "HEAD", "POST"].contains(&method)
        || headers.iter().any(|(k, v)| {
            let k = k.to_ascii_lowercase();
            !SAFELISTED_HEADERS.contains(&k.as_str())
                || (k == "content-type"
                    && ![
                        "application/x-www-form-urlencoded",
                        "multipart/form-data",
                        "text/plain",
                    ]
                    .contains(&v.split(';').next().unwrap().trim()))
        })
}

/// The check applied to a (final or preflight) response before script may see it.
pub(crate) fn browser_response_check(
    origin: &str,
    with_credentials: bool,
    acao: &str,
    acac: &str,
) -> Result<(), String> {
    if acao.is_empty() {
        return Err("no Access-Control-Allow-Origin header".into());
    }
    if acao == "*" && with_credentials {
        return Err("wildcard origin is not allowed when credentials are included".into());
    }
    if acao != "*" && acao != origin {
        return Err(format!(
            "Access-Control-Allow-Origin {acao:?} does not match {origin:?}"
        ));
    }
    if with_credentials && acac != "true" {
        return Err(
            "credentials included but Access-Control-Allow-Credentials is not 'true'".into(),
        );
    }
    Ok(())
}

pub(crate) fn browser_preflight_check(
    origin: &str,
    method: &str,
    req_headers: &[&str],
    creds: bool,
    r: &Exch,
) -> Result<(), String> {
    if !r.status.is_success() {
        return Err(format!("preflight status {}", r.status.as_u16()));
    }
    browser_response_check(
        origin,
        creds,
        &r.h("access-control-allow-origin"),
        &r.h("access-control-allow-credentials"),
    )?;
    let split = |h: String| {
        h.split(',')
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>()
    };
    let (methods, headers) = (
        split(r.h("access-control-allow-methods")),
        split(r.h("access-control-allow-headers")),
    );
    if !["GET", "HEAD", "POST"].contains(&method) && !methods.iter().any(|m| m == method) {
        return Err(format!(
            "method {method} not in Access-Control-Allow-Methods"
        ));
    }
    for h in req_headers
        .iter()
        .filter(|h| !SAFELISTED_HEADERS.contains(h))
    {
        if !headers.iter().any(|a| a.eq_ignore_ascii_case(h)) {
            return Err(format!(
                "request header {h} not in Access-Control-Allow-Headers"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_upload_with_parameters_is_still_simple() {
        let form = [("Content-Type", "multipart/form-data; boundary=x")];
        assert!(!needs_preflight("POST", &form));
        assert!(needs_preflight("POST", &[("X-Api-Key", "k")]));
    }

    #[test]
    fn the_origin_must_match_exactly() {
        let app = "https://app.example.com";
        assert!(browser_response_check(app, false, app, "").is_ok());
        assert!(browser_response_check(app, false, "https://app.example.com:8443", "").is_err());
        assert!(
            browser_response_check(app, true, app, "").is_err(),
            "credentials need ACAC: true"
        );
    }
}
