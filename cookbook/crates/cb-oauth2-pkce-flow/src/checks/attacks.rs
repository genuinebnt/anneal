//! Sections 5 to 9: the attacks that must fail (a stolen code, a replayed code, a tampered `redirect_uri`, a forged
//! `state`), and the other protocol checks.

use std::sync::atomic::Ordering::SeqCst;

use super::Story;
use super::browser::{browse, direct_authorize, exchange, qp, req_id, submit_consent};
use crate::protocol::{CLIENT_ID, CODE_TTL, pct, pkce_challenge};
use crate::transcript::{call, mask, quiet};

/// 5. Attack: authorization code interception (no verifier).
pub(crate) async fn code_interception(st: &mut Story) {
    let env = &st.env;
    let cb = env.ca_s.url("/callback");
    println!("\n==== 5. attack: authorization code interception (no verifier) ====");
    let verifier = "V".repeat(43);
    let loc = direct_authorize(env, &verifier, "st-int", "notes:read", &cb).await;
    println!(
        "   (the victim's redirect, intercepted by malware / a malicious app registered for the scheme):\n   {}",
        mask(&loc)
    );
    let stolen = qp(&loc, "code").unwrap();
    assert_eq!(qp(&loc, "state").as_deref(), Some("st-int"));
    let r = exchange(
        env,
        &stolen,
        &cb,
        &"A".repeat(43),
        "attacker exchanges the stolen code with his own verifier",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    assert!(
        r.json()["error_description"]
            .as_str()
            .unwrap()
            .contains("PKCE")
    );
    let r = exchange(env, &stolen, &cb, "", "attacker without any verifier").await;
    assert_eq!(r.status, 400);
    let r = exchange(
        env,
        &stolen,
        &cb,
        &verifier,
        "the legitimate client (knows the verifier) still succeeds",
    )
    .await;
    assert_eq!(r.status, 200);
    let victim_at = r.json()["access_token"].as_str().unwrap().to_string();
    st.verifier = verifier;
    st.stolen = stolen;
    st.victim_at = victim_at;
}

/// 6. Attack: authorization code replay.
pub(crate) async fn code_replay(st: &mut Story) {
    let env = &st.env;
    let cb = env.ca_s.url("/callback");
    let (verifier, stolen, victim_at) =
        (st.verifier.clone(), st.stolen.clone(), st.victim_at.clone());
    println!("\n==== 6. attack: authorization code REPLAY ====");
    let r = exchange(
        env,
        &stolen,
        &cb,
        &verifier,
        "replaying the same code (even with the right verifier)",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    let r = call(
        &env.c,
        env.c
            .get(env.rs_s.url("/api/notes"))
            .bearer_auth(&victim_at),
        "tokens minted from a replayed code are revoked",
    )
    .await;
    assert_eq!(r.status, 401);
}

/// 7. Attack: redirect_uri tampering.
pub(crate) async fn redirect_uri_tampering(st: &mut Story) {
    let env = &st.env;
    let (cb, cb2) = (env.ca_s.url("/callback"), env.ca_s.url("/callback-alt"));
    let verifier = st.verifier.clone();
    println!("\n==== 7. attack: redirect_uri tampering ====");
    let evil = "http://evil.example/steal";
    let url = format!(
        "{}/authorize?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope=notes:read&state=x&code_challenge={}&code_challenge_method=S256",
        env.as_s.url(""),
        pct(evil),
        pct(&pkce_challenge(&verifier))
    );
    let r = call(
        &env.c,
        env.c.get(url),
        "authorize with an unregistered redirect_uri: shown an error, NOT redirected",
    )
    .await;
    assert_eq!((r.status, r.h("location").as_str()), (400, ""));
    let loc = direct_authorize(env, &verifier, "st-ru", "notes:read", &cb).await;
    let r = exchange(
        env,
        &qp(&loc, "code").unwrap(),
        &cb2,
        &verifier,
        "code issued for /callback, redeemed with another (registered!) redirect_uri",
    )
    .await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    assert!(
        r.json()["error_description"]
            .as_str()
            .unwrap()
            .contains("redirect_uri")
    );
    let loc = direct_authorize(env, &verifier, "st-ru2", "notes:read", &cb).await;
    let r = exchange(
        env,
        &qp(&loc, "code").unwrap(),
        &format!("{cb}/"),
        &verifier,
        "trailing slash: matching is EXACT string comparison",
    )
    .await;
    assert_eq!(r.status, 400);
}

/// 8. Attack: state mismatch (login CSRF).
pub(crate) async fn state_mismatch(st: &mut Story) {
    let env = &st.env;
    println!("\n==== 8. attack: state mismatch (login CSRF) ====");
    // the attacker completes a flow with HIS account and hands the callback URL to the victim
    let mut attacker_ck = None;
    let (_, last_a) = browse(
        env,
        format!("{}?scope=notes%3Aread", env.ca_s.url("/start")),
        &mut attacker_ck,
        "",
    )
    .await;
    quiet(true);
    let atk = submit_consent(env, &req_id(&last_a), "allow", "").await;
    quiet(false);
    let attacker_callback = atk.h("location");
    let mut victim_ck = None;
    let (_, _) = browse(
        env,
        format!("{}?scope=notes%3Aread", env.ca_s.url("/start")),
        &mut victim_ck,
        "/consent",
    )
    .await;
    let r = call(
        &env.c,
        env.c
            .get(&attacker_callback)
            .header("cookie", format!("sid={}", victim_ck.unwrap())),
        "victim's browser (own session cookie) is made to load the ATTACKER's callback URL",
    )
    .await;
    assert_eq!(r.status, 400);
    assert!(
        r.json()["error"]
            .as_str()
            .unwrap()
            .contains("state mismatch")
    );
    let r = call(
        &env.c,
        env.c.get(&attacker_callback),
        "same, but with no session cookie at all",
    )
    .await;
    assert_eq!(r.status, 400);
}

/// 9. Other protocol checks: PKCE downgrade, an expired code, a forbidden scope, Deny.
pub(crate) async fn other_protocol_checks(st: &mut Story) {
    let env = &st.env;
    let cb = env.ca_s.url("/callback");
    let verifier = st.verifier.clone();
    println!("\n==== 9. other protocol checks ====");
    let url = format!(
        "{}/authorize?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope=notes:read&state=s9",
        env.as_s.url(""),
        pct(&cb)
    );
    let r = call(
        &env.c,
        env.c.get(url),
        "PKCE downgrade (no code_challenge): error is delivered to the redirect_uri",
    )
    .await;
    assert_eq!(r.status, 302);
    assert!(
        r.h("location").contains("error=invalid_request") && r.h("location").contains("state=s9")
    );
    let loc = direct_authorize(env, &verifier, "st-exp", "notes:read", &cb).await;
    env.clock.fetch_add(CODE_TTL + 1, SeqCst);
    let r = exchange(
        env,
        &qp(&loc, "code").unwrap(),
        &cb,
        &verifier,
        "code redeemed after its 60s lifetime",
    )
    .await;
    assert!(
        r.json()["error_description"]
            .as_str()
            .unwrap()
            .contains("expired")
    );
    let url = format!(
        "{}/authorize?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope=admin&state=s9&code_challenge={}&code_challenge_method=S256",
        env.as_s.url(""),
        pct(&cb),
        pct(&pkce_challenge(&verifier))
    );
    let r = call(&env.c, env.c.get(url), "scope the client may not request").await;
    assert!(r.h("location").contains("error=invalid_scope"));
    let mut ck = None;
    let (consent, last) = browse(
        env,
        format!("{}?scope=notes%3Aread", env.ca_s.url("/start")),
        &mut ck,
        "",
    )
    .await;
    assert_eq!(consent.status, 200);
    let deny = submit_consent(env, &req_id(&last), "deny", "user clicks Deny").await;
    let (r, _) = browse(env, deny.h("location"), &mut ck, "").await;
    assert_eq!(
        (r.status, r.json()["error"].as_str()),
        (403, Some("access_denied"))
    );
}
