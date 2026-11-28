// The page tools/vim/verify_engine.mjs drives: the drill editor on the page's Neovim, loaded with a rep and typed into
// by a real (headless) browser, then asked what Neovim ended with.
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
            done: () => boolean;
        };
    }
}

const host = neovim();
(window as unknown as { __host: unknown }).__host = host;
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

window.vimCheck = {
    ready: () => host.ready.then(() => host.boot),
    async load(rep) {
        drill ??= createDrill(document.getElementById("host")!, { relative: true, blockArrows: false, blockMouse: false, habits: "strict", freezeOnDone: false }) as NeovimEngine;
        drill.load(rep);
        await until(() => drill!.settled(), 10_000);
    },
    settle: (ms) => until(() => drill!.settled(), ms),
    report: (wantFiles) => host.lua("return Drill.report(...)", wantFiles),
    done: () => drill!.reached(),
};
