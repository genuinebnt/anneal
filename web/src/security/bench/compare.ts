// Two builds of the same C: which compilers there are, how a build is named and asked for, and what differs between two listings.

export type Cc = "gcc" | "clang" | "msvc";
export type Arch = "x64" | "x86" | "arm64" | "arm32" | "rv64";
export type Os = "linux" | "windows" | "macos";
export type Opt = "O0" | "O1" | "O2" | "Os";
/** One side of the bench. */
export interface Build {
    c: Cc;
    a: Arch;
    o: Os;
    l: Opt;
    /** With a stack canary. */
    g: boolean;
    /** More flags, as typed. */
    x: string;
}
export type Field = "c" | "a" | "o" | "l" | "g";

export const CC: Record<Cc, string> = { gcc: "GCC", clang: "Clang", msvc: "MSVC" };
export const ARCH: Record<Arch, string> = { x64: "x64", x86: "x86", arm64: "ARM64", arm32: "ARM32", rv64: "RISC-V 64" };
export const OS: Record<Os, string> = { linux: "Linux", windows: "Windows", macos: "macOS" };
export const OPT: Record<Opt, string> = { O0: "-O0, none", O1: "-O1, some", O2: "-O2, full", Os: "-Os, small" };

/** A compiler that can run live (`content/security/bench/compilers.toml`). */
export interface Compiler {
    compiler: Cc;
    arch: Arch;
    os: Os;
    id: string;
    name: string;
    flags?: string | null;
}
/** Each line of assembly, and the line of C it came from (0 for none). */
export type Listing = [string[], number[]];
/** The recorded builds (`content/security/bench/compiled.json`): `run` and `dec.run` point into `out` and `dec.out`. */
export interface Recorded {
    prog: Record<string, { t: string; c: string }>;
    run: Record<string, number>;
    out: Listing[];
    ver: Record<string, string>;
    dec: { run: Record<string, number>; out: string[]; by: string };
}

const b = (c: Cc, a: Arch, o: Os, l: Opt, g = false): Build => ({ c, a, o, l, g, x: "" });
/** What the buttons set side by side: two builds, or three. */
export const PAIRS = {
    opt: { name: "-O0 and -O2", of: [b("gcc", "x64", "linux", "O0"), b("gcc", "x64", "linux", "O2")] },
    cc: { name: "GCC and Clang", of: [b("gcc", "x64", "linux", "O2"), b("clang", "x64", "linux", "O2")] },
    ms: { name: "GCC and MSVC", of: [b("gcc", "x64", "linux", "O2"), b("msvc", "x64", "windows", "O2")] },
    arm: { name: "x64 and ARM64", of: [b("gcc", "x64", "linux", "O1"), b("gcc", "arm64", "linux", "O1")] },
    x86: { name: "x64 and x86", of: [b("gcc", "x64", "linux", "O1"), b("gcc", "x86", "linux", "O1")] },
    win: { name: "Linux and Windows", of: [b("clang", "x64", "linux", "O1"), b("clang", "x64", "windows", "O1")] },
    mac: { name: "Linux and macOS", of: [b("clang", "arm64", "linux", "O1"), b("clang", "arm64", "macos", "O1")] },
    can: { name: "Canary off and on", of: [b("gcc", "x64", "linux", "O1"), b("gcc", "x64", "linux", "O1", true)] },
    three: { name: "All three processors", of: [b("gcc", "x64", "linux", "O1"), b("gcc", "x86", "linux", "O1"), b("gcc", "arm64", "linux", "O1")] },
} satisfies Record<string, { name: string; of: Build[] }>;
export type Pair = keyof typeof PAIRS;

const FIELDS: Field[] = ["c", "a", "o", "l", "g"];
export const same = (p: Build, q: Build) => FIELDS.every((f) => p[f] === q[f]) && p.x.trim() === q.x.trim();
export const differs = (p: readonly Build[]) => FIELDS.filter((f) => p.some((x) => x[f] !== p[0]![f]));

