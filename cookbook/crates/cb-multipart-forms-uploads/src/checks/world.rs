//! What the sections share: the server, the folder it stores uploads in, and the client. Each world has a folder of
//! its own, so tests can run side by side.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use reqwest::Client;

use crate::server::app;
use crate::transcript::Srv;

/// The server, its upload folder and the client.
pub struct World {
    pub(crate) dir: PathBuf,
    srv: Srv,
    pub(crate) c: Client,
}

impl World {
    pub async fn start() -> World {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cookbook-uploads-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let srv = Srv::start(app(&dir)).await;
        let c = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        World { dir, srv, c }
    }

    pub(crate) fn url(&self, p: &str) -> String {
        self.srv.url(p)
    }

    /// The names in the upload folder, sorted.
    pub(crate) fn files_in_dir(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    }

    /// Stop the server and remove the upload folder.
    pub async fn stop(self) {
        self.srv.stop().await;
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}
