//! Every section of the demo, one test each, each on its own server. The backend counts calls per request, so the
//! sections do not depend on each other.

use jsonrpc_graphql_dataloader::checks::{self, World};

macro_rules! section {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
            async fn $name() {
                let w = World::start().await;
                checks::$name(&w).await;
                w.stop().await;
            }
        )*
    };
}

section!(json_rpc, graphql_queries, n_plus_one, rest_vs_graphql);
