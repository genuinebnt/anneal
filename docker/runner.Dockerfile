# syntax=docker/dockerfile:1
# Sandbox image for anneal-runner: stable rustc + clippy, plus the vendored crate set that
# problems may depend on (docker/deps). Runs are started with --network none, a read-only root
# filesystem and an unprivileged user, so cargo's home lives on a tmpfs and crates come from
# /opt/anneal-vendor. The network is only used here, at build time, to download that set.
FROM rust:1.98-slim

# Python for the practice tracks: tests run with the system interpreter, nothing is installed with pip.
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 \
    && rm -rf /var/lib/apt/lists/*

RUN rustup component add clippy \
    && rm -rf /usr/local/rustup/downloads /usr/local/rustup/tmp

# Vendor the crate set (docker/deps/Cargo.toml, pinned by its Cargo.lock).
COPY deps /opt/anneal-deps
RUN cd /opt/anneal-deps \
    && CARGO_HOME=/tmp/vendor-home cargo vendor --locked --quiet /opt/anneal-vendor > /dev/null \
    && rm -rf /tmp/vendor-home \
    && chmod -R a+rX /opt/anneal-vendor

# Miri for `[miri]` problems: a pinned nightly (crates/runner/src/miri.rs MIRI_TOOLCHAIN must match) and its sysroot,
# built here because runs have no network. rust-src is only needed to build the sysroot.
ARG MIRI_TOOLCHAIN=nightly-2026-09-07
RUN rustup toolchain install "$MIRI_TOOLCHAIN" --profile minimal --component miri,rust-src \
    && CARGO_HOME=/tmp/miri-home MIRI_SYSROOT=/opt/miri-sysroot cargo "+$MIRI_TOOLCHAIN" miri setup \
    && rustup component remove --toolchain "$MIRI_TOOLCHAIN" rust-src \
    && rm -rf /tmp/miri-home /usr/local/rustup/downloads /usr/local/rustup/tmp \
    && chmod -R a+rX /opt/miri-sysroot

# Check the setup the way the runner uses it: offline, as an unprivileged user without a home, a data race found.
COPY miri-smoke /opt/miri-smoke
RUN --network=none cp -r /opt/miri-smoke /tmp/smoke && chmod -R a+rwX /tmp/smoke \
    && cd /tmp/smoke \
    && setpriv --reuid=65534 --regid=65534 --clear-groups env -u HOME CARGO_HOME=/tmp/smoke/home MIRI_SYSROOT=/opt/miri-sysroot \
       MIRIFLAGS=-Zmiri-many-seeds=0..4 cargo "+$MIRI_TOOLCHAIN" miri test --offline -q --test smoke -- --exact sound \
    && ! setpriv --reuid=65534 --regid=65534 --clear-groups env -u HOME CARGO_HOME=/tmp/smoke/home MIRI_SYSROOT=/opt/miri-sysroot \
       cargo "+$MIRI_TOOLCHAIN" miri test --offline -q --test smoke -- --exact racy 2> /tmp/smoke/err \
    && grep -q "Data race detected" /tmp/smoke/err \
    && rm -rf /tmp/smoke /opt/miri-smoke

ENV CARGO_HOME=/tmp/cargo-home \
    CARGO_TERM_COLOR=always \
    CARGO_INCREMENTAL=0 \
    RUSTC_BOOTSTRAP=1 \
    MIRI_SYSROOT=/opt/miri-sysroot

WORKDIR /work
