# The image tools/nvim-wasm/build.sh compiles Neovim to WebAssembly in: a pinned Ubuntu with the host compilers and
# the Lua interpreters nvim-wasm's scripts and Neovim's code generation need. Everything else is fetched and checked
# by build-inside.sh.
FROM ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends build-essential ca-certificates curl git gettext luajit lua5.1 pkg-config python3 unzip \
    && rm -rf /var/lib/apt/lists/*