/** `-O2`, or what Microsoft's compiler calls it. */
export const optFlag = (x: Build) => (x.c === "msvc" ? { O0: "/Od", O1: "/O1", O2: "/O2", Os: "/Os" }[x.l] : `-${x.l}`);
/** Every flag of a build. `own`: the ones that choose the processor on Compiler Explorer. */
export const flagsOf = (x: Build, own?: string | null) =>
    [own, optFlag(x), x.c === "msvc" ? (x.g ? "/GS" : "/GS-") : x.g ? "-fstack-protector-strong" : "-fno-stack-protector", x.x.trim()].filter(Boolean).join(" ");

export const compilerOf = (all: readonly Compiler[], x: Build) => all.find((k) => k.compiler === x.c && k.arch === x.a && k.os === x.o);
/** The processors this compiler builds for, and the systems it can do that for. */
export const archs = (all: readonly Compiler[], x: Build) => (Object.keys(ARCH) as Arch[]).filter((a) => all.some((k) => k.compiler === x.c && k.arch === a));
export const systems = (all: readonly Compiler[], x: Build) => (Object.keys(OS) as Os[]).filter((o) => all.some((k) => k.compiler === x.c && k.arch === x.a && k.os === o));
/** The build with one thing changed, and whatever that rules out put right. */
export function change(all: readonly Compiler[], x: Build, part: Partial<Build>): Build {
    const y = { ...x, ...part };
    if (!archs(all, y).includes(y.a)) y.a = archs(all, y)[0] ?? y.a;
    if (!systems(all, y).includes(y.o)) y.o = systems(all, y)[0] ?? y.o;
    return y;
}

/** The processor and the system a build had before its compiler took them away. */
export type Before = Partial<Pick<Build, "a" | "o">>;
/** `change`, where a processor or a system that a compiler does not have comes back with the next compiler that has it, unless another
 *  one was chosen meanwhile. */
export function remake(all: readonly Compiler[], x: Build, part: Partial<Build>, before: Before = {}): [Build, Before] {
    if (!part.c) {
        const left = { ...before };
        if (part.a) delete left.a;
        if (part.o) delete left.o;
        return [change(all, x, part), left];
    }
    const want = { a: x.a, o: x.o, ...before };
    const y = change(all, { ...x, ...want }, part);
    return [y, { ...(y.a !== want.a && { a: want.a }), ...(y.o !== want.o && { o: want.o }) }];
}

/** The recorded listing of a build, or undefined when it has to be compiled. */
export const recorded = (r: Recorded, program: string, x: Build): Listing | undefined =>
    x.c === "msvc" || x.x.trim() ? undefined : r.out[r.run[`${program}.${x.c}.${x.a}.${x.o}.${x.l}.${Number(x.g)}`] ?? -1];
export const decompiled = (r: Recorded, program: string, x: Build): string | undefined =>
    x.c === "msvc" || x.x.trim() || x.g ? undefined : r.dec.out[r.dec.run[`${program}.${x.c}.${x.a}.${x.o}.${x.l}`] ?? -1];
/** What to change in a build to see it decompiled. */
export function toDecompile(r: Recorded, program: string, x: Build): string {
    const near: Build = { ...x, c: x.c === "msvc" ? "gcc" : x.c, o: "linux", g: false, x: "" };
    const have = (Object.keys(ARCH) as Arch[]).filter((a) => decompiled(r, program, { ...near, a }) !== undefined);
    const steps = [
        x.c === "msvc" && "choose GCC or Clang",
        x.c !== "msvc" && x.o !== "linux" && `choose ${OS.linux}`,
        !have.includes(x.a) && `choose ${listed(have.map((a) => ARCH[a]), "or")}`,
        x.g && "turn the stack canary off",
        x.x.trim() && "clear the extra flags",
    ].filter((t) => typeof t === "string" && t !== "");
    return listed(steps as string[], "and");
}
const listed = (of: string[], word: string) => (of.length < 2 ? of.join("") : `${of.slice(0, -1).join(", ")} ${word} ${of.at(-1)}`);

