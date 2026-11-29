//! The checks: the thirteen numbered sections the demo prints. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and the binary runs them all in order. Each section prints its transcripts and panics on the
//! first failed assert.
//!
//! The sections share one server and build on each other: section 2 expects the item that section 1 inserted, and
//! later sections expect the items earlier ones changed. So [`run_through`] always starts a fresh server and runs every
//! section up to the one asked for.

use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

use crate::app;
use crate::transcript::{Resp, Srv};

// One module per group of sections; the number is the order the binary runs them in.
mod hostile; // 13
mod lifecycle; // 7 to 12
mod pagination; // 1 to 3
mod updates; // 4 to 6

use hostile::hostile_input;
use lifecycle::{
    accepted_and_status_resource, bulk_with_per_item_results, delete_is_idempotent, hateoas_links,
    post_and_idempotency_keys, versioning_url_vs_header,
};
use pagination::{cursor_pagination, offset_pagination_under_writes, whitelisted_filter_and_sort};
use updates::{etags_and_put, json_patch_requests, merge_patch_requests};

/// How many sections there are.
pub const SECTIONS: usize = 13;

/// The API on a loopback port, and the client every section talks to it with.
pub(crate) struct Demo {
    srv: Srv,
    c: Client,
}

impl Demo {
    /// Starts the API (seeded with items 1 to 10) on `127.0.0.1:0`.
    pub(crate) async fn start() -> Demo {
        let srv = Srv::start(app()).await;
        let c = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        Demo { srv, c }
    }

    /// Shuts the server down gracefully.
    pub(crate) async fn stop(self) {
        self.srv.stop().await;
    }
}

/// Runs section `n` (1 to [`SECTIONS`]) on `d`.
pub(crate) async fn section(d: &Demo, n: usize) {
    match n {
        1 => offset_pagination_under_writes(d).await,
        2 => cursor_pagination(d).await,
        3 => whitelisted_filter_and_sort(d).await,
        4 => etags_and_put(d).await,
        5 => merge_patch_requests(d).await,
        6 => json_patch_requests(d).await,
        7 => post_and_idempotency_keys(d).await,
        8 => delete_is_idempotent(d).await,
        9 => accepted_and_status_resource(d).await,
        10 => bulk_with_per_item_results(d).await,
        11 => versioning_url_vs_header(d).await,
        12 => hateoas_links(d).await,
        13 => hostile_input(d).await,
        _ => panic!("there is no section {n}"),
    }
}

/// Starts a fresh server, runs sections 1 to `last` in order, and stops the server.
pub async fn run_through(last: usize) {
    let d = Demo::start().await;
    for n in 1..=last {
        section(&d, n).await;
    }
    d.stop().await;
}

pub(crate) fn ids(r: &Resp) -> Vec<u64> {
    r.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_u64().unwrap())
        .collect()
}
pub(crate) fn next_link(r: &Resp) -> Option<String> {
    r.h("link")
        .split(',')
        .find(|p| p.contains("rel=\"next\""))
        .map(|p| {
            p.split('<')
                .nth(1)
                .unwrap()
                .split('>')
                .next()
                .unwrap()
                .to_string()
        })
}
pub(crate) fn new_item(name: &str) -> Value {
    json!({"name": name, "price": 5, "category": "tools", "tags": []})
}
