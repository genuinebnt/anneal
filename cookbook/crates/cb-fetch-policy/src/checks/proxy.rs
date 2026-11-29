//! A proxy set in the environment. A child process runs with `HTTP_PROXY` pointing at a fake proxy. Our client goes to
//! the pinned address; the same pins without `no_proxy` go to the proxy, which would look the name up itself.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use reqwest::Client;

use crate::checks::fakes::{Scripted, origin, response, serve, test_policy};
use crate::fetch::{NoLookups, fetch};

/// Runs in a child process whose `HTTP_PROXY` points at a local fake proxy.
pub async fn proxy_child(port: u16) {
    let url = format!("http://good.test:{port}/");
    let policy = test_policy(vec![origin("good.test", port)]);
    let resolver = Scripted::new("good.test", &[&["127.0.0.1"]]);
    let ours = fetch(&policy, resolver.as_ref(), &url).await.unwrap();
    // the same pins without `no_proxy`
    let careless = Client::builder()
        .dns_resolver(Arc::new(NoLookups))
        .resolve("good.test", "127.0.0.1:0".parse().unwrap())
        .build()
        .unwrap();
    let theirs = careless
        .get(url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    println!("{} / {theirs}", String::from_utf8(ours).unwrap());
}

/// `exe` is the demo binary: the binary passes itself, a test passes the path cargo gives it.
pub async fn proxy_checks(exe: &Path) {
    let target = serve(response("200 OK", "", "from the pinned address")).await;
    let proxy = serve(response("200 OK", "", "from the proxy")).await;
    let mut child = tokio::process::Command::new(exe);
    child
        .arg("proxy-child")
        .arg(target.address.port().to_string())
        .env_clear();
    child
        .env("HTTP_PROXY", format!("http://{}", proxy.address))
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(20), child.output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "from the pinned address / from the proxy"
    );
    assert_eq!(
        (
            target.hits.load(Ordering::SeqCst),
            proxy.hits.load(Ordering::SeqCst)
        ),
        (1, 1)
    );
    println!("environment proxy: ok");
}
