//! The compiler bench's live half: one build of the owner's code on Compiler Explorer, asked for by this server when the owner
//! presses Compile. Nothing is sent before that. Only the compilers named in `content/security/bench/compilers.toml` can be
//! asked, and the site is asked to compile only, never to run the program.
//!
//! API: <https://github.com/compiler-explorer/compiler-explorer/blob/main/docs/API.md>. `ANNEAL_COMPILER_EXPLORER` names another
//! server (one you host, or the tests' own), or `off` turns this off.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::error::{ApiError, ApiResult};

const PUBLIC_URL: &str = "https://godbolt.org";
const TIMEOUT: Duration = Duration::from_secs(25);
const MAX_SOURCE: usize = 20_000;
const MAX_FLAGS: usize = 300;
/// The longest listing sent on to the page, and the largest answer read.
const MAX_LINES: usize = 3_000;
const MAX_ANSWER: usize = 8 * 1024 * 1024;

/// Where Compiler Explorer is, or `None` when it is turned off.
pub fn base_url() -> Option<String> {
    match std::env::var("ANNEAL_COMPILER_EXPLORER") {
        Ok(v) if v.trim() == "off" => None,
        Ok(v) if !v.trim().is_empty() => Some(v.trim().trim_end_matches('/').to_owned()),
        _ => Some(PUBLIC_URL.to_owned()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompileBody {
    /// A compiler's id on Compiler Explorer.
    compiler: String,
    flags: String,
    source: String,
}

/// A listing: each line of assembly with the source line it came from, 0 for none.
#[derive(Debug, PartialEq, Serialize)]
pub struct Listing {
    pub ok: bool,
    pub lines: Vec<String>,
    pub from: Vec<u32>,
    /// What the compiler said, as plain text.
    pub messages: String,
}

#[derive(Deserialize)]
struct Answer {
    code: i32,
    #[serde(default)]
    asm: Vec<AsmLine>,
    #[serde(default)]
    stderr: Vec<Text>,
}

#[derive(Deserialize)]
struct Text {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct AsmLine {
    #[serde(default)]
    text: String,
    source: Option<Source>,
}

#[derive(Deserialize)]
struct Source {
    /// `null` for the code that was sent; a header otherwise.
    file: Option<String>,
    line: Option<u32>,
}

/// Terminal colours out: `ESC [ … letter`.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            it.by_ref().find(|c| c.is_ascii_alphabetic());
        } else {
            out.push(c);
        }
    }
    out
}

fn listing(a: Answer) -> Listing {
    let ok = a.code == 0;
    let asm = if ok { a.asm } else { Vec::new() };
    let (lines, from) = asm
        .into_iter()
        .take(MAX_LINES)
        .map(|l| (l.text.replace('\t', "    "), l.source.filter(|s| s.file.is_none()).and_then(|s| s.line).unwrap_or(0)))
        .unzip();
    Listing { ok, lines, from, messages: a.stderr.iter().map(|t| plain(&t.text)).collect::<Vec<_>>().join("\n") }
}

fn request(source: &str, flags: &str) -> Value {
    json!({
        "source": source,
        "lang": "c",
        "allowStoreCodeDebug": false,
        "options": {
            "userArguments": flags,
            "compilerOptions": { "skipAsm": false, "executorRequest": false },
            "filters": { "binary": false, "binaryObject": false, "execute": false, "intel": true, "demangle": true, "labels": true, "directives": true, "commentOnly": true, "libraryCode": false, "trim": false },
            "tools": [],
            "libraries": [],
        },
    })
}

/// `POST /api/security/compile`: one build, live.
pub async fn compile(State(s): State<AppState>, Json(b): Json<CompileBody>) -> ApiResult<Json<Listing>> {
    let base = base_url().ok_or_else(|| ApiError::Upstream("Live compiling is turned off on this server.".into()))?;
    if !s.catalog.security.compilers.iter().any(|c| c.id == b.compiler) {
        return Err(ApiError::BadRequest(format!("{:?} is not one of the bench's compilers", b.compiler)));
    }
    if b.source.trim().is_empty() || b.source.len() > MAX_SOURCE || b.flags.len() > MAX_FLAGS {
        return Err(ApiError::BadRequest(format!("send some code, at most {MAX_SOURCE} bytes of it and {MAX_FLAGS} of flags")));
    }
    let failed = |e: reqwest::Error| {
        tracing::warn!(error = %e, "Compiler Explorer");
        ApiError::Upstream(if e.is_timeout() { "Compiler Explorer took too long. Try again in a moment.".into() } else { "Compiler Explorer did not answer. Try again in a moment.".to_owned() })
    };
    let http = reqwest::Client::builder().timeout(TIMEOUT).build().map_err(failed)?;
    let mut res = http
        .post(format!("{base}/api/compiler/{}/compile", b.compiler))
        .header("accept", "application/json")
        .json(&request(&b.source, &b.flags))
        .send()
        .await
        .map_err(failed)?;
    if !res.status().is_success() {
        return Err(ApiError::Upstream(format!("Compiler Explorer refused this build ({}).", res.status().as_u16())));
    }
    let mut body = Vec::new();
    while let Some(part) = res.chunk().await.map_err(failed)? {
        body.extend_from_slice(&part);
        if body.len() > MAX_ANSWER {
            return Err(ApiError::Upstream("Compiler Explorer sent more output than this page can show.".into()));
        }
    }
    let answer: Answer = serde_json::from_slice(&body).map_err(|_| ApiError::Upstream("Compiler Explorer's answer could not be read.".into()))?;
    Ok(Json(listing(answer)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_keeps_only_lines_of_the_code_sent() {
        let a: Answer = serde_json::from_value(json!({
            "code": 0,
            "asm": [{ "text": "f:", "source": null }, { "text": "\tret", "source": { "file": null, "line": 3 } }, { "text": "x", "source": { "file": "/usr/include/a.h", "line": 9 } }],
            "stderr": [{ "text": "\u{1b}[01m\u{1b}[Kwarning\u{1b}[m\u{1b}[K: hm" }],
        }))
        .unwrap();
        assert_eq!(listing(a), Listing { ok: true, lines: vec!["f:".into(), "    ret".into(), "x".into()], from: vec![0, 3, 0], messages: "warning: hm".into() });
    }

    #[test]
    fn a_failed_build_has_messages_and_no_listing() {
        let a: Answer = serde_json::from_value(json!({ "code": 1, "asm": [{ "text": "<Compilation failed>" }], "stderr": [{ "text": "error: no" }] })).unwrap();
        assert_eq!(listing(a), Listing { ok: false, lines: vec![], from: vec![], messages: "error: no".into() });
    }

    #[test]
    fn the_site_is_never_asked_to_run_the_program() {
        let r = request("int main(void) {}", "-O2");
        assert_eq!(r["options"]["filters"]["execute"], false);
        assert_eq!(r["options"]["compilerOptions"]["executorRequest"], false);
        assert_eq!(r["allowStoreCodeDebug"], false);
    }
}
