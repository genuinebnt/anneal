//! Lookups and pinning. A bad address in an answer refuses the whole answer, the pinned client makes no lookup of its
//! own, and the experiment: a name that answers with an allowed address once and a forbidden one next. The broken
//! version below checks one lookup and lets the client make another, so it reads the secret. The pinned fetch does not.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use reqwest::Client;
use tokio::net::TcpListener;

use crate::addresses::{checked_addresses, is_public};
use crate::checks::fakes::{
    AsReqwest, Scripted, Server, origin, response, serve, serve_on, test_policy,
};
use crate::fetch::{fetch, pinned_client};
use crate::policy::{Policy, Refused, check_url};

/// VULNERABLE, on purpose: checks one lookup and lets the client make another.
async fn vuln_check_then_fetch(
    policy: &Policy,
    resolver: Arc<Scripted>,
    text: &str,
) -> Result<String, Refused> {
    let url = check_url(policy, text)?;
    checked_addresses(policy, resolver.as_ref(), &url).await?;
    let client = Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(AsReqwest(resolver)))
        .build()
        .map_err(|_| Refused::Transport)?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|_| Refused::Transport)?;
    response.text().await.map_err(|_| Refused::Transport)
}

pub async fn lookup_checks() {
    let mut policy = test_policy(vec![
        origin("good.test", 80),
        origin("10.0.0.7", 80),
        origin("[::1]", 80),
        origin("127.0.0.1", 80),
    ]);
    policy.address_ok = is_public;
    let url = check_url(&policy, "http://good.test/").unwrap();
    // one bad address in the answer refuses the whole answer
    let mixed = Scripted::new("good.test", &[&["1.1.1.1", "10.0.0.7"]]);
    let got = checked_addresses(&policy, mixed.as_ref(), &url).await;
    assert_eq!(
        got.unwrap_err(),
        Refused::Address("10.0.0.7".parse().unwrap())
    );
    let none = Scripted::new("good.test", &[&[]]);
    assert_eq!(
        checked_addresses(&policy, none.as_ref(), &url)
            .await
            .unwrap_err(),
        Refused::Lookup
    );
    // an address in the URL is checked too, although nothing looks it up, and being listed does not excuse it
    let unused = Scripted::new("nothing.test", &[&[]]);
    for text in ["http://10.0.0.7/", "http://[::1]/", "http://127.1/"] {
        let url = check_url(&policy, text).unwrap();
        assert!(
            matches!(
                checked_addresses(&policy, unused.as_ref(), &url).await,
                Err(Refused::Address(_))
            ),
            "{text}"
        );
    }
    assert_eq!(unused.asked.load(Ordering::SeqCst), 0);
    println!("lookups: ok");
}

pub async fn pinning_checks() {
    // With the real rule, a name that resolves to this machine is refused and the server never hears of it.
    let server = serve(response("200 OK", "", "hello")).await;
    let port = server.address.port();
    let url = format!("http://good.test:{port}/");
    let mut strict = test_policy(vec![origin("good.test", port)]);
    strict.address_ok = is_public;
    let local = Scripted::new("good.test", &[&["127.0.0.1"]]);
    assert_eq!(
        fetch(&strict, local.as_ref(), &url).await,
        Err(Refused::Address("127.0.0.1".parse().unwrap()))
    );
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);

    // With the test rule, the same request goes through, after exactly one lookup.
    let policy = test_policy(vec![origin("good.test", port)]);
    let local = Scripted::new("good.test", &[&["127.0.0.1"]]);
    assert_eq!(
        fetch(&policy, local.as_ref(), &url).await,
        Ok(b"hello".to_vec())
    );
    assert_eq!(local.asked.load(Ordering::SeqCst), 1);

    // A listed address written in the URL works too, and nothing is looked up.
    let literal = test_policy(vec![origin("127.0.0.1", port)]);
    let unused = Scripted::new("nothing.test", &[&[]]);
    assert_eq!(
        fetch(&literal, unused.as_ref(), &format!("http://127.1:{port}/")).await,
        Ok(b"hello".to_vec())
    );

    // A client of ours cannot look up a name that was not pinned.
    let client = pinned_client("good.test", &["127.0.0.1".parse().unwrap()]).unwrap();
    assert!(
        client
            .get(format!("http://localhost:{port}/"))
            .send()
            .await
            .is_err()
    );
    println!("pinning: ok");
}

/// Two servers share a port: one on 127.0.0.1 (allowed here) and one on ::1 (not allowed).
async fn two_servers() -> Option<(Server, Server)> {
    for _ in 0..20 {
        let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = first.local_addr().unwrap().port();
        if let Ok(second) = TcpListener::bind(("::1", port)).await {
            let open = serve_on(first, response("200 OK", "", "public page")).await;
            let secret = serve_on(second, response("200 OK", "", "internal secret")).await;
            return Some((open, secret));
        }
    }
    None
}

pub async fn rebinding_checks() {
    let Some((open, secret)) = two_servers().await else {
        println!("name changes between check and use: SKIPPED, this machine has no IPv6 loopback");
        return;
    };
    let port = open.address.port();
    let url = format!("http://good.test:{port}/");
    let policy = test_policy(vec![origin("good.test", port)]);

    // the name answers with an allowed address once, then with a forbidden one
    let changing = Scripted::new("good.test", &[&["127.0.0.1"], &["::1"]]);
    let got = vuln_check_then_fetch(&policy, changing.clone(), &url).await;
    assert_eq!(
        got,
        Ok("internal secret".to_string()),
        "the attack must work on the broken version"
    );
    assert_eq!(changing.asked.load(Ordering::SeqCst), 2);

    let before = secret.hits.load(Ordering::SeqCst);
    let changing = Scripted::new("good.test", &[&["127.0.0.1"], &["::1"]]);
    assert_eq!(
        fetch(&policy, changing.as_ref(), &url).await,
        Ok(b"public page".to_vec())
    );
    assert_eq!(changing.asked.load(Ordering::SeqCst), 1);
    assert_eq!(secret.hits.load(Ordering::SeqCst), before);
    println!("name changes between check and use: ok");
}
