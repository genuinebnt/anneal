//! The world the eight sections share: a receiver with a gated worker, the axum server, a client that never follows
//! redirects, a virtual clock and the main sender. Sections run in order and build on each other: section 6 counts
//! the delays of section 5, and the last check counts every event processed so far.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::response::Redirect;
use axum::routing::post;
use reqwest::{Client, redirect};
use serde_json::json;
use tokio::sync::{Semaphore, mpsc};

use crate::receiver::{Rx, hook, hook_naive};
use crate::sender::Sender;
use crate::transcript::Srv;

/// The virtual clock's start: every check signs at or after this time.
pub(crate) const T0: u64 = 1_700_000_000;

pub(crate) async fn wait_for(f: impl Fn() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("condition not reached in time");
}

pub fn check_backoff(c: &Client) {
    let mut s = Sender::new(c, String::new(), &[], Arc::new(AtomicU64::new(T0)));
    for attempt in 1..=200 {
        let delay = s.backoff(attempt);
        let low = if attempt >= 8 { s.cap / 2 } else { 15 };
        assert!((low..=s.cap).contains(&delay), "attempt {attempt}: {delay}");
    }
}

pub(crate) fn event(id: &str, amount: u32) -> String {
    json!({"id": id, "type": "invoice.paid", "amount": amount}).to_string()
}

/// Everything the sections share.
pub struct World {
    pub(crate) clock: Arc<AtomicU64>,
    pub(crate) rx: Arc<Rx>,
    pub(crate) processed: Arc<Mutex<Vec<String>>>,
    pub(crate) gate: Arc<Semaphore>,
    pub(crate) srv: Srv,
    pub(crate) c: Client,
    pub(crate) url: String,
    pub(crate) tx: Sender,
}

impl World {
    /// Start the receiver, its worker (blocked until section 1 opens the gate) and the server.
    pub async fn start() -> World {
        let clock = Arc::new(AtomicU64::new(T0));
        let (qtx, mut qrx) = mpsc::unbounded_channel::<String>();
        let rx = Arc::new(Rx::new("whsec_old_7f3a", clock.clone(), qtx));
        // asynchronous processing: the worker is gated so we can PROVE the HTTP ack does not wait for it
        let processed = Arc::new(Mutex::new(Vec::<String>::new()));
        let gate = Arc::new(Semaphore::new(0));
        {
            let (p, g) = (processed.clone(), gate.clone());
            tokio::spawn(async move {
                while let Some(id) = qrx.recv().await {
                    g.acquire().await.unwrap().forget(); // pretend this is slow work (DB writes, emails...)
                    p.lock().unwrap().push(id);
                }
            });
        }
        let srv = Srv::start(
            Router::new()
                .route("/webhook", post(hook))
                .route("/webhook-naive", post(hook_naive))
                .route("/moved", post(|| async { Redirect::temporary("/webhook") }))
                .with_state(rx.clone()),
        )
        .await;
        let c = Client::builder()
            .no_proxy()
            .redirect(redirect::Policy::none()) // a signed body goes only to the address you chose
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let url = srv.url("/webhook");
        let tx = Sender::new(&c, url.clone(), &["whsec_old_7f3a"], clock.clone());
        World {
            clock,
            rx,
            processed,
            gate,
            srv,
            c,
            url,
            tx,
        }
    }

    /// The client, for [`check_backoff`].
    pub fn client(&self) -> &Client {
        &self.c
    }
}

/// A delivery to a redirect is a permanent failure: a signed body goes only to the address you chose.
pub async fn redirects_are_not_followed(w: &World) {
    let World { c, srv, clock, .. } = w;
    let mut moved = Sender::new(c, srv.url("/moved"), &["whsec_old_7f3a"], clock.clone());
    moved.deliver("evt_000", &event("evt_000", 0)).await;
    assert_eq!(
        moved.dlq[0].reason, "HTTP 307",
        "redirects are not followed"
    );
}
