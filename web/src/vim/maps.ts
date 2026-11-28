// The editor's own Vim mappings, and stock Neovim for the drills. Mappings are global to the Vim engine, so a drill sets
// Neovim's while it is open and puts the editor's back after.
import { Vim } from "@replit/codemirror-vim";

const ANY = undefined as unknown as string;
let workspace = false;
let drills = 0;
let restore = false;

function addWorkspace() {
    Vim.map("jk", "<Esc>", "insert");
    Vim.map("kj", "<Esc>", "insert");
    // Space alone moves right by default, so that goes first
    Vim.unmap("<Space>", ANY);
    Vim.map("<Space>w", ":w<CR>", "normal");
}

function removeWorkspace() {
    Vim.unmap("jk", "insert");
    Vim.unmap("kj", "insert");
    Vim.unmap("<Space>w", "normal");
    Vim.map("<Space>", "l", ANY);
}

/** The workspace editor's mappings: `jk` and `kj` leave Insert mode; Space w saves. Waits while a drill is open. */
export function workspaceMaps() {
    if (workspace) return;
    if (drills > 0) {
        restore = true;
        return;
    }
    addWorkspace();
    workspace = true;
}

/** Neovim's defaults for a drill (its `Y` is `y$`), with the workspace mappings off. Call the function it returns when the
 *  drill closes. */
export function drillMaps(): () => void {
    if (drills++ === 0) {
        if (workspace) {
            removeWorkspace();
            workspace = false;
            restore = true;
        }
        Vim.map("Y", "y$", "normal");
    }
    let open = true;
    return () => {
        if (!open) return;
        open = false;
        if (--drills > 0) return;
        Vim.unmap("Y", "normal");
        if (restore) {
            restore = false;
            addWorkspace();
            workspace = true;
        }
    };
}
