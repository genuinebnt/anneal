//! The demo: eight sections over a loopback server, each printing its wire transcript, from urlencoded forms to
//! malformed multipart.   Run: cargo run --release -p cb-multipart-forms-uploads

use multipart_forms_uploads::checks::{self, World};

#[tokio::main]
async fn main() {
    let w = World::start().await;
    checks::urlencoded_forms(&w).await;
    checks::multipart_upload(&w).await;
    checks::chunking_invariant();
    checks::streaming_upload(&w).await;
    checks::size_limit(&w).await;
    checks::hostile_filenames(&w).await;
    checks::sniffing(&w).await;
    checks::malformed_multipart(&w).await;
    w.stop().await;
    println!("\nOK: all form / multipart / upload assertions passed");
}
