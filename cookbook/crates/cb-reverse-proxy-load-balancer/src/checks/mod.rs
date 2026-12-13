//! The checks: eight numbered sections the demo prints. `cargo test` runs each one as a test (`tests/checks.rs`),
//! and the binary runs them all in order. Each section prints its transcripts and panics on the first failed assert.
//!
//! The sections share one proxy and three backends, and later ones see what earlier ones did (the strategy in use,
//! the request ids handed out, a crashed backend). So [`run_through`] always starts fresh servers and runs every
//! section up to the one asked for.

use reqwest::Client;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

use crate::backends::{Ctl, start_backend};
use crate::proxy::{new_px, start_proxy};
use crate::strategy::RoundRobin;
use crate::transcript::{Resp, Srv};
use crate::upstream::Px;

// One module per group of sections, in the order the binary runs them.
mod balancing; // 6
mod forwarding; // 1 to 5
mod health; // 7 and 8

use balancing::strategies;
use forwarding::{both_legs, forwarded_headers_trust, hop_by_hop_headers, request_ids, streaming};
use health::{active_health_checks, retries_ejection_timeouts};

/// How many sections there are.
pub const SECTIONS: usize = 8;

/// The lab: three backends with their controls, the proxy in front of them, its injectable clock, and the client.
/// Section 8 crashes b2, so it is an `Option`.
pub(crate) struct Lab {
    c: Client,
    s1: Srv,
    s2: Option<Srv>,
    s3: Srv,
    c1: Arc<Ctl>,
    c2: Arc<Ctl>,
    c3: Arc<Ctl>,
    clock: Arc<AtomicU64>,
    px: Arc<Px>,
    proxy_srv: Srv,
}

/// Runs section `n` (1 to [`SECTIONS`]).
pub(crate) async fn section(lab: &mut Lab, n: usize) {
    match n {
        1 => both_legs(lab).await,
        2 => hop_by_hop_headers(lab).await,
        3 => forwarded_headers_trust(lab).await,
        4 => request_ids(lab).await,
        5 => streaming(lab).await,
        6 => strategies(lab).await,
        7 => active_health_checks(lab).await,
        8 => retries_ejection_timeouts(lab).await,
        _ => panic!("there is no section {n}"),
    }
}

/// Starts fresh servers, runs sections 1 to `last` in order, and stops the servers.
pub async fn run_through(last: usize) {
    let mut lab = Lab::start().await;
    for n in 1..=last {
        section(&mut lab, n).await;
    }
    lab.finish().await;
}

pub(crate) fn served_by(r: &Resp) -> String {
    r.h("x-served-by")
}
pub(crate) fn show_leg2(r: &Resp) {
    let j = r.json();
    println!(
        "   leg 2, what {} actually received:\n   > {} {} HTTP/1.1",
        j["backend"].as_str().unwrap_or("?"),
        j["method"].as_str().unwrap_or("?"),
        j["uri"].as_str().unwrap_or("?")
    );
    let mut hs: Vec<_> = j["headers"]
        .as_object()
        .map(|o| o.iter().collect())
        .unwrap_or_default();
    hs.sort_by_key(|(k, _)| k.to_string());
    for (k, v) in hs {
        if k != "host" {
            println!("   > {k}: {}", v.as_str().unwrap_or(""));
        }
    }
}
pub(crate) fn reset_hits(c: &[&Arc<Ctl>]) {
    for x in c {
        x.hits.store(0, SeqCst);
    }
}
impl Lab {
    /// Starts three backends (weights 5, 1, 1) and a round-robin proxy in front of them.
    pub(crate) async fn start() -> Lab {
        let c = Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_millis(500))
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let (s1, c1) = start_backend("b1").await;
        let (s2, c2) = start_backend("b2").await;
        let (s3, c3) = start_backend("b3").await;
        let specs = [
            ("b1", s1.url(""), 5u32),
            ("b2", s2.url(""), 1),
            ("b3", s3.url(""), 1),
        ];
        let clock = Arc::new(AtomicU64::new(0));
        let px = new_px(
            &c,
            &specs,
            Arc::new(RoundRobin(AtomicUsize::new(0))),
            clock.clone(),
        );
        let proxy_srv = start_proxy(px.clone()).await;
        Lab {
            c,
            s1,
            s2: Some(s2),
            s3,
            c1,
            c2,
            c3,
            clock,
            px,
            proxy_srv,
        }
    }

    /// Stops the proxy and every backend still running.
    pub(crate) async fn finish(self) {
        let (proxy_srv, s1, s3) = (self.proxy_srv, self.s1, self.s3);
        proxy_srv.stop().await;
        s1.stop().await;
        s3.stop().await;
        if let Some(s2) = self.s2 {
            s2.stop().await;
        }
    }
}
