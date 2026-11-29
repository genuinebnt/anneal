//! What the sections share: the data, the server and the client, and a helper that posts one GraphQL query (with the
//! DataLoader on or off) and prints its transcript.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use serde_json::{Value, json};

use crate::data::{Data, make_data};
use crate::server::app;
use crate::transcript::{Srv, call};

/// The data, the server and the client.
pub struct World {
    pub(crate) data: Arc<Data>,
    pub(crate) srv: Srv,
    pub(crate) c: Client,
}

impl World {
    pub async fn start() -> World {
        let data = Arc::new(make_data());
        let srv = Srv::start(app(data.clone())).await;
        let c = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        World { data, srv, c }
    }

    pub async fn stop(self) {
        self.srv.stop().await;
    }
}
pub(crate) async fn gql(
    c: &Client,
    srv: &Srv,
    q: &str,
    vars: Value,
    loader: bool,
    note: &str,
) -> Value {
    let mut rb = c
        .post(srv.url("/graphql"))
        .json(&json!({"query": q, "variables": vars}));
    if !loader {
        rb = rb.header("x-dataloader", "off");
    }
    call(c, rb, note).await.json()
}
