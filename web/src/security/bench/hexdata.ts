// The read-only data of `lock`, the program of the first lessons: the real bytes of a 64-bit build with GCC, and what the program does
// with them.

export const BASE = 0x2000;
export const BYTES: readonly number[] = "010002000000000058505e1c5c5e551275736167653a206c6f636b203c70617373776f72643e004f70656e6564004c6f636b656400".match(/../g)!.map((h) => parseInt(h, 16));
export const TARGET = 8;
const USAGE = 16;
const OPENED = 39;
const LOCKED = 46;
/** What the bytes are: from, to, a colour of the theme, a name. */
export const REGIONS: readonly [number, number, string, string][] = [
    [TARGET, USAGE, "lt", "hidden target"],
    [USAGE, OPENED, "fn", "usage text"],
    [OPENED, LOCKED, "grn", "text for a right answer"],
    [LOCKED, BYTES.length, "warn", "text for a wrong answer"],
];

const text = (m: readonly number[], from: number) => {
    const end = m.indexOf(0, from);
    return String.fromCharCode(...m.slice(from, end < 0 ? m.length : end));
};

/** What `./lock <password>` prints with these bytes, whether its check passed (`real`: with the password it was built for), and why: words, the offset of the text it printed,
 *  more words. They hold `code` marks. */
export function runLock(m: readonly number[], password: string): { prints: string; why: [string, number, string]; ok: boolean; real: boolean } {
    const p = new TextEncoder().encode(password);
    if (!p.length) return { prints: text(m, USAGE), why: ["With no password the check never runs. This is the usage text at ", USAGE, "."], ok: false, real: false };
    const ok = p.length === 8 && p.every((c, i) => (((c ^ 0x2a) + i) & 511) === m[TARGET + i]);
    const prints = text(m, ok ? OPENED : LOCKED);
    const untouched = BYTES.slice(TARGET, USAGE).every((v, i) => v === m[TARGET + i]);
    const so =
        !ok && prints === "Opened" ? " You changed what it says, not what it decides."
        : ok && untouched ? " That is the real password. Can you explain every byte of it?"
        : ok ? " You moved the target, so your own password passes."
        : "";
    return { prints, why: [`\`check()\` returned ${Number(ok)}, so the program printed the text at `, ok ? OPENED : LOCKED, `.${so}`], ok, real: ok && untouched };
}
