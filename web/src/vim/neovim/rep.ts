// A rep as the drill's Neovim takes it: what drill.lua sets up and checks, the screen it needs, and keys in the
// notation nvim_input reads. No DOM here, so it is tested in Node (src/vim.test.ts).
import { guessLanguage } from "../lang.ts";
import type { RepSpec } from "../engine.ts";

/** The lines of a file without its final newline: the buffer Neovim makes of it, and what a rep is compared with. */
export const bufferText = (text: string) => (text.endsWith("\n") ? text.slice(0, -1) : text);

/** A key in Vim notation as nvim_input takes it. */
export const inputNotation = (k: string) => (k === " " ? "<Space>" : k === "<" ? "<lt>" : k);

const SYNTAX: Record<string, string> = { rust: "rust", python: "python", sql: "sql", ts: "typescript", markdown: "markdown", toml: "toml", yaml: "yaml" };

/** The lines an edit changes, to tint: every differing line when the line count stays, else the first that differs. */
export function goalLines(start: string, expect: string): number[] {
    const lines = bufferText(start).split("\n");
    const want = bufferText(expect).split("\n");
    if (want.length === lines.length) return lines.flatMap((l, i) => (want[i] !== l ? [i + 1] : []));
    const i = lines.findIndex((l, j) => l !== want[j]);
    return i === -1 ? [] : [i + 1];
}

/** What drill.lua's setup takes for a rep, and what it checks at the end (no nulls: they would reach Lua as vim.NIL). */
export function setupFor(rep: RepSpec, relative: boolean): { spec: Record<string, unknown>; want: Record<string, unknown> } {
    const fx = rep.fixtures ?? null;
    const spec: Record<string, unknown> = { lines: bufferText(rep.start).split("\n"), cursor: rep.cursor, relative };
    if (fx) {
        spec.file = fx.file ?? "scratch.txt";
        if (fx.files) spec.files = fx.files;
        if (fx.alternate) spec.alternate = fx.alternate;
        if (fx.marks) spec.marks = fx.marks;
        if (fx.windows) spec.windows = fx.windows;
    } else {
        const syntax = SYNTAX[guessLanguage(rep.start)];
        if (syntax) spec.syntax = syntax;
    }
    if (rep.target) spec.target = rep.target;
    if (rep.expect !== null) spec.goal_lines = goalLines(rep.start, rep.expect);
    const want: Record<string, unknown> = {};
    if (rep.expect !== null) want.expect = bufferText(rep.expect);
    if (rep.target) want.target = rep.target;
    for (const [k, v] of Object.entries(rep.checks ?? {})) {
        if (v === null || v === undefined) continue;
        want[k] = k === "expect_files" ? Object.fromEntries(Object.entries(v as Record<string, string>).map(([n, t]) => [n, bufferText(t)])) : v;
    }
    return { spec, want };
}

/** The grid a rep needs: the checker's 24 by 160 screen when the screen's size can change the result (H M L,
 *  scrolling, windows), else what fits the pane, wide enough for the longest line. */
export function gridFor(rep: RepSpec, fit: [number, number]): [number, number] {
    if (rep.screen) return [160, 24];
    const longest = Math.max(...bufferText(rep.start).split("\n").map((l) => [...l].length));
    return [Math.max(fit[0], longest + 6), fit[1]];
}
