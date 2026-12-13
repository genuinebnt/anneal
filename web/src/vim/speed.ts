// Speed tests: the rate, what a first rep's wait counts for, and which reps of a test cost the most keys.
import { compress } from "./par.ts";

/** Edits a minute, to one decimal place. */
export const perMinute = (edits: number, minutes: number) => Math.round((edits / minutes) * 10) / 10;

/** The most of the wait before a test's first key that its first rep is timed with: the clock starts at that key. */
export const LEAD_IN_MS = 1000;

/** The first rep's time without the wait before the test began. It keeps a moment to think, and has no pause of its own. */
export function firstRep(ms: number, firstKeyMs: number | null): { ms: number; firstKeyMs: null } {
    return { ms: ms - Math.max(0, (firstKeyMs ?? 0) - LEAD_IN_MS), firstKeyMs: null };
}

/** The best rate of the tests of one length, and the test that set it (the latest, among equals). */
export function best<T extends { minutes: number; edits: number }>(tests: T[], minutes: number): T | undefined {
    return tests.filter((t) => t.minutes === minutes).reduce<T | undefined>((a, b) => (!a || b.edits >= a.edits ? b : a), undefined);
}

/** The `n` reps furthest over par, the worst first. */
export function furthestOver<R extends { keys: number; par: number }>(reps: R[], n = 3): R[] {
    return reps
        .filter((r) => r.keys > r.par)
        .sort((a, b) => b.keys - b.par - (a.keys - a.par))
        .slice(0, n);
}

export type Chip = { key: string; n: number; waste: boolean };

/** What was typed as key caps: text typed stays one cap, a key pressed three times or more is counted and marked (unless
 *  par repeats it too: `fine`), and so are the keys of a slow pattern. */
export function chips(typed: { key: string; text: boolean }[], slow: string[][] = [], fine: string[] = []): Chip[] {
    const out: Chip[] = [];
    let run: string[] = [];
    let text = "";
    const flushRun = () => {
        for (const c of compress(run)) {
            // twice over is how `dd`, `gg` and `yy` are typed: two caps, not a count
            if (c.n === 2) out.push({ key: c.key, n: 1, waste: false }, { key: c.key, n: 1, waste: false });
            else out.push({ ...c, waste: c.n >= 3 && !fine.includes(c.key) });
        }
        run = [];
    };
    const flushText = () => {
        if (text) out.push({ key: text, n: 1, waste: false });
        text = "";
    };
    for (const k of typed) {
        if (k.text && k.key.length === 1) {
            flushRun();
            text += k.key;
        } else {
            flushText();
            run.push(k.key === " " ? "<Space>" : k.key);
        }
    }
    flushRun();
    flushText();
    for (const s of slow) {
        const at = out.findIndex((_, i) => s.every((k, j) => out[i + j]?.key === k));
        if (at >= 0) for (let j = 0; j < s.length; j++) out[at + j]!.waste = true;
    }
    return out;
}
