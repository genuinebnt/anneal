//! The demo: four sections over a loopback server, each printing its wire transcript: JSON-RPC, GraphQL, the N+1
//! problem and its fix, and REST for comparison.   Run: cargo run --release -p cb-jsonrpc-graphql-dataloader

use jsonrpc_graphql_dataloader::checks::{self, World};

#[tokio::main]
async fn main() {
    let w = World::start().await;
    checks::json_rpc(&w).await;
    checks::graphql_queries(&w).await;
    checks::n_plus_one(&w).await;
    checks::rest_vs_graphql(&w).await;
    w.stop().await;
    println!("\nOK: all JSON-RPC / GraphQL / DataLoader assertions passed");
}
