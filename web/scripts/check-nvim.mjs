// The web build serves Neovim for the Vim drills from public/nvim (tools/nvim-wasm/build.sh, or CI's artifact). A
// build without it would ship drills that cannot start, so it stops here instead.
import { existsSync } from "node:fs";

const need = ["nvim.wasm", "nvim.wasm.br", "nvim-runtime.tar", "nvim-runtime.tar.br", "manifest.json"];
const missing = need.filter((f) => !existsSync(new URL(`../public/nvim/${f}`, import.meta.url)));
if (missing.length) {
    console.error(`web/public/nvim is missing ${missing.join(", ")}: run tools/nvim-wasm/build.sh (or download CI's nvim-wasm artifact) first.`);
    process.exit(1);
}
