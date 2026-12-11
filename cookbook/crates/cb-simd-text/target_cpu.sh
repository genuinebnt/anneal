#!/bin/sh
# Build the demo under four -C target-cpu settings, each into its own target directory, and print the last table of each.
# Run from the cookbook/ folder:  sh crates/cb-simd-text/target_cpu.sh
set -e
for cpu in x86-64 x86-64-v2 x86-64-v3 native; do
    echo "---- target-cpu=$cpu"
    RUSTFLAGS="-C target-cpu=$cpu" CARGO_TARGET_DIR="target/tc-$cpu" cargo run -q --release -p cb-simd-text -- target
done
