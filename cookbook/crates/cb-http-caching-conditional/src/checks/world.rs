//! What the sections share: the server, its state (hit counters per route, the stored notes) and a client that does
//! not decode gzip, so the transcripts show the wire.

use std::sync::Arc;

use reqwest::Client;

use crate::server::{S, app};
use crate::transcript::{Server, plain_client};

/// The server, its state and the client.
pub struct World {
    pub(crate) state: Arc<S>,
    pub(crate) srv: Server,
    pub(crate) c: Client,
}

impl World {
    pub async fn start() -> World {
        let state = Arc::new(S::default());
        let srv = Server::start(app(state.clone())).await;
        let c = plain_client();
        World { state, srv, c }
    }

    /// Close the client's connections, then stop the server (graceful shutdown waits for them).
    pub async fn shutdown(self) {
        drop(self.c);
        self.srv.shutdown().await;
    }
}
