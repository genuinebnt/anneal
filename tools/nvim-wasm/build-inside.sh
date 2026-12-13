#!/bin/bash
# Runs in the image from tools/nvim-wasm/Dockerfile (build.sh starts it): fetches the pinned sources, applies
# anneal's patches and builds nvim.wasm and its runtime archive into /out. /anneal is tools/nvim-wasm, read-only;
# /work is a scratch folder that may be kept between builds.
set -euo pipefail
source /anneal/pins.sh
JOBS=${JOBS:-$(nproc)}
cd /work

fetch_git() { # dir repo commit
    if [ ! -d "$1/.git" ]; then
        git init -q "$1"
        git -C "$1" fetch -q --depth 1 "$2" "$3"
        git -C "$1" checkout -q FETCH_HEAD
    fi
    test "$(git -C "$1" rev-parse HEAD)" = "$3"
}
fetch() { # url file sha256
    if [ ! -f "$2" ]; then curl -fsSL "$1" -o "$2.part" && mv "$2.part" "$2"; fi
    echo "$3  $2" | sha256sum -c --quiet -
}

fetch_git nvim-wasm "$NVIM_WASM_REPO" "$NVIM_WASM_COMMIT"
cd nvim-wasm
fetch_git neovim "$NEOVIM_REPO" "$NEOVIM_COMMIT"
if ! grep -q ANNEAL_TS_OBJS Makefile; then patch -s Makefile < /anneal/patches/makefile.patch; fi

case $(uname -m) in
    x86_64) SDK_ARCH=x86_64; CMAKE_ARCH=x86_64; SDK_SHA=$WASI_SDK_SHA256_x86_64; CMAKE_SHA=$CMAKE_SHA256_x86_64 ;;
    aarch64) SDK_ARCH=arm64; CMAKE_ARCH=aarch64; SDK_SHA=$WASI_SDK_SHA256_arm64; CMAKE_SHA=$CMAKE_SHA256_aarch64 ;;
    *) echo "unsupported machine $(uname -m)"; exit 1 ;;
esac
mkdir -p .toolchains
fetch "$WASI_SDK_URL_BASE/wasi-sdk-29.0-$SDK_ARCH-linux.tar.gz" ".toolchains/wasi-sdk-29.0-$SDK_ARCH-linux.tar.gz" "$SDK_SHA"
fetch "$CMAKE_URL_BASE/cmake-3.29.6-linux-$CMAKE_ARCH.tar.gz" ".toolchains/cmake-3.29.6-linux-$CMAKE_ARCH.tar.gz" "$CMAKE_SHA"
fetch "$LIBUV_URL" .toolchains/libuv-1.51.0.tar.gz "$LIBUV_SHA256"
fetch "$LUV_URL" .toolchains/luv-1.51.0-1.tar.gz "$LUV_SHA256"
fetch "$LUA_URL" .toolchains/lua-5.1.5.tar.gz "$LUA_SHA256"
fetch "$COMPAT53_URL" .toolchains/lua-compat-5.3-v0.13.tar.gz "$COMPAT53_SHA256"

CMAKE_ROOT=$PWD/.toolchains/cmake-3.29.6-linux-$CMAKE_ARCH
MK=(CMAKE_BUILD_JOBS="$JOBS" WASM_DEPS_JOBS="$JOBS" WASI_SDK_ARCH="$SDK_ARCH" CMAKE_TAR="cmake-3.29.6-linux-$CMAKE_ARCH.tar.gz" CMAKE_ROOT="$CMAKE_ROOT" ANNEAL_PATCHES=/anneal/patches)
make -s wasm-toolchain wasm-build-tools "${MK[@]}"

# Neovim's code generation runs on the host with PUC Lua 5.1 (the wasm build has no LuaJIT); its bundled host
# dependencies also bring the tree-sitter grammar sources the parsers are built from.
if [ ! -f neovim/.deps/usr/lib/liblua.a ]; then
    "$CMAKE_ROOT/bin/cmake" -S neovim/cmake.deps -B neovim/.deps -DCMAKE_BUILD_TYPE=Release -DUSE_BUNDLED_LUA=ON -DUSE_BUNDLED_LUAJIT=OFF
    "$CMAKE_ROOT/bin/cmake" --build neovim/.deps -j"$JOBS"
fi
export HOST_LUA_PRG=$PWD/neovim/.deps/usr/bin/lua HOST_NLUA0=$PWD/build-host/lib/libnlua0.so
make host-lua "${MK[@]}"
bash /anneal/patches/build_parsers.sh "$PWD"
make wasm-deps "${MK[@]}"
make wasm "${MK[@]}"

# The runtime: Neovim's runtime files without the help text, the generated Vim syntax, and an empty parser/<lang>.so
# per linked parser so Neovim's search for a parser finds one.
rm -rf /work/runtime && mkdir -p /work/runtime
cp -R neovim/runtime /work/runtime/runtime
cp -R build-wasm/runtime/syntax/. /work/runtime/runtime/syntax/
rm -rf /work/runtime/runtime/doc /work/runtime/runtime/tutor
find /work/runtime/runtime -maxdepth 1 -type f ! -name '*.vim' ! -name '*.lua' -delete
mkdir -p /work/runtime/runtime/parser
for lang in c lua markdown markdown_inline query vim vimdoc; do : > "/work/runtime/runtime/parser/$lang.so"; done
mkdir -p /out
cp build-wasm/bin/nvim /out/nvim.wasm
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C /work/runtime -cf /out/nvim-runtime.tar runtime
# compressed once here, served as they are (the API's ServeDir picks .br or .gz by the browser's Accept-Encoding)
for f in /out/nvim.wasm /out/nvim-runtime.tar; do
    brotli -f -q 11 -o "$f.br" "$f"
    gzip -9nkf "$f"
done
cat > /out/manifest.json <<JSON
{
  "neovim": "$NEOVIM_COMMIT",
  "nvim_wasm": "$NVIM_WASM_COMMIT",
  "nvim.wasm": "$(sha256sum /out/nvim.wasm | cut -c1-64)",
  "nvim-runtime.tar": "$(sha256sum /out/nvim-runtime.tar | cut -c1-64)"
}
JSON
rm -f /out/nvim-runtime.tgz
ls -l /out
