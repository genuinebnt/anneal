// The page tools/vim/verify_cm.mjs drives: one drill editor, loaded with a rep, then typed into by a real (headless) browser.
import { createDrill, type DrillEngine, type RepSpec } from "./engine.ts";

let drill: DrillEngine | null = null;

declare global {
    interface Window {
        vimCheck: { load: (rep: RepSpec) => void; state: () => { text: string; cursor: [number, number]; mode: string; idle: boolean; done: boolean } };
    }
}

window.vimCheck = {
    load(rep) {
        drill ??= createDrill(document.getElementById("host")!, { relative: true, blockArrows: false, blockMouse: false, habits: "strict", freezeOnDone: false });
        drill.load(rep);
    },
    state() {
        return { text: drill!.text(), cursor: drill!.cursor(), mode: drill!.mode(), idle: drill!.idle(), done: drill!.reached() };
    },
};
