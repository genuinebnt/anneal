// The page tools/vim/verify_engine.mjs drives: the drill editor (a fresh Neovim a rep), loaded with a rep and typed
// into by a real (headless) browser, then asked what Neovim ended with.
import { createDrill, type RepSpec } from "../engine.ts";
import { neovim, type Boot } from "./host.ts";
import type { NeovimEngine } from "./engine.ts";

declare global {
    interface Window {
        vimCheck: {
            ready: () => Promise<Boot | null>;
            load: (rep: RepSpec) => Promise<void>;
            settle: (ms: number) => Promise<boolean>;
            report: (wantFiles: string[]) => Promise<Record<string, unknown>>;
            lua: (code: string) => Promise<unknown>;
            done: () => boolean;
            started: () => number;
        };
    }
}

const pool = neovim();
let drill: NeovimEngine | null = null;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function until(ok: () => boolean, ms: number): Promise<boolean> {
    const end = performance.now() + ms;
    while (!ok()) {
        if (performance.now() > end) return false;
        await wait(2);
    }
    return true;
}

const live = () => {
    const h = drill?.neovim();
    if (!h) throw new Error("no Neovim");
    return h;
};

window.vimCheck = {
    async ready() {
        pool.warm();
        await until(() => pool.boot !== null, 60_000);
        return pool.boot;
    },
    async load(rep) {
        drill ??= createDrill(document.getElementById("host")!, { relative: true, blockArrows: false, blockMouse: false, limitRepeats: false, habits: "strict", freezeOnDone: false }) as NeovimEngine;
        drill.load(rep);
        await until(() => drill!.settled() && !!drill!.neovim(), 20_000);
    },
    settle: (ms) => until(() => drill!.settled(), ms),
    report: (wantFiles) => live().lua("return Drill.report(...)", wantFiles),
    lua: (code) => live().lua(code),
    done: () => drill!.reached(),
    started: () => pool.started,
};
