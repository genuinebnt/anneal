// The little serial program of the keygen lesson, as an optimising compiler leaves it, and a processor that runs it for any name.

export const SOURCE = ["unsigned make(const char *name) {", "  unsigned h = 0x1505;", "  for (; *name; name++)", "    h = h * 33 ^ (unsigned char)*name;", "  return h;", "}"];

/** One line: its text, and for an instruction the line of `SOURCE` it came from and what it does. */
export interface Line {
    text: string;
    source?: number;
    does?: string;
    /** For a jump, which depends on the last test: what it did this time. */
    did?: { zero: string; not: string };
    /** The line of `PROGRAM` a jump goes to, and how that is said beside it. */
    to?: number;
    way?: string;
}
const label = (text: string): Line => ({ text });
const ins = (text: string, source: number, does: string): Line => ({ text: `  ${text}`, source, does });
const jump = (text: string, source: number, does: string, did: Line["did"], to: number, way: string): Line => ({ ...ins(text, source, does), did, to, way });

export const PROGRAM: readonly Line[] = [
    label("make:"),
    ins("movzx  edx, BYTE PTR [rdi]", 2, "Load the letter that rdi points at."),
    ins("test   dl, dl", 2, "Is it zero? A zero byte ends a C string."),
    jump("je     done", 2, "If the name is empty, skip the loop.", { zero: "Zero: the name is empty, so skip the loop.", not: "Not zero: there is a letter, so go on to the loop." }, 17, "jumps to done"),
    ins("mov    eax, 0x1505", 1, "The starting value of h. An unusual number like this is worth a search."),
    label("next:"),
    ins("mov    ecx, eax", 3, "Copy h, because the next two lines need it twice."),
    ins("shl    ecx, 5", 3, "Shift left by 5: that is h * 32. Bits pushed past 32 are lost."),
    ins("add    eax, ecx", 3, "h + h * 32 is h * 33."),
    ins("movzx  edx, dl", 3, "Widen the letter to 32 bits."),
    ins("xor    eax, edx", 3, "Mix the letter in. Only the low bits can flip."),
    ins("add    rdi, 1", 2, "Move to the next letter."),
    ins("movzx  edx, BYTE PTR [rdi]", 2, "Load it."),
    ins("test   dl, dl", 2, "Zero yet?"),
    jump("jne    next", 2, "Go round again if it was not zero.", { zero: "Zero: that was the end of the name, so leave the loop.", not: "Not zero: there is another letter, so go round again." }, 6, "jumps back to next"),
    ins("ret", 4, "h comes back in eax."),
    label("done:"),
    ins("mov    eax, 0x1505", 4, "An empty name just gets the starting value."),
    ins("ret", 4, "h comes back in eax."),
];

export interface Registers {
    eax: number;
    ecx: number;
    edx: number;
    /** How far rdi has moved along the name. */
    i: number;
    /** What the last test found; null until the first one has run. */
    zf: boolean | null;
}
export interface Step {
    /** The line of `PROGRAM` that just ran. */
    pc: number;
    now: Registers;
    before: Registers;
}

/** Every step of the program for this name. Registers hold 32 bits, as they do on the processor. */
export function trace(name: string): { bytes: number[]; steps: Step[] } {
    const bytes = [...new TextEncoder().encode(name)];
    const at = (i: number) => bytes[i] ?? 0;
    const steps: Step[] = [];
    let r: Registers = { eax: 0, ecx: 0, edx: 0, i: 0, zf: null };
    let pc = 1;
    for (;;) {
        const before = r;
        r = { ...r };
        let next = pc + 1;
        switch (pc) {
            case 1:
            case 12:
                r.edx = at(r.i);
                break;
            case 2:
            case 13:
                r.zf = (r.edx & 255) === 0;
                break;
            case 3:
                next = r.zf ? 17 : 4;
                break;
            case 4:
            case 17:
                r.eax = 0x1505;
                break;
            case 6:
                r.ecx = r.eax;
                break;
            case 7:
                r.ecx = (r.ecx << 5) >>> 0;
                break;
            case 8:
                r.eax = (r.eax + r.ecx) >>> 0;
                break;
            case 9:
                r.edx &= 255;
                break;
            case 10:
                r.eax = (r.eax ^ r.edx) >>> 0;
                break;
            case 11:
                r.i++;
                break;
            case 14:
                next = r.zf ? 15 : 6;
        }
        steps.push({ pc, now: r, before });
        if (pc === 15 || pc === 18) return { bytes, steps };
        pc = next === 5 ? 6 : next;
    }
}

export const hex = (v: number, n = 8) => (v >>> 0).toString(16).padStart(n, "0");
/** The serial `main` prints for what `make` returned. */
export const serial = (h: number) => hex(h ^ 0xc0de);
export const printable = (c: number) => c > 32 && c < 127;
