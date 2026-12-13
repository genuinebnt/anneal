// Good habits beyond the arrows and the mouse (mockup Habits): a motion pressed over and over, and a few slow patterns
// that have a one-command form.
import type { Typed } from "./score.ts";

/** The motions the repeat limit watches: a count does each of them in two keys. */
const REPEATED = new Set(["h", "j", "k", "l", "w", "b", "e", "x"]);
/** How many presses of one motion go through inside [`WINDOW_MS`]; the next one is a slow habit. */
export const REPEAT_LIMIT = 3;
const WINDOW_MS = 1000;

/** Counts presses of one watched motion in a row. */
export class RepeatLimiter {
    private key = "";
    private times: number[] = [];

    reset() {
        this.key = "";
        this.times = [];
    }

    /** Whether this press is over the limit. A press over the limit is not counted, so a second later the key works again. */
    over(key: string, now: number): boolean {
        if (key !== this.key) {
            this.key = key;
            this.times = [];
        }
        if (!REPEATED.has(key)) return false;
        this.times = this.times.filter((t) => now - t < WINDOW_MS);
        if (this.times.length >= REPEAT_LIMIT) return true;
        this.times.push(now);
        return false;
    }
}

/** The keys a rep's par itself presses more often in a row than the limit allows: the limit leaves those alone. */
export function parRepeats(par: string[]): string[] {
    const out = new Set<string>();
    let run = 0;
    for (let i = 0; i < par.length; i++) {
        run = par[i] === par[i - 1] ? run + 1 : 1;
        if (run > REPEAT_LIMIT) out.add(par[i]!);
    }
    return [...out];
}

export type Hint = { slow: string[]; better: string };

/** Keys after which `$` or `d` is a character to find, replace with or mark, not a command. */
const TAKES_A_CHARACTER = new Set(["f", "F", "t", "T", "r", "m", "'", "`", '"', "q", "@"]);
/** Keys after which `$` ends an operator, so what follows it is not "go to the end, then ...". */
const OPERATORS = new Set(["d", "c", "y"]);

/** The slow patterns in what was typed, each once. A pattern that par itself types is not a hint. */
export function slowHints(typed: Pick<Typed, "key" | "text">[], par: string[]): Hint[] {
    const found = new Map<string, Hint>();
    const inPar = (seq: string[]) => par.some((_, i) => seq.every((k, j) => par[i + j] === k));
    const add = (slow: string[], better: string) => {
        if (!inPar(slow)) found.set(better, { slow, better });
    };
    const command = (i: number, key: string) => typed[i]?.key === key && !typed[i]!.text;
    let erased = 0;
    for (let i = 0; i < typed.length; i++) {
        const before = typed[i - 1]?.text ? "" : (typed[i - 1]?.key ?? "");
        const argument = TAKES_A_CHARACTER.has(before);
        if (command(i, "$") && command(i + 1, "a") && !argument && !OPERATORS.has(before)) add(["$", "a"], "A");
        if (command(i, "d") && command(i + 1, "$") && !argument) add(["d", "$"], "D");
        if (command(i, "d") && command(i + 1, "d") && command(i + 2, "O") && !argument) add(["d", "d", "O"], "cc");
        erased = typed[i]!.key === "<BS>" && typed[i]!.text ? erased + 1 : 0;
        if (erased > REPEAT_LIMIT) add(Array(REPEAT_LIMIT + 1).fill("<BS>"), "<C-w>");
    }
    return [...found.values()];
}