const capital = (s: string) => s && s[0]!.toUpperCase() + s.slice(1);
/** Where a build stands. */
export const side = (i: number, n: number) => (n > 2 ? ["left", "middle", "right"][i]! : i ? "right" : "left");
/** How a side is told apart from the other: `at -O2`, `for ARM64 on Linux`. */
export function say(p: readonly Build[], i: number): string {
    const x = p[i]!;
    const word: Record<Field, string> = { c: `with ${CC[x.c]}`, a: `for ${ARCH[x.a]}`, o: `on ${OS[x.o]}`, l: `at ${optFlag(x)}`, g: x.g ? "with a canary" : "without a canary" };
    return differs(p).map((f) => word[f]).join(" ") || `on the ${side(i, p.length)}`;
}
export function short(p: readonly Build[], i: number): string {
    const x = p[i]!;
    const word: Record<Field, string> = { c: CC[x.c], a: ARCH[x.a], o: OS[x.o], l: optFlag(x), g: x.g ? "Canary" : "No canary" };
    return differs(p).slice(0, 2).map((f) => word[f]).join(", ") || capital(side(i, p.length));
}
export const full = (x: Build) => [CC[x.c], ARCH[x.a], OS[x.o], optFlag(x), x.g && "canary", x.x.trim()].filter(Boolean).join(", ");

/** Whether a line of a listing is an instruction, not a label or a directive. */
export const isInstruction = (t: string) => /^ +[^ .]/.test(t);
export const instructions = (l: Listing) => l[0].filter(isInstruction).length;
/** How many instructions a line of C became. */
export const became = (l: Listing, line: number) => l[0].filter((t, n) => l[1][n] === line && isInstruction(t)).length;
/** The operands of an instruction; a comma inside brackets does not part them. */
export const parts = (s: string) => (s ? s.split(/, (?![^[]*\])/) : []);

/** Two listings lined up. `marks`, for each side by line: "only" on that side, or which operands differ. */
export interface Aligned {
    marks: [Map<number, "only" | boolean[]>, Map<number, "only" | boolean[]>];
    /** Pairs of instructions whose operands differ, and how many each side has to itself. */
    changed: number;
    only: [number, number];
    /** Alike enough for the marks to mean something. */
    near: boolean;
}

/** Pairs up the instructions of two listings for one processor, as a diff does, by name and operands. */
export function align(left: readonly string[], right: readonly string[]): Aligned {
    const read = (l: readonly string[]) =>
        l.flatMap((t, n) => {
            const m = isInstruction(t) && t.trim().match(/^(\S+)\s*(.*)$/);
            return m ? [{ n, op: m[1]!, args: parts(m[2]!) }] : [];
        });
    // labels have other names in every build
    const norm = (o: string) => o.replace(/^(\.L|L|\$L)[\w$]+$|^\.?LBB\w+$/, "L").replace(/^_+(?=[a-z])/i, "");
    const a = read(left);
    const c = read(right);
    type I = (typeof a)[number];
    const alike = (x: I, y: I) => (x.op !== y.op || x.args.length !== y.args.length ? 0 : 2 + x.args.filter((o, i) => norm(o) === norm(y.args[i]!)).length / (x.args.length || 1));
    const best = Array.from({ length: a.length + 1 }, () => new Float32Array(c.length + 1));
    for (let i = a.length - 1; i >= 0; i--)
        for (let j = c.length - 1; j >= 0; j--) {
            const s = alike(a[i]!, c[j]!);
            best[i]![j] = Math.max(best[i + 1]![j]!, best[i]![j + 1]!, s ? s + best[i + 1]![j + 1]! : 0);
        }
    const marks: Aligned["marks"] = [new Map(), new Map()];
    let i = 0;
    let j = 0;
    let pairs = 0;
    let changed = 0;
    while (i < a.length || j < c.length) {
        const x = a[i];
        const y = c[j];
        const s = x && y ? alike(x, y) : 0;
        if (x && y && s && Math.abs(best[i]![j]! - s - best[i + 1]![j + 1]!) < 1e-3) {
            const d = x.args.map((o, k) => norm(o) !== norm(y.args[k]!));
            pairs++;
            if (d.some(Boolean)) {
                changed++;
                marks[0].set(x.n, d);
                marks[1].set(y.n, d);
            }
            i++;
            j++;
        } else if (x && (!y || best[i + 1]![j]! >= best[i]![j + 1]!)) {
            marks[0].set(x.n, "only");
            i++;
        } else {
            marks[1].set(y!.n, "only");
            j++;
        }
    }
    return { marks, changed, only: [a.length - pairs, c.length - pairs], near: pairs >= 0.6 * Math.max(a.length, c.length) };
}

