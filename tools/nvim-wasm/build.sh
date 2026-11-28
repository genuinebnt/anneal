#!/bin/bash
# Builds Neovim as WebAssembly for the Vim tutor's drills (web/src/vim/neovim): nvim.wasm and nvim-runtime.tar.gz,
# written to web/public/nvim/ for the web build to serve. Runs in Docker; takes about half an hour the first time
# and a few minutes when the scratch folder (NVIM_WASM_WORK, default tools/nvim-wasm/.work) is kept.
#
#     tools/nvim-wasm/build.sh
#     NVIM_WASM_OUT=/tmp/out tools/nvim-wasm/build.sh
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
OUT=${NVIM_WASM_OUT:-$ROOT/web/public/nvim}
WORK=${NVIM_WASM_WORK:-$HERE/.work}
mkdir -p "$OUT" "$WORK"
docker build -q -t anneal-nvim-wasm "$HERE" > /dev/null
docker run --rm -e JOBS -v "$HERE":/anneal:ro -v "$WORK":/work -v "$OUT":/out anneal-nvim-wasm bash /anneal/build-inside.sh
