// Scoring a rep and a lesson (content/vim/CURRICULUM.md, "Stars"): 1 every rep done · 2 keys within 25% of par · 3 within 5% ·
// 4 and under the goal time · 5 and faster than the ghost. The ghost types the par keys at a fixed pace after a pause to think.
import { runCost10 } from "./effort.ts";
import { textNotation } from "./par.ts";

export const GHOST_PAUSE = 0.6;
export const GHOST_KEY = 0.2;

/** How long the ghost takes over `parCount` keys, in milliseconds. */
export const ghostMs = (parCount: number, pause = GHOST_PAUSE, perKey = GHOST_KEY) => Math.round((pause + perKey * parCount) * 1000);

/** The goal time: half again the ghost's, rounded up to a whole second for a rep and to ten seconds for a lesson. */
export const goalMs = (ghost: number, lesson = false) => {
    const step = lesson ? 10_000 : 1000;
    return Math.ceil((ghost * 1.5) / step) * step;
};

export type Tally = { done: boolean; keys: number; par: number; ms: number; goal: number; ghost: number };

/** Stars for a tally (a rep, or a lesson's sum): each needs the ones before it. */
export function stars(t: Tally): number {
    if (!t.done) return 0;
    if (t.keys > t.par * 1.25) return 1;
    if (t.keys > t.par * 1.05) return 2;
    if (t.ms > t.goal) return 3;
    if (t.ms >= t.ghost) return 4;
    return 5;
}

/** What the next star asks for, in words, or null at five. */
export function nextStar(t: Tally): string | null {
    const s = stars(t);
    if (s === 0) return "finish every rep";
    if (s === 1) return `${Math.floor(t.par * 1.25)} keys or fewer`;
    if (s === 2) return `${Math.floor(t.par * 1.05)} keys or fewer`;
    if (s === 3) return `under ${clock(t.goal)}`;
    if (s === 4) return `faster than the ghost's ${clock(t.ghost)}`;
    return null;
}

/** `m:ss`, or `s.s s` under ten seconds. */
export function clock(ms: number, short = false): string {
    if (short && ms < 10_000) return `${(ms / 1000).toFixed(1)} s`;
    const s = Math.round(ms / 1000);
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** One key as it was typed: in Normal mode, or as text (Insert mode, the command line), and whether Vim was idle after it. */
export type Typed = { key: string; t: number; text: boolean; idle: boolean };

const CLOSES = new Set(["<Esc>", "<CR>", "<C-[>", "<C-c>"]);

/** The typed keys cut into commands the way a par is written: a Normal-mode command until Vim is idle again, a typed text,
 *  and the key that ends the text on its own (`cw` · `sum` · `<Esc>`). */
export function commands(keys: Typed[]): string[] {
    const out: string[] = [];
    let cur = "";
    let kind: "cmd" | "text" | null = null;
    const flush = () => {
        if (cur) out.push(cur);
        cur = "";
        kind = null;
    };
    for (const k of keys) {
        if (k.text && !CLOSES.has(k.key)) {
            if (kind !== "text") flush();
            kind = "text";
            cur += k.key.length === 1 ? textNotation(k.key) : k.key;
            continue;
        }
        if (k.text) {
            flush();
            out.push(k.key);
            continue;
        }
        if (kind === "text") flush();
        kind = "cmd";
        cur += k.key === "<" ? "<lt>" : k.key;
        if (k.idle) flush();
    }
    flush();
    return out;
}

/** The effort of what was typed, in tenths, counted like par's. */
export const typedEffort = (keys: Typed[]) => runCost10(commands(keys));

/** Where a rep's time went: thinking before the first key and in pauses of a second or more, moving and editing in Normal
 *  mode, and typing text. */
export function timeSplit(keys: Typed[], start: number, end: number): { deciding: number; moving: number; typing: number } {
    let deciding = 0;
    let moving = 0;
    let typing = 0;
    let prev = start;
    keys.forEach((k, i) => {
        const gap = Math.max(0, k.t - prev);
        if (i === 0 || gap >= 1000) deciding += gap;
        else if (k.text) typing += gap;
        else moving += gap;
        prev = k.t;
    });
    moving += Math.max(0, end - prev);
    return { deciding, moving, typing };
}
