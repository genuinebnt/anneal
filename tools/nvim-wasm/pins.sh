# Every third-party source the Neovim WebAssembly build uses, pinned by commit or checksum. Changing one changes the
# CI cache key (the hash of tools/nvim-wasm), so the next CI run rebuilds.

# MuNeNICK/nvim-wasm (MIT): the WASI build wrapper, shims and libuv stub this build patches.
NVIM_WASM_REPO=https://github.com/MuNeNICK/nvim-wasm
NVIM_WASM_COMMIT=19e393b62e280a9abfa24f51ed6a21359408cb1a
# Neovim itself: the commit nvim-wasm's patches are made for (0.12.0-dev, 2025-12-09). Its bundled dependencies
# (libuv, luv, lpeg, utf8proc, tree-sitter and the parsers) come with SHA-256 sums in cmake.deps/deps.txt.
NEOVIM_REPO=https://github.com/neovim/neovim
NEOVIM_COMMIT=c40cb2a4cf324812d46479480f6065e2c28bcb80

# The archives nvim-wasm's Makefile downloads, fetched here first and checked.
WASI_SDK_URL_BASE=https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-29
WASI_SDK_SHA256_x86_64=87d1d1a2879d139cdc624b968efad3d4a97b8078cdff95e63ac88ecafd1a0171
WASI_SDK_SHA256_arm64=052ad773397dc9e5aa99fb4cfef694175e6b1e81bb2ad1d3c8e7b3fc81441b7c
CMAKE_URL_BASE=https://github.com/Kitware/CMake/releases/download/v3.29.6
CMAKE_SHA256_x86_64=28fef61e64840b784da6db35218fd3ae179ff8bf0be1c8a9d075d6185a0e4fdc
CMAKE_SHA256_aarch64=4d6b0a551db9da7a034a09372f716cf2094413d7fd8a787051854154b0b3b343
LIBUV_URL=https://github.com/libuv/libuv/archive/v1.51.0.tar.gz
LIBUV_SHA256=27e55cf7083913bfb6826ca78cde9de7647cded648d35f24163f2d31bb9f51cd
LUV_URL=https://github.com/luvit/luv/archive/1.51.0-1.tar.gz
LUV_SHA256=d4a11178ae8e16ba5886799ea91905dd9b0b479c75aebd67866d37373e41526f
LUA_URL=https://www.lua.org/ftp/lua-5.1.5.tar.gz
LUA_SHA256=2640fc56a795f29d28ef15e13c34a47e223960b0240e8cb0a82d9b0738695333
COMPAT53_URL=https://github.com/lunarmodules/lua-compat-5.3/archive/v0.13.tar.gz
COMPAT53_SHA256=f5dc30e7b1fda856ee4d392be457642c1f0c259264a9b9bfbcb680302ce88fc2
