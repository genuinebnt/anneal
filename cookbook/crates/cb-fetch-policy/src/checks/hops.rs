//! Each hop and each body. Redirects to an origin that is not listed are refused, a listed one is looked up and
//! checked again, and a loop stops at the limit. Then the limits: status, encoding, the byte count (announced and
//! real), a broken answer, and one deadline that a slow drip cannot dodge.

use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use reqwest::Url;

use crate::addresses::Lookup;
use crate::checks::fakes::{Reply, Scripted, origin, response, serve, test_policy};
use crate::fetch::{fetch, redirect_target};
use crate::policy::Refused;

pub async fn redirect_checks() {
    let secret = serve(response("200 OK", "", "internal secret")).await;
    let secret_port = secret.address.port();
    let nowhere = Scripted::new("good.test", &[&["127.0.0.1"]]);

    // to an origin that is not listed: by address, scheme-relative, and by another name
    for location in [
        format!("http://127.0.0.1:{secret_port}/"),
        format!("//127.0.0.1:{secret_port}/"),
        format!("http://evil.test:{secret_port}/"),
    ] {
        let server = serve(response(
            "302 Found",
            &format!("Location: {location}\r\n"),
            "",
        ))
        .await;
        let port = server.address.port();
        let policy = test_policy(vec![origin("good.test", port)]);
        let got = fetch(
            &policy,
            nowhere.as_ref(),
            &format!("http://good.test:{port}/"),
        )
        .await;
        assert_eq!(got, Err(Refused::NotListed), "{location}");
    }
    assert_eq!(secret.hits.load(Ordering::SeqCst), 0);

    // to a listed name: the new hop is looked up and checked again
    let location = format!("Location: http://other.test:{secret_port}/\r\n");
    let server = serve(response("307 Temporary Redirect", &location, "")).await;
    let port = server.address.port();
    let policy = test_policy(vec![
        origin("good.test", port),
        origin("other.test", secret_port),
    ]);
    struct Two;
    impl Lookup for Two {
        async fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
            let text = if host == "good.test" {
                "127.0.0.1"
            } else {
                "10.0.0.7"
            };
            Ok(vec![text.parse().unwrap()])
        }
    }
    let got = fetch(&policy, &Two, &format!("http://good.test:{port}/")).await;
    assert_eq!(got, Err(Refused::Address("10.0.0.7".parse().unwrap())));

    // a loop stops at the limit; a relative target that is allowed works
    let looping = serve(response(
        "301 Moved Permanently",
        "Location: /again\r\n",
        "",
    ))
    .await;
    let port = looping.address.port();
    let policy = test_policy(vec![origin("good.test", port)]);
    let got = fetch(
        &policy,
        nowhere.as_ref(),
        &format!("http://good.test:{port}/"),
    )
    .await;
    assert_eq!(got, Err(Refused::TooManyRedirects));
    assert_eq!(
        looping.hits.load(Ordering::SeqCst),
        4,
        "the first request and three redirects"
    );

    let from = Url::parse("https://good.test/a/b").unwrap();
    assert_eq!(
        redirect_target(&from, "c"),
        Ok("https://good.test/a/c".to_string())
    );
    assert_eq!(
        redirect_target(&from, "http://good.test/"),
        Err(Refused::Redirect)
    );
    assert_eq!(
        redirect_target(&from, "/\\evil.test"),
        Err(Refused::Redirect)
    );
    assert_eq!(
        redirect_target(&from, "/\t/evil.test"),
        Err(Refused::Redirect)
    );
    println!("redirects: ok");
}

pub async fn limit_checks() {
    let nowhere = Scripted::new("good.test", &[&["127.0.0.1"]]);
    let get = async |reply: Reply, deadline_ms: u64| {
        let server = serve(reply).await;
        let port = server.address.port();
        let mut policy = test_policy(vec![origin("good.test", port)]);
        policy.deadline = Duration::from_millis(deadline_ms);
        fetch(
            &policy,
            nowhere.as_ref(),
            &format!("http://good.test:{port}/"),
        )
        .await
    };
    let exact = "a".repeat(1000);
    assert_eq!(
        get(response("200 OK", "", &exact), 5000)
            .await
            .map(|b| b.len()),
        Ok(1000)
    );
    assert_eq!(
        get(response("200 OK", "", &"a".repeat(1001)), 5000).await,
        Err(Refused::TooLarge)
    );
    // a huge announced length is refused before the body arrives
    let huge = Reply::Bytes(b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n".to_vec());
    assert_eq!(get(huge, 5000).await, Err(Refused::TooLarge));
    // no announced length: only counting stops it
    let mut endless = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    endless.extend(std::iter::repeat_n(b'a', 100_000));
    assert_eq!(
        get(Reply::Bytes(endless), 5000).await,
        Err(Refused::TooLarge)
    );
    assert_eq!(
        get(response("200 OK", "Content-Encoding: gzip\r\n", "zz"), 5000).await,
        Err(Refused::Encoded)
    );
    assert_eq!(
        get(response("404 Not Found", "", "no"), 5000).await,
        Err(Refused::Status(404))
    );
    assert_eq!(
        get(Reply::Bytes(b"not http at all\r\n\r\n".to_vec()), 5000).await,
        Err(Refused::Transport)
    );
    assert_eq!(
        get(
            Reply::Bytes(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nshort".to_vec()),
            5000
        )
        .await,
        Err(Refused::Transport)
    );
    // each byte arrives in time, but the whole answer never does; only the deadline can say TooSlow
    for slow in [Reply::Drip, Reply::Silent] {
        assert_eq!(get(slow, 300).await, Err(Refused::TooSlow));
    }
    println!("size and time limits: ok");
}
