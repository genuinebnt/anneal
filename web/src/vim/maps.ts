// The workspace editor's own Vim mappings (the CodeMirror Vim engine there; drills run real Neovim).
import { Vim } from "@replit/codemirror-vim";

const ANY = undefined as unknown as string;
let workspace = false;

/** The workspace editor's mappings: `jk` and `kj` leave Insert mode; Space w saves. */
export function workspaceMaps() {
    if (workspace) return;
    Vim.map("jk", "<Esc>", "insert");
    Vim.map("kj", "<Esc>", "insert");
    // Space alone moves right by default, so that goes first
    Vim.unmap("<Space>", ANY);
    Vim.map("<Space>w", ":w<CR>", "normal");
    workspace = true;
}
