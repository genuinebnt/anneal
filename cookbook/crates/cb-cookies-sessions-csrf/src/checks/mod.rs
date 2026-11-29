//! The checks: two pure sections (the jar rules, sessions and signing), then five flows through a real server. `cargo
//! test` runs each one as a test (`tests/checks.rs`), and the binary runs them all in order. Each section prints its
//! report or transcripts and panics on the first failed assert.
//!
//! The flows share one server and one browser and build on each other: section 4 (flow 2) checks that login replaced
//! the anonymous session of section 3 (flow 1). What one flow hands to a later one is kept in [`Story`]. So
//! [`run_through`] always starts a fresh server and runs every section up to the one asked for.

use axum::http::header;
use reqwest::{Client, RequestBuilder};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::AtomicU64},
};

use crate::app::{App, router};
use crate::jar::{Ctx, Jar};
use crate::sessions::Sessions;
use crate::transcript::{Exch, Server, client, try_send_req};

// The pure sections first, then the flows through the server, in the order the binary runs them.
mod flows; // 3 to 7
mod pure; // 1 and 2

use flows::{
    csrf_protected_request, first_visit, idle_and_absolute_timeouts, login_rotates_the_session,
    logout,
};
pub use pure::{jar_rules_demo, session_and_signing_demo};

/// How many sections there are: two pure ones, then five flows.
pub const SECTIONS: usize = 7;

/// The server, the browser with its jar, the clock both share, and the anonymous session id of flow 1, which flow 2
/// checks login replaced.
pub(crate) struct Story {
    srv: Server,
    b: Browser,
    clock: Arc<AtomicU64>,
    anon: String,
}

/// Runs flow section `n` (3 to [`SECTIONS`]).
pub(crate) async fn flow(st: &mut Story, n: usize) {
    match n {
        3 => first_visit(st).await,
        4 => login_rotates_the_session(st).await,
        5 => csrf_protected_request(st).await,
        6 => idle_and_absolute_timeouts(st).await,
        7 => logout(st).await,
        _ => panic!("there is no flow section {n}"),
    }
}

/// Runs sections 1 to `last` in order. The flows get a fresh server, stopped again at the end.
pub async fn run_through(last: usize) {
    if last >= 1 {
        jar_rules_demo();
    }
    if last >= 2 {
        session_and_signing_demo();
    }
    if last >= 3 {
        let mut st = Story::start().await;
        for n in 3..=last {
            flow(&mut st, n).await;
        }
        st.finish().await;
    }
}

struct Browser {
    c: Client,
    jar: Jar,
    srv_url: String,
}

impl Browser {
    /// Attach cookies from the jar, send, then feed every Set-Cookie back into the jar.
    async fn call(&mut self, rb: RequestBuilder, ctx: Ctx) -> Exch {
        let mut req = rb.build().unwrap();
        let path = req.url().path().to_string();
        if let Some(h) = self.jar.header("127.0.0.1", &path, false, ctx) {
            req.headers_mut().insert(header::COOKIE, h.parse().unwrap());
        }
        let ex = try_send_req(&self.c, req).await.unwrap();
        for sc in ex.headers.get_all(header::SET_COOKIE) {
            let r = self
                .jar
                .store("127.0.0.1", &path, false, sc.to_str().unwrap());
            println!("  jar: {}", r.unwrap_or_else(|e| e));
        }
        ex
    }
    fn url(&self, p: &str) -> String {
        format!("{}{p}", self.srv_url)
    }
}
/// Logs in as ann with the given password.
fn login_form(b: &Browser, pw: &str) -> RequestBuilder {
    b.c.post(b.url("/login"))
        .form(&[("user", "ann"), ("pw", pw)])
}

impl Story {
    /// Starts the app on a fresh server, with a browser whose jar shares the app's clock.
    pub(crate) async fn start() -> Story {
        let clock = Arc::new(AtomicU64::new(1_000_000));
        let app = Arc::new(App {
            secret: b"cookbook-demo-secret-key-32bytes!".to_vec(),
            sessions: Mutex::new(Sessions {
                map: HashMap::new(),
                idle: 1800,
                absolute: 3600,
            }),
            now: clock.clone(),
        });
        let srv = Server::start(router(app.clone())).await;
        let b = Browser {
            c: client(),
            jar: Jar::new(clock.clone()),
            srv_url: srv.url(""),
        };
        Story {
            srv,
            b,
            clock,
            anon: String::new(),
        }
    }

    /// Drops the browser and shuts the server down.
    pub(crate) async fn finish(self) {
        drop(self.b);
        self.srv.shutdown().await;
    }
}
