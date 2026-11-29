//! The checks: the RFC 7636 test vector, then nine numbered sections the demo prints. `cargo test` runs each one as a
//! test (`tests/checks.rs`), and the binary runs them all in order. Each section prints its transcripts and panics on
//! the first failed assert.
//!
//! The sections share three servers and build on each other: section 3 refreshes the tokens section 1 got, and section
//! 6 replays the code section 5 stole. What one section hands to a later one is kept in [`Story`]. So [`run_through`]
//! always starts fresh servers and runs every section up to the one asked for.

use axum::{
    Router,
    routing::{get, post},
};
use reqwest::Client;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

use crate::auth_server::{
    As, AsState, ClientCfg, authorize, consent_page, consent_submit, introspect, token,
};
use crate::client_app::{Ca, ca_callback, ca_notes_get, ca_notes_post, ca_start};
use crate::protocol::{CLIENT_ID, pkce_challenge};
use crate::resource_server::{Rs, notes_get, notes_post};
use crate::transcript::Srv;
use browser::Env;

// The browser and the flows it drives, then one module per group of sections, in the order the binary runs them.
mod attacks; // 5 to 9
mod browser; // follows redirects hop by hop; whole logins
mod login; // 1 to 4

use attacks::{
    code_interception, code_replay, other_protocol_checks, redirect_uri_tampering, state_mismatch,
};
use login::{
    happy_path, refresh_token_reuse_revokes_the_family, refresh_token_rotation,
    scopes_at_the_resource_server,
};

/// How many numbered sections there are.
pub const SECTIONS: usize = 9;

/// The three servers, and what one section hands to a later one: the session cookies of the two logins, the first
/// pair of tokens, and the verifier, code and access token of the intercepted flow.
pub(crate) struct Story {
    env: Env,
    cookie: String,
    ck2: String,
    at1: String,
    rt1: String,
    verifier: String,
    stolen: String,
    victim_at: String,
}

/// Runs section `n` (1 to [`SECTIONS`]).
pub(crate) async fn section(st: &mut Story, n: usize) {
    match n {
        1 => happy_path(st).await,
        2 => scopes_at_the_resource_server(st).await,
        3 => refresh_token_rotation(st).await,
        4 => refresh_token_reuse_revokes_the_family(st).await,
        5 => code_interception(st).await,
        6 => code_replay(st).await,
        7 => redirect_uri_tampering(st).await,
        8 => state_mismatch(st).await,
        9 => other_protocol_checks(st).await,
        _ => panic!("there is no section {n}"),
    }
}

/// Checks the test vector, starts fresh servers, runs sections 1 to `last` in order, and stops the servers.
pub async fn run_through(last: usize) {
    pkce_test_vector();
    let mut st = Story::start().await;
    for n in 1..=last {
        section(&mut st, n).await;
    }
    st.finish().await;
}

/// The RFC 7636 appendix B test vector for the S256 challenge.
pub fn pkce_test_vector() {
    // RFC 7636 appendix B test vector
    assert_eq!(
        pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

impl Story {
    /// Starts the three servers, registers the client, and starts the story with nothing carried yet.
    pub(crate) async fn start() -> Story {
        let clock = Arc::new(AtomicU64::new(1_000));
        let c = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let asv = Arc::new(As {
            clock: clock.clone(),
            st: Mutex::new(AsState {
                rng: 0x2545F4914F6CDD1D,
                ..Default::default()
            }),
        });
        let as_s = Srv::start_named(
            "as.test",
            Router::new()
                .route("/authorize", get(authorize))
                .route("/consent", get(consent_page).post(consent_submit))
                .route("/token", post(token))
                .route("/introspect", post(introspect))
                .with_state(asv.clone()),
        )
        .await;
        let rs = Arc::new(Rs {
            c: c.clone(),
            as_url: as_s.url(""),
            notes: Mutex::new(vec!["buy milk".into()]),
            introspections: AtomicU64::new(0),
        });
        let rs_s = Srv::start_named(
            "rs.test",
            Router::new()
                .route("/api/notes", get(notes_get).post(notes_post))
                .with_state(rs.clone()),
        )
        .await;
        let ca = Arc::new(Ca {
            c: c.clone(),
            as_url: as_s.url(""),
            rs_url: rs_s.url(""),
            me: RwLock::new(String::new()),
            sessions: Mutex::new(HashMap::new()),
            rng: Mutex::new(0x1234_5678_9ABC_DEF1),
            n: AtomicU64::new(0),
        });
        let ca_s = Srv::start_named(
            "app.test",
            Router::new()
                .route("/start", get(ca_start))
                .route("/callback", get(ca_callback))
                .route("/notes", get(ca_notes_get).post(ca_notes_post))
                .with_state(ca.clone()),
        )
        .await;
        *ca.me.write().unwrap() = ca_s.url("");
        let cb = ca_s.url("/callback");
        let cb2 = ca_s.url("/callback-alt");
        asv.st.lock().unwrap().clients.insert(
            CLIENT_ID.into(),
            ClientCfg {
                redirect_uris: vec![cb.clone(), cb2.clone()],
                scopes: vec!["notes:read".into(), "notes:write".into()],
            },
        );
        let env = Env {
            c,
            as_s,
            rs_s,
            ca_s,
            rs,
            ca,
            clock,
        };
        Story {
            env,
            cookie: String::new(),
            ck2: String::new(),
            at1: String::new(),
            rt1: String::new(),
            verifier: String::new(),
            stolen: String::new(),
            victim_at: String::new(),
        }
    }

    /// Prints how often the resource server asked for introspection, and stops the servers.
    pub(crate) async fn finish(self) {
        let env = self.env;
        println!(
            "\nintrospection calls made by the resource server: {}",
            env.rs.introspections.load(SeqCst)
        );
        env.ca_s.stop().await;
        env.rs_s.stop().await;
        env.as_s.stop().await;
    }
}
