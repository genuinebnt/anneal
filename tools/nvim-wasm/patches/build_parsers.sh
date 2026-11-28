#!/bin/bash
# The tree-sitter parsers stock Neovim ships (c, lua, markdown, markdown_inline, query, vim, vimdoc), compiled to
# wasm32-wasi objects with a registry that maps each language to its tree_sitter_<lang> function. They are linked
# into nvim.wasm (WASI has no dlopen); libuv_stub_extra.c's uv_dlopen finds them by the parser file's name, so
# Neovim's own loader is unchanged. Usage: build_parsers.sh <nvim-wasm dir>; the sources come from Neovim's
# bundled dependencies (neovim/.deps, downloaded with their checksums), the objects go to <dir>/build-ts.
set -euo pipefail
ROOT=$1
SDK=$(ls -d "$ROOT"/.toolchains/wasi-sdk-*-linux | head -1)
CC="$SDK/bin/clang --target=wasm32-wasi --sysroot=$SDK/share/wasi-sysroot -fwasm-exceptions"
DEPS="$ROOT/neovim/.deps/build/src"
OUT="$ROOT/build-ts"
# already built by this very script (the grammars are pinned with Neovim, so they cannot have changed)
STAMP=$(sha256sum "$0" | cut -c1-64)
if [ -f "$OUT/registry.o" ] && [ "$(cat "$OUT/stamp" 2>/dev/null)" = "$STAMP" ]; then exit 0; fi
rm -rf "$OUT" && mkdir -p "$OUT"
declare -A SRC=(
    [c]=$DEPS/treesitter_c/src
    [lua]=$DEPS/treesitter_lua/src
    [markdown]=$DEPS/treesitter_markdown/tree-sitter-markdown/src
    [markdown_inline]=$DEPS/treesitter_markdown/tree-sitter-markdown-inline/src
    [query]=$DEPS/treesitter_query/src
    [vim]=$DEPS/treesitter_vim/src
    [vimdoc]=$DEPS/treesitter_vimdoc/src
)
REG="$OUT/registry.c"
{
    echo '#include <stddef.h>'
    echo 'typedef struct { const char* name; void* fn; } anneal_ts_entry;'
} > "$REG"
ENTRIES=""
for lang in $(printf '%s\n' "${!SRC[@]}" | sort); do
    dir=${SRC[$lang]}
    # Vim's grammar is a parse table of tens of megabytes of C that takes clang over ten minutes and 8 GB to optimise; its
    # tables gain nothing from it, so it is compiled as is
    opt=-O1
    [ "$lang" = vim ] && opt=-O0
    for f in parser.c scanner.c; do
        [ -f "$dir/$f" ] || continue
        $CC $opt -I"$dir" -c "$dir/$f" -o "$OUT/${lang}_${f%.c}.o" &
    done
    echo "extern void *tree_sitter_${lang}(void);" >> "$REG"
    ENTRIES+="  {\"$lang\", (void*)tree_sitter_${lang}},\n"
done
wait
printf 'const anneal_ts_entry anneal_ts_registry[] = {\n%b  {NULL, NULL}\n};\n' "$ENTRIES" >> "$REG"
$CC -O1 -c "$REG" -o "$OUT/registry.o"
echo "$STAMP" > "$OUT/stamp"
ls -l "$OUT"
