// A rep's par route, read the way tools/vim/verify.py reads it: space-separated commands as typed (`w`, `cw`, `12G`, `<Esc>`,
// `<C-r>`, `\"ayy` for a register), and text typed in Insert mode or on the command line in double quotes (`"sum"`, `"%s/a/b/g"`).
import { keysOf, runCost10 } from "./effort.ts";

export type ParToken = { keys: string; text: boolean };

/** The par's commands and typed texts, in order. A text is unquoted (`\"` is a quote). */
export function parTokens(par: string): ParToken[] {
    const out: ParToken[] = [];
    for (const tok of par.match(/"(?:[^"\\]|\\.)*"|\S+/g) ?? []) {
        if (tok.startsWith('"') && tok.length >= 2 && tok.endsWith('"')) out.push({ keys: tok.slice(1, -1).replaceAll('\\"', '"').replaceAll("\\\\", "\\"), text: true });
        // a register prefix outside quotes is written `\"2p`
        else out.push({ keys: tok.replaceAll('\\"', '"'), text: false });
    }
    return out;
}

/** Typed text in Vim notation: `<` is `<lt>`, so it is not read as a named key. */
export const textNotation = (text: string) => text.replaceAll("<", "<lt>");

/** The tokens effort is counted over: commands, and each text in Vim notation. */
export const costTokens = (par: string) => parTokens(par).map((t) => (t.text ? textNotation(t.keys) : t.keys));

/** The whole route as one string in Vim notation (what verify.py feeds Neovim). */
export const parNotation = (par: string) => costTokens(par).join("");

/** How many keys par is: every character of a text, every `<...>`, every other character. */
export function parCount(par: string): number {
    return parTokens(par).reduce((n, t) => n + (t.text ? [...t.keys].length : keysOf(t.keys).length), 0);
}

/** The par route's effort in tenths: reach plus one decision a command (tools/vim/effort.py's run_cost10). */
export const parEffort = (par: string) => runCost10(costTokens(par));

/** Every key par presses, one by one, with `<lt>` back to `<`: what the ghost types and the guide shows. */
export function parKeys(par: string): string[] {
    return parTokens(par).flatMap((t) => (t.text ? [...t.keys] : keysOf(t.keys)));
}

/** How a key is shown on a key cap: `Esc`, `Enter`, `Ctrl-r`, `Space`. */
export function keyLabel(k: string): string {
    const named: Record<string, string> = { "<Esc>": "Esc", "<CR>": "Enter", "<Enter>": "Enter", "<BS>": "⌫", "<Tab>": "Tab", "<Space>": "Space", " ": "Space", "<lt>": "<", "<Del>": "Del" };
    if (named[k]) return named[k];
    const chord = /^<([CAS])-(.+)>$/.exec(k);
    if (chord) return `${{ C: "Ctrl", A: "Alt", S: "Shift" }[chord[1] as "C" | "A" | "S"]}-${chord[2]}`;
    return k;
}

/** Runs of the same key shown once with a count, `j ×4`: for the keys someone typed. */
export function compress(keys: string[]): { key: string; n: number }[] {
    const out: { key: string; n: number }[] = [];
    for (const k of keys) {
        const last = out[out.length - 1];
        if (last && last.key === k) last.n++;
        else out.push({ key: k, n: 1 });
    }
    return out;
}
