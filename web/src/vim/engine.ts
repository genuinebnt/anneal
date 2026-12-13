// The drill editor's interface, and the engine behind it: real Neovim, compiled to WebAssembly (./neovim). A rep
// loads its file, cursor and (for window, buffer and file reps) its files, marks and windows; the editor records
// every key with its time and the mode it was typed in, stops the keys good habits forbid, and says when the rep is
// done: what tools/vim/verify.py checks holds, with Neovim idle in Normal mode.
import type { VimRepChecks, VimRepFixtures } from "../api";
import type { Typed } from "./score.ts";
import { NeovimEngine } from "./neovim/engine.ts";

export type RepSpec = {
    start: string;
    cursor: [number, number];
    expect: string | null;
    target: [number, number] | null;
    /** Files, the alternate file, marks and windows to set up (content/vim/README.md, "Files, marks and windows"). */
    fixtures?: VimRepFixtures | null;
    /** What else must hold at the end: other files, the window layout, the file in the window, scrolling. */
    checks?: VimRepChecks | null;
    /** The result depends on the screen's height: run at the checker's 24 rows. */
    screen?: boolean;
    /** And on its width: run at the checker's 160 columns too. */
    wide?: boolean;
    /** Motions the repeat limit leaves alone, because par itself presses them that often. */
    repeats?: string[];
};

export type DrillOptions = {
    relative: boolean;
    /** Arrow keys, Home, End and paging are slow habits. */
    blockArrows: boolean;
    /** Clicks and a held-down key's repeats are slow habits. */
    blockMouse: boolean;
    /** A fourth press of one motion within a second is a slow habit. */
    limitRepeats: boolean;
    /** What a slow habit does: `strict` stops the key; `coach` lets it through and reports it. */
    habits: "strict" | "coach";
    /** Every key typed (not the stopped ones), as it was typed. */
    onKey?: (k: Typed) => void;
    /** A slow habit: stopped (`strict`), or let through and marked (`coach`, `passed`). */
    onStopped?: (key: string, why: "move" | "repeat" | "mouse" | "limit", passed: boolean) => void;
    /** The rep is done. */
    onDone?: () => void;
    /** Anything changed: mode, text, cursor, pending keys. */
    onChange?: () => void;
    /** Keys after the rep is done are ignored (true unless a checker wants the end state of a whole key sequence). */
    freezeOnDone?: boolean;
    /** Neovim stopped mid-rep (`:q`, `ZZ`, a crash): the page starts the rep again (without it, the editor does). */
    onLost?: () => void;
};

/** What the drill pages need from an editor that runs Vim. */
export interface DrillEngine {
    /** Starts a rep. */
    load(rep: RepSpec): void;
    setOptions(opts: Partial<DrillOptions>): void;
    mode(): string;
    idle(): boolean;
    pending(): string;
    text(): string;
    cursor(): [number, number];
    reached(): boolean;
    freeze(on?: boolean): void;
    /** The rep's Neovim is set up and takes keys. */
    ready(): boolean;
    /** Types a key that is not the learner's (the ghost's): not counted and not held to good habits. */
    feed(key: string): void;
    /** Gives the editor the keyboard. */
    focus(): void;
    destroy(): void;
}

/** A drill editor in `parent`. */
export const createDrill = (parent: HTMLElement, opts: DrillOptions): DrillEngine => new NeovimEngine(parent, opts);

export { bufferText } from "./neovim/rep.ts";
export { neovim, neovimSupported } from "./neovim/host.ts";
