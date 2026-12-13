# The image tools/nvim-wasm/build.sh compiles Neovim to WebAssembly in: a pinned Ubuntu with pinned versions of the
# host compilers and the Lua interpreters nvim-wasm's scripts and Neovim's code generation need (Ubuntu drops a
# version from its index once a newer one ships: the build then fails here, and the pins are bumped on purpose).
# Everything else is fetched and checked by build-inside.sh.
FROM ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends \
        brotli=1.1.0-2ubuntu0.1 build-essential=12.10ubuntu1 ca-certificates=20261130ubuntu0.24.04.1 \
        curl=8.5.0-2ubuntu10.16 git=1:2.43.0-1ubuntu7.5 gettext=0.21-14ubuntu2 \
        luajit=2.1.0+git20231223.c525bcb+dfsg-1ubuntu0.1 lua5.1=5.1.5-9build2 pkg-config=1.8.1-2build1 \
        python3=3.12.3-0ubuntu2.1 unzip=6.0-28ubuntu4.1 \
    && rm -rf /var/lib/apt/lists/*
