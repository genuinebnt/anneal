//! The checks, in the order the demo runs them, over three loopback servers ([`World`]): the API behind the
//! hand-written CORS layer, the same API behind tower-http's, and the hardened server. Each check panics on its first
//! failed assert. `cargo test` runs them (`tests/checks.rs`), each on fresh servers, and the binary runs them in order.

mod browser; // who enforces what: the browser model against real answers, and a write that still ran
mod cors; // simple against preflight, then the two CORS layers compared on 10 scenarios
mod hardening; // security headers, the body limit, timeouts and Retry-After

use std::sync::Arc;

use axum::middleware;
use reqwest::Client;

use crate::app::{App, api, new_app};
use crate::cors::{cfg, cors_mw, tower_cors};
use crate::hardening::hardened;
use crate::transcript::{Server, client};

pub use browser::{browser_vs_server, wildcard_with_credentials};
pub use cors::{compare_layers, simple_vs_preflight};
pub use hardening::hardening;

/// The three servers, the hardened server's app (its clock), the tower server's app (its write count) and a client.
pub struct World {
    tower_app: Arc<App>,
    hand: Server,
    tower: Server,
    app: Arc<App>,
    hard: Server,
    c: Client,
}

impl World {
    pub async fn start() -> World {
        let (hand_app, tower_app) = (new_app(), new_app());
        let hand = Server::start(
            api(hand_app.clone()).layer(middleware::from_fn_with_state(Arc::new(cfg()), cors_mw)),
        )
        .await;
        let tower = Server::start(api(tower_app.clone()).layer(tower_cors())).await;
        let c = client();
        let app = new_app();
        let hard = Server::start(hardened(app.clone())).await;
        World {
            tower_app,
            hand,
            tower,
            app,
            hard,
            c,
        }
    }

    /// Close the client's connections, then stop the servers (graceful shutdown waits for them).
    pub async fn shutdown(self) {
        drop(self.c);
        self.hand.shutdown().await;
        self.tower.shutdown().await;
        self.hard.shutdown().await;
    }
}
