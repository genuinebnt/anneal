//! The demo: runs the five groups of checks in order (the same ones `cargo test` runs) and prints one line for each.
//!   Run: cargo run --release -p cb-protobuf-grpc-wire-format

use protobuf_grpc_wire_format::checks::{
    compatibility, framing_test, official_vectors, random_and_fuzz, streaming_test,
};

fn main() {
    println!("== 1. official encoding examples ==");
    println!("{}", official_vectors());
    println!("== 2. random messages, merge law, fuzzing ==");
    println!("{}", random_and_fuzz());
    println!("== 3. schema evolution ==");
    println!("{}", compatibility());
    println!("== 4. gRPC framing ==");
    println!("{}", framing_test());
    println!("== 5. streaming and flow control ==");
    println!("{}", streaming_test());
    println!("all protobuf and gRPC checks passed");
}
