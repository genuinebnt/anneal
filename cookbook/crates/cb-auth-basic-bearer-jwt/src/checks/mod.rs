//! The checks: the JWT rules on their own, then seven sections against the real server. `cargo test` runs each one
//! as a test (`tests/checks.rs`), and the binary runs them all in order. Each section prints its report or
//! transcripts and panics on the first failed assert.
//!
//! The HTTP sections share one server and build on each other: the access log section checks that no token from the
//! earlier sections leaked into the log. What one section hands to a later one is kept in [`Story`]. So
//! [`run_through`] always starts a fresh server and runs every section up to the one asked for.

use reqwest::Client;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::crypto::{b64u_encode, hex, sha256};
use crate::jwt::{Keyring, Validation};
use crate::routes::router;
use crate::service::{API_KEY, App, OPAQUE, T0, pw_hash};
use crate::transcript::{Exch, REDACT_BODY, Server, client};

// The pure JWT rules first, then the sections over HTTP, in the order the binary runs them.
mod jwt_http; // 5 to 8
mod jwt_rules; // 1
mod schemes; // 2 to 4

use jwt_http::{access_log_has_no_secrets, insufficient_scope, jwt_extractor, refresh_token_flow};
pub use jwt_rules::jwt_unit_tests;
use schemes::{api_keys, http_basic, opaque_bearer_tokens};

/// How many sections there are: the JWT rules, then seven over HTTP.
pub const SECTIONS: usize = 8;

/// The server, the client, the service's state and its clock, and the two JWTs that later sections reuse: ann's read
/// token from section 5 and root's admin token from section 6.
pub(crate) struct Story {
    srv: Server,
    c: Client,
    app: Arc<App>,
    clock: Arc<AtomicU64>,
    good: String,
    admin: String,
}

/// Runs HTTP section `n` (2 to [`SECTIONS`]).
pub(crate) async fn section(st: &mut Story, n: usize) {
    match n {
        2 => http_basic(st).await,
        3 => api_keys(st).await,
        4 => opaque_bearer_tokens(st).await,
        5 => jwt_extractor(st).await,
        6 => insufficient_scope(st).await,
        7 => refresh_token_flow(st).await,
        8 => access_log_has_no_secrets(st).await,
        _ => panic!("there is no HTTP section {n}"),
    }
}

/// Runs sections 1 to `last` in order. The HTTP sections get a fresh server, stopped again at the end, and their
/// transcripts redact tokens in bodies.
pub async fn run_through(last: usize) {
    if last >= 1 {
        jwt_unit_tests();
    }
    if last >= 2 {
        REDACT_BODY.store(true, Ordering::Relaxed);
        let mut st = Story::start().await;
        for n in 2..=last {
            section(&mut st, n).await;
        }
        st.finish().await;
    }
}

fn forge(header: Value, payload: &Value, sig: &str) -> String {
    format!(
        "{}.{}.{sig}",
        b64u_encode(header.to_string().as_bytes()),
        b64u_encode(payload.to_string().as_bytes())
    )
}
/// The `WWW-Authenticate` challenge of a response.
fn www(e: &Exch) -> String {
    e.h("www-authenticate")
}

impl Story {
    /// Starts the service on a fresh server: two users, one API key, one opaque token, and keys k1 and k2 (k2 signs).
    pub(crate) async fn start() -> Story {
        let clock = Arc::new(AtomicU64::new(T0));
        let mut ring = Keyring {
            keys: HashMap::new(),
            current: "k2".into(),
        };
        ring.keys
            .insert("k1".into(), b"first-signing-key-32-bytes-long!".to_vec());
        ring.keys
            .insert("k2".into(), b"second-signing-key-32-bytes-lng".to_vec());
        let app = Arc::new(App {
            now: clock.clone(),
            ring: Mutex::new(ring),
            val: Validation {
                iss: "https://auth.cookbook.test".into(),
                aud: "cookbook-api".into(),
                leeway: 30,
            },
            users: HashMap::from([
                ("ann", ("s1", pw_hash("s1", "s3cret"))),
                ("root", ("s2", pw_hash("s2", "r00t"))),
            ]),
            api_keys: HashMap::from([(
                hex(&sha256(API_KEY.as_bytes())),
                ("billing-service", vec!["read"]),
            )]),
            opaque: HashMap::from([(hex(&sha256(OPAQUE.as_bytes())), "ann")]),
            refresh: Mutex::new(HashMap::new()),
            revoked_families: Mutex::new(vec![]),
            log: Mutex::new(vec![]),
        });
        let srv = Server::start(router(app.clone())).await;
        let c = client();
        Story {
            srv,
            c,
            app,
            clock,
            good: String::new(),
            admin: String::new(),
        }
    }

    /// Drops the client and shuts the server down.
    pub(crate) async fn finish(self) {
        drop(self.c);
        self.srv.shutdown().await;
    }
}
