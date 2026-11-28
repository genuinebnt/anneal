// How hard a key sequence is to type, in tenths of a plain keystroke: the same table as tools/vim/effort.py (and
// tools/vim/par_search.lua). Keep the three in step; src/vim.test.ts checks this one against effort.py.
//
// Every key costs by reach: letters 1.0, digits 1.3, capitals 1.5, `$ ^ % * #` 1.8, pinky keys 1.2 and their shifted forms
// 1.7, `:` 1.5, `< > ?` 1.6, Ctrl and Alt chords 1.6, Esc 1.5, Enter 1.2, Space 0.8; the key just pressed again is 0.6.
// Each separate command adds 0.3 for deciding on it; the same command again straight away is the same decision.

export const DECIDE = 3;
/** A route counts as easier than par only when it is at least this much cheaper. */
export const MARGIN = 5;

const NAMED: Record<string, number> = { "<Esc>": 15, "<CR>": 12, "<Enter>": 12, "<Space>": 8, " ": 8, "<BS>": 14, "<Tab>": 13, "<lt>": 16 };

const isLower = (c: string) => c.toLowerCase() === c && c.toUpperCase() !== c;
const isUpper = (c: string) => c.toUpperCase() === c && c.toLowerCase() !== c;
const isDigit = (c: string) => /^\p{Nd}$/u.test(c);

export function keyCost(k: string): number {
    const named = NAMED[k];
    if (named !== undefined) return named;
    if (k.startsWith("<") && k.length > 1) return 16; // Ctrl, Alt, Shift chords and other named keys
    if (isLower(k)) return 10;
    if (isUpper(k)) return 15;
    if (isDigit(k)) return 13;
    if ("!@#$%^&*()".includes(k)) return 18;
    if ("[]'-=\\".includes(k)) return 12;
    if (k === "`") return 13;
    if (k === ";") return 10;
    if (",.".includes(k)) return 11;
    if (k === "/") return 12;
    if ('{}"_+|~'.includes(k)) return 17;
    if (k === ":") return 15;
    if ("<>?".includes(k)) return 16;
    return 12;
}

/** The keys of a string in Vim notation: `<...>` is one key, every other character one. */
export function keysOf(notation: string): string[] {
    return notation.match(/<[^>]+>|[^\n]/gu) ?? [];
}

/** Effort of a key string in Vim notation (`3w`, `f(`, `<C-d>`, `cw`), in tenths. */
export function effort10(notation: string): number {
    let total = 0;
    let prev: string | null = null;
    for (const k of keysOf(notation)) {
        total += k === prev ? 6 : keyCost(k);
        prev = k;
    }
    return total;
}

/** Cost of a run of commands: their typing effort plus one decision per command, where a command repeated straight after
 *  itself is the same decision. */
export function runCost10(tokens: string[]): number {
    let total = effort10(tokens.join(""));
    let prev: string | null = null;
    for (const t of tokens) {
        if (t !== prev) total += DECIDE;
        prev = t;
    }
    return total;
}