/** The lines of C that any recorded build of a program turned into instructions. */
export const linesOf = (r: Recorded, program: string): number[] =>
    Object.entries(r.run).flatMap(([k, n]) => (k.startsWith(`${program}.`) ? (r.out[n]?.[1] ?? []) : []));

/** A hue for each of these lines of C, neighbours far apart, so two lines in a row never look alike. */
export function hues(of: readonly number[]): Map<number, number> {
    const lines = [...new Set(of)].filter(Boolean).sort((p, q) => p - q);
    const n = lines.length;
    const gcd = (p: number, q: number): number => (q ? gcd(q, p % q) : p);
    let stride = Math.max(1, Math.round(n * 0.38));
    while (gcd(stride, n) > 1) stride++;
    return new Map(lines.map((c, i) => [c, Math.round((((i * stride) % n) * 360) / n + 25) % 360]));
}

const touchesMemory = (t: string) => /\[|\d\(\w+\)/.test(t) && !/^\s*(lea|adrp?)\b/.test(t);
const opOf = (t: string) => t.trim().split(/\s/)[0]!;
const codes = (l: string[]) => l.map((k) => `\`${k}\``);
const isBranch = (k: string) => /^(j(?!mp$)[a-z]+|b\.[a-z]+|[ct]bn?z|b(eq|ne|cs|cc|mi|pl|hi|ls|ge|lt|gt|le|eqz|nez|ltu|geu|gez|lez)|cbn?z)$/.test(k);
const isChoice = (k: string) => /^(cmov[a-z]+|csel|csinc|csinv|csneg|cset)$/.test(k);
/** Where a program reads the value of its canary from. */
const CANARY = /[fg]s:(?:0x)?\[?\d+\]?|__stack_chk_guard|__security_cookie/;
const NUMBERS = ["none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];

/** The letter a byte is compared with, when it is one: the `r` of `cmp byte ptr [rbx], 114`. */
export function letterOf(t: string): string | null {
    const m = t.match(/^\s*cmp\s+(?:byte ptr \[.*\]|[a-d][lh]|[sd]il|r\d+b), (?:0x([\da-f]+)|(\d+))$/i);
    const c = m ? (m[1] ? parseInt(m[1], 16) : Number(m[2])) : 0;
    return c > 32 && c < 127 ? String.fromCharCode(c) : null;
}

/** One sentence or two on why the sides differ, worked out from the listings; empty when there is nothing sure to say. `code` marks. */
export function why(p: readonly Build[], lists: readonly (Listing | undefined)[], d: Aligned | null): string {
    const f = differs(p);
    if (!f.length || lists.some((l) => !l)) return "";
    const all = lists.map((l) => l![0].filter(isInstruction));
    const [a, c] = all as [string[], string[]];
    const only = f.length === 1 ? f[0] : undefined;
    if (only === "g") {
        const more = p[0]!.g ? a.length - c.length : c.length - a.length;
        return more > 0 ? `The canary adds ${more} instruction${more === 1 ? "" : "s"}. The program puts a secret value on the stack, then compares it before returning.` : "This function has no array on its stack, so the compiler adds no check.";
    }
    if (only === "l") {
        const m = a.filter(touchesMemory).length;
        const n = c.filter(touchesMemory).length;
        const hi = Math.max(m, n);
        const lo = Math.min(m, n);
        if (m === n) return m ? `Both builds touch memory in ${m} instruction${m === 1 ? "" : "s"}.` : "Neither build touches memory.";
        const less = m < n ? 0 : 1;
        return `${capital(say(p, 1 - less))}, ${hi === 1 ? "one instruction touches" : `${hi} instructions touch`} memory. ${capital(say(p, less))}, ${lo || "none"} do${lo === 1 ? "es" : ""}.${lo * 2 <= hi ? " The values moved into registers." : ""}`;
    }
    const out: string[] = [];
    /** What a side is called in a sentence: by the processor, compiler or system that sets it apart. Once the optimisation or the canary
     *  differs too, none of them is the reason by itself, so it is called by where it stands. */
    const name = (i: number) => (f.includes("l") || f.includes("g") ? `the ${side(i, p.length)} build` : f.includes("a") ? ARCH[p[i]!.a] : f.includes("c") ? CC[p[i]!.c] : OS[p[i]!.o]);
    const two = p.length === 2;

    // a loop over letters that was written out, with the letters in the code
    const letters = all.map((l) => l.filter((t) => letterOf(t)).length);
    const rolled = letters.findIndex((n) => n > 3);
    if (two && rolled >= 0 && letters[1 - rolled]! < 2) out.push(`${capital(name(rolled))} unrolled the loop: ${NUMBERS[letters[rolled]!] ?? letters[rolled]} comparisons, one for each letter. Read the letters beside the numbers.`);

    // branches on one side, a choice without a jump on the other
    const branches = all.map((l) => l.map(opOf).filter(isBranch).length);
    const few = two && !out.length ? (branches[0]! * 2 <= branches[1]! - 2 ? 0 : branches[1]! * 2 <= branches[0]! - 2 ? 1 : -1) : -1;
    if (few >= 0) {
        const choice = [...new Set(all[few]!.map(opOf).filter(isChoice))].slice(0, 2);
        const n = branches[few]!;
        out.push(`${capital(name(1 - few))} uses ${branches[1 - few]} branches, ${name(few)} ${NUMBERS[n] ?? n}${choice.length ? `: it picks a value with ${codes(choice).join(" and ")} instead of jumping` : ""}.`);
    }

    if (f.includes("a")) {
        const loads = (x: Build) => x.a.startsWith("arm") || x.a === "rv64";
        const i = p.findIndex(loads);
        if (i >= 0 && !p.every(loads)) {
            // loads from the stack are how a call is set up, so they say nothing about the loop
            const ops = [...new Set(all[i]!.filter((t) => !/\[(sp|x29|fp)\b|\((sp|s0)\)/.test(t)).map(opOf).filter((k) => /^(ldr|ldp|ldur|lw|lb|ld)/.test(k)))].slice(0, 2);
            if (ops.length) out.push(`${ARCH[p[i]!.a]} has to load a value into a register before it can compare or add it: look for ${codes(ops).join(" and ")}.`);
        }
        if (p.some((x) => x.a === "x86") && p.some((x) => x.a === "x64")) out.push("x86 takes its arguments from the stack. x64 takes them in registers.");
        const times = all.map((l) => l.map(opOf).find((k) => /^(i?mul|umull|umulh|smull|mulhu|mulw)$/.test(k)));
        if (!out.length && times.every(Boolean)) out.push(`Both multiply by a large constant instead of dividing: ${codes([...new Set(times as string[])]).join(" and ")}.`);
    }
    // more than the compiler was changed: what the canary and the optimisation did is worth more than a list of instructions
    if (f.includes("g") && two) {
        const i = p[0]!.g ? 0 : 1;
        const secret = all[i]!.find((t) => CANARY.test(t))?.match(CANARY)?.[0];
        if (secret) out.unshift(`Only ${name(i)} has the canary: it puts a secret value, \`${secret}\`, on the stack and compares it before returning.`);
    }
    if (f.includes("l") && !f.includes("a") && two && out.length < 2) {
        const n = all.map((l) => l.filter(touchesMemory).length);
        const hi = n[0]! > n[1]! ? 0 : 1;
        if (n[1 - hi]! * 2 <= n[hi]! && n[hi]! > 1) out.push(`${capital(name(hi))} touches memory in ${NUMBERS[n[hi]!] ?? n[hi]} instructions, ${name(1 - hi)} in ${NUMBERS[n[1 - hi]!] ?? n[1 - hi]}: at ${optFlag(p[1 - hi]!)} ${n[1 - hi] ? "most" : "the"} values stay in registers.`);
    }
    if (f.includes("o") && two) {
        const w = p.find((x) => x.o === "windows");
        const o = p.find((x) => x.o !== "windows");
        if (w?.a === "x64" && o?.a === "x64") out.push(`Windows passes the first arguments in \`rcx\`, \`rdx\` and \`r8\`. ${OS[o.o]} uses \`rdi\`, \`rsi\` and \`rdx\`.`);
        const scored = lists.map((x) => x![0].some((t) => /^_\w+:/.test(t)));
        // the underscore is worth saying only when it is the whole story
        if (!out.length && scored[0] !== scored[1]) out.push(`${OS[p[scored[0] ? 0 : 1]!.o]} puts an underscore in front of function names.${d && !d.changed && !d.only[0] && !d.only[1] ? " The instructions are the same." : ""}`);
    }
    if (!out.length && two) {
        const ops = (x: string[]) => [...new Set(x.map((t) => opOf(t).replace("sal", "shl")))];
        const u = ops(a).filter((k) => !ops(c).includes(k)).slice(0, 3);
        const v = ops(c).filter((k) => !ops(a).includes(k)).slice(0, 3);
        out.push([u.length && `Only ${name(0)} uses ${codes(u).join(", ")}.`, v.length && `Only ${name(1)} uses ${codes(v).join(", ")}.`].filter(Boolean).join(" ") || "Both use the same kinds of instruction.");
        if (f.includes("g") && !all.some((l) => l.some((t) => CANARY.test(t)))) out.unshift("This function has no array on its stack, so the canary changes nothing.");
    }
    return out.join(" ");
}

const LOCAL: Record<string, string> = {
    "gcc.x64.linux": "x86_64-linux-gnu-gcc",
    "gcc.x86.linux": "x86_64-linux-gnu-gcc -m32",
    "gcc.arm64.linux": "aarch64-linux-gnu-gcc",
    "gcc.arm32.linux": "arm-linux-gnueabihf-gcc",
    "gcc.rv64.linux": "riscv64-linux-gnu-gcc",
    "gcc.x64.windows": "x86_64-w64-mingw32-gcc",
    "clang.x64.linux": "clang --target=x86_64-linux-gnu",
    "clang.x86.linux": "clang --target=i386-linux-gnu",
    "clang.arm64.linux": "clang --target=aarch64-linux-gnu",
    "clang.arm32.linux": "clang --target=arm-linux-gnueabihf",
};
/** The command that makes this build's object file on the owner's own computer. */
export const buildCommand = (all: readonly Compiler[], x: Build, file: string) =>
    `${LOCAL[`${x.c}.${x.a}.${x.o}`] ?? `clang ${compilerOf(all, x)?.flags ?? ""}`} ${flagsOf(x)} -c ${file}.c -o ${file}.o`;
