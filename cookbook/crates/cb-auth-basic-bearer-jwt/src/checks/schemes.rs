//! Sections 2 to 4: HTTP Basic, API keys and opaque bearer tokens over HTTP.

use super::{Story, www};
use crate::crypto::b64_std_encode;
use crate::service::{API_KEY, OPAQUE};
use crate::transcript::{send, title};

/// 2. HTTP Basic: the challenge, credentials, failures.
pub(crate) async fn http_basic(st: &mut Story) {
    let c = st.c.clone();
    let srv = &st.srv;
    title("HTTP Basic: challenge, credentials, failures");
    let r = send(&c, c.get(srv.url("/basic"))).await;
    assert_eq!(r.status.as_u16(), 401);
    assert!(
        www(&r).starts_with("Basic realm="),
        "401 MUST carry WWW-Authenticate"
    );
    let r = send(
        &c,
        c.get(srv.url("/basic")).basic_auth("ann", Some("s3cret")),
    )
    .await;
    assert_eq!(
        (r.status.as_u16(), r.text()),
        (200, "hello ann".to_string())
    );
    println!(
        "(on the wire the header is: Authorization: Basic {} == base64(\"ann:s3cret\"): encoding, NOT encryption; use TLS)\n",
        b64_std_encode(b"ann:s3cret")
    );
    assert_eq!(b64_std_encode(b"ann:s3cret"), "YW5uOnMzY3JldA==");
    assert_eq!(
        send(
            &c,
            c.get(srv.url("/basic")).basic_auth("ann", Some("wrong"))
        )
        .await
        .status
        .as_u16(),
        401
    );
    assert_eq!(
        send(&c, c.get(srv.url("/basic")).basic_auth("nobody", Some("x")))
            .await
            .status
            .as_u16(),
        401
    );
    assert_eq!(
        c.get(srv.url("/basic"))
            .header("authorization", "Basic !!!not-base64")
            .send()
            .await
            .unwrap()
            .status(),
        401,
        "garbage is 401, not 500"
    );
    assert_eq!(
        c.get(srv.url("/basic"))
            .header("authorization", "basic YW5uOnMzY3JldA==")
            .send()
            .await
            .unwrap()
            .status(),
        200,
        "scheme is case-insensitive"
    );
}

/// 3. API keys: 401 against 403.
pub(crate) async fn api_keys(st: &mut Story) {
    let c = st.c.clone();
    let srv = &st.srv;
    title("API key: 401 vs 403");
    let r = send(&c, c.get(srv.url("/apikey"))).await;
    assert_eq!(r.status.as_u16(), 401);
    let r = send(
        &c,
        c.get(srv.url("/apikey"))
            .header("x-api-key", "ck_test_wrong"),
    )
    .await;
    assert_eq!(r.status.as_u16(), 401);
    let r = send(&c, c.get(srv.url("/apikey")).header("x-api-key", API_KEY)).await;
    assert_eq!(r.status.as_u16(), 200);
    let r = send(&c, c.post(srv.url("/apikey")).header("x-api-key", API_KEY)).await;
    assert_eq!(
        r.status.as_u16(),
        403,
        "authenticated, but a read-only key may not write; no new challenge"
    );
    assert!(r.h("www-authenticate").is_empty());
}

/// 4. Opaque bearer tokens (RFC 6750).
pub(crate) async fn opaque_bearer_tokens(st: &mut Story) {
    let c = st.c.clone();
    let srv = &st.srv;
    title("opaque Bearer token (RFC 6750)");
    assert_eq!(
        send(&c, c.get(srv.url("/opaque")))
            .await
            .h("www-authenticate"),
        "Bearer realm=\"pat\""
    );
    let r = send(&c, c.get(srv.url("/opaque")).bearer_auth("pat_wrong")).await;
    assert!(www(&r).contains("invalid_token"));
    assert_eq!(
        send(&c, c.get(srv.url("/opaque")).bearer_auth(OPAQUE))
            .await
            .text(),
        "token belongs to ann"
    );
}
