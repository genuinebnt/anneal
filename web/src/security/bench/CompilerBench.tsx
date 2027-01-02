// The compiler bench: one piece of C, two builds of it side by side, and which instructions each line became. Most builds are
// recorded; your own code, other flags and Microsoft's compiler are built live on Compiler Explorer when you press Compile.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { ApiError, api, type SecBench, type SecListing } from "../../api";
import { toast } from "../../components/toasts";
import { asmLine, codeLines, esc, explorerLink, operands } from "../code";
import { Txt } from "../html";
import { Chevron, Out, Small, TickMark } from "../icons";
import { calm } from "../morph";
import { useNarrow } from "../narrow";
import { scrollPage, sight } from "../sight";
import { Lines, below, missing, spare, type Follow, type Row } from "./Lines";
import { ARCH, CC, OPT, OS, PAIRS, align, archs, became, buildCommand, compilerOf, decompiled, differs, flagsOf, full, hues, instructions, isInstruction, linesOf, optFlag, parts, recorded, letterOf, remake, same, say, short, side, systems, toDecompile, why, type Aligned, type Arch, type Before, type Build, type Cc, type Listing, type Opt, type Os, type Pair, type Recorded } from "./compare";

/** What a bench shows first. */
export interface Setup {
    /** The name its state is kept under. */
    id: string;
    program: string;
    pair: Pair;
    /** How many lines its C has, and how tall its assembly is on a phone: the room it takes until it has loaded. */
    size: [number, number];
    title: string;
    lead: string;
    /** Start with the pairs of lines covered, to guess first. */
    covered?: boolean;
}

/** The lines whose instructions are open, and those of them that were shown rather than matched. They count for the code they were matched
 *  in, `of`: another text has other lines under the same numbers. */
interface Matches {
    seen: number[];
    shown: number[];
    of: string;
}
const NONE: Matches = { seen: [], shown: [], of: "" };

interface State {
    program: string;
    /** Two, or three. */
    builds: Build[];
    views: ("asm" | "dec")[];
    /** The owner's versions of the programs, and whether theirs is the one shown. */
    own: Record<string, string>;
    mine: boolean;
    tab: number;
    open: boolean;
    covered: boolean;
    /** What was matched, for each program and each version of it: `swap`, `swap.own`. */
    matches: Record<string, Matches>;
    /** Versions that were cleared, kept until the next edit. */
    cleared: Record<string, string>;
    /** What a compiler took away from a build, by side, to give back. */
    before: Record<number, Before>;
    /** The program to go back to after the canary pair, which needs one with an array. */
    back: string;
}

const lead = (n: number) => `The same C through ${n > 2 ? "three" : "two"} builds. Choose a line to see what it became in each.`;
const MATCH = "Pick a line of C, then press an instruction it became.";
const KEY = "anneal.security.bench.";
const textOf = (s: State, r: Recorded) => (s.mine ? s.own[s.program] : undefined) ?? r.prog[s.program]!.c;
const version = (s: State) => `${s.program}${s.mine ? ".own" : ""}`;

function load(s: Setup, r: Recorded): State {
    const first: State = { program: s.program, builds: PAIRS[s.pair].of.map((x) => ({ ...x })), views: ["asm", "asm", "asm"], own: {}, cleared: {}, mine: false, before: {}, tab: 0, open: false, covered: !!s.covered, matches: {}, back: "" };
    try {
        // before, one list was kept, for the code on the page
        const { seen, shown, ...stored } = JSON.parse(localStorage.getItem(KEY + s.id) ?? "{}") as Partial<State & Matches>;
        const kept = { ...first, ...stored };
        if (!(kept.program in r.prog)) return first;
        return seen?.length && !stored.matches ? { ...kept, matches: { [version(kept)]: { seen, shown: shown ?? [], of: textOf(kept, r) } } } : kept;
    } catch {
        return first;
    }
}

/** `end`: what to do once every line is matched, beside doing it again. */
/** `end`: the way on once every line is done; `again` when some of them were shown, so matching them again comes first. */
type End = (again: boolean) => ReactNode;

export function CompilerBench({ setup, end }: { setup: Setup; end?: End }) {
    const q = useQuery({ queryKey: ["security-bench"], queryFn: api.securityBench, staleTime: Infinity });
    return (
        <div id="cmp">
            {q.data ? <Compare key={setup.id} setup={setup} data={q.data} end={end} /> : (
                <div className="hx-bench cmp" role="group" aria-label={setup.title}>
                    <header><h2>{setup.title}</h2><p className="cld"><Txt>{setup.lead}</Txt></p></header>
                    {q.isError ? (
                        <div className="hx-empty" style={{ padding: "24px 20px" }}>
                            <p>The compiler output did not load. Check the connection, then try again.</p>
                            <button type="button" className="hx-btn" onClick={() => void q.refetch()}>Try again</button>
                        </div>
                    ) : (
                        <div className={`hx-bg${setup.size[0] < 10 ? " bes" : ""}`} role="status" aria-label="Loading" style={{ "--ln": setup.size[0], "--ph": `${setup.size[1]}px` } as CSSProperties}>
                            <div className="tln"><i className="hx-sk" /><i className="hx-sk" /></div>
                            <div className="sr"><i className="hx-sk" /></div>
                            <div className="pa"><i className="hx-sk" /></div>
                            <div className="pa"><i className="hx-sk" /></div>
                        </div>
                    )}
                </div>
            )}
        </div>
    );
}

/** The last listings that were compiled live, kept on this device, so that coming back to your version sends nothing anew. */
const BUILT = "anneal.security.built";
interface Built {
    /** What was sent: the compiler, its flags and the code. */
    of: string;
    at: number;
    listing: SecListing;
}
function built(): Built[] {
    try {
        const l = JSON.parse(localStorage.getItem(BUILT) ?? "[]") as unknown;
        return Array.isArray(l) ? (l as Built[]) : [];
    } catch {
        return [];
    }
}
function keepBuilt(b: Built) {
    try {
        localStorage.setItem(BUILT, JSON.stringify([b, ...built().filter((x) => x.of !== b.of)].slice(0, 6)));
    } catch {
        // without storage it is compiled again
    }
}

/** A build on Compiler Explorer. Nothing is sent until `refetch`, which is the Compile button. */
function useLive(source: string, x: Build, data: SecBench) {
    const k = compilerOf(data.compilers, x);
    const flags = flagsOf(x, k?.flags);
    const of = JSON.stringify([k?.id, flags, source]);
    // looked up once for each build, not on every key that is typed elsewhere on the page
    const last = useMemo(() => built().find((b) => b.of === of), [of]);
    return useQuery({
        queryKey: ["security-compile", k?.id, flags, source],
        queryFn: async () => {
            const listing = await api.securityCompile({ compiler: k!.id, flags, source });
            if (listing.ok) keepBuilt({ of, at: Date.now(), listing });
            return listing;
        },
        initialData: last?.listing,
        initialDataUpdatedAt: last?.at,
        enabled: false,
        retry: false,
        staleTime: Infinity,
        gcTime: Infinity,
    });
}

/** How wide the C is beside its two builds, when its longest line fits there and leaves each of them enough; 0 when it goes above them.
 *  `longest`: how many letters the longest instruction has, undefined while a build is missing, which changes nothing. While the C is being
 *  edited the column keeps its width, and the C goes above for good once a line outgrows it. */
function useBeside(bench: RefObject<HTMLElement | null>, code: string, covered: boolean, edit: boolean, longest: number | undefined): number {
    const held = useRef<number | null>(null);
    const before = useRef(0);
    if (longest !== undefined && !edit) before.current = longest;
    const [width, setWidth] = useState(0);
    const [letter, setLetter] = useState(7.8);
    useLayoutEffect(() => {
        const e = bench.current!;
        const ro = new ResizeObserver(() => setWidth(e.clientWidth));
        // how wide a letter is depends on the font, which can arrive after the page
        const measure = () => {
            const ctx = document.createElement("canvas").getContext("2d");
            const lines = e.querySelector(".hx-lines, .ced");
            if (!ctx || !lines) return;
            ctx.font = `13px ${getComputedStyle(lines).fontFamily}`;
            setLetter(ctx.measureText("0".repeat(50)).width / 50 || 7.8);
        };
        setWidth(e.clientWidth);
        measure();
        ro.observe(e);
        document.fonts.addEventListener("loadingdone", measure);
        return () => {
            ro.disconnect();
            document.fonts.removeEventListener("loadingdone", measure);
        };
    }, [bench]);
    // the line numbers and the space around them take 64, and 10 more with room for the marks of what was matched
    const need = Math.ceil(Math.max(...code.split("\n").map((l) => l.length)) * letter) + (covered ? 74 : 64);
    // beside an instruction 62: its line of C and the space around it
    const room = Math.max(320, Math.ceil(before.current * letter) + 62);
    const fits = (w: number) => (width - w >= 2 * room ? w : 0);
    const own = fits(Math.max(need, Math.round(width / 3)));
    useLayoutEffect(() => {
        if (!edit) held.current = null;
        else if (width && (held.current === null || need > held.current)) held.current = held.current === null ? own : 0;
    });
    if (!edit || held.current === null) return own;
    return need > held.current ? 0 : fits(held.current);
}

/** An instruction with the operands that differ underlined, and the letter a byte is compared with beside it. */
function instruction(t: string, d: "only" | boolean[] | undefined, open: boolean): string {
    const letter = open ? letterOf(t) : null;
    const note = letter ? `<em class="h-c">  '${esc(letter)}'</em>` : "";
    if (!Array.isArray(d) || !isInstruction(t)) return asmLine(t) + note;
    const m = t.match(/^(\s*\S+\s*)(.*)$/)!;
    return asmLine(m[1]!) + parts(m[2]!).map((o, i) => (d[i] ? `<u>${operands(o)}</u>` : operands(o))).join(", ") + note;
}

/** What came of the last press on a covered instruction (`id`): the line it is from, or that a line of C has to be chosen first. Or the
 *  chosen line was shown without a guess. */
type Guess = { from: number; id: string } | "first" | "shown" | "next" | null;

function Compare({ setup, data, end }: { setup: Setup; data: SecBench; end: End | undefined }) {
    const r = data.recorded;
    const all = data.compilers;
    const [s, setS] = useState(() => load(setup, r));
    const [edit, setEdit] = useState(false);
    const [pin, setPin] = useState({ line: 0, from: "" });
    const [answer, setAnswer] = useState<Guess>(null);
    /** How often an instruction was pressed while no line was asked about. */
    const [nudge, setNudge] = useState(0);
    const [hover, setHover] = useState({ line: 0, from: "" });
    const phone = useNarrow(720);
    const text = useRef<HTMLTextAreaElement>(null);
    const shift = useRef(0);
    const editButton = useRef<HTMLButtonElement>(null);
    const row = useRef<HTMLDivElement>(null);
    const set = (part: Partial<State>) => setS((o) => ({ ...o, ...part }));
    useEffect(() => {
        try {
            localStorage.setItem(KEY + setup.id, JSON.stringify(s));
        } catch {
            // storage can be refused; the bench then starts over with the page
        }
    }, [s, setup.id]);

    const p = s.builds;
    const original = r.prog[s.program]!.c;
    const code = textOf(s, r);
    const matches = s.matches[version(s)];
    const { seen, shown } = matches?.of === code ? matches : NONE;
    const match = (now: Omit<Matches, "of">) => setS((o) => ({ ...o, matches: { ...o.matches, [version(o)]: { ...now, of: textOf(o, r) } } }));
    const again = () => (unpin(), match(NONE));
    const sides = p.map((_, i) => i);
    // hooks are never called a varying number of times: with two builds the third asks for the second again
    const live = [useLive(code, p[0]!, data), useLive(code, p[1]!, data), useLive(code, p[2] ?? p[1]!, data)] as const;
    const kept = p.map((x) => (s.mine ? undefined : recorded(r, s.program, x)));
    const lists = sides.map((i): Listing | undefined => {
        const l: SecListing | undefined = live[i]!.data;
        return kept[i] ?? (l?.ok ? [l.lines, l.from] : undefined);
    });
    /** What each build last became, to compare with while the code does not compile. */
    const good = useRef(new Map<string, Listing>());
    const buildKey = (i: number) => `${s.program} ${JSON.stringify(p[i])}`;
    useEffect(() => {
        lists.forEach((l, i) => l && good.current.set(buildKey(i), l));
    });
    const [left, right, third] = lists;
    // a line of C keeps its colour whatever it is compiled with: the colours are given out per program, not per pair of builds
    const colours = useMemo(() => hues(s.mine ? code.split("\n").map((t, i) => (t.trim() ? i + 1 : 0)) : linesOf(r, s.program)), [s.mine, s.program, s.mine ? code : "", r]); // eslint-disable-line react-hooks/exhaustive-deps
    /** The lines that became instructions in a build on the page. */
    const used = useMemo(() => [...new Set([left, right, third].flatMap((l) => (l ? l[1] : [])))].filter(Boolean).sort((a, b) => a - b), [left, right, third]);
    const aligned = useMemo(() => (p.length === 2 && left && right && p[0]!.a === p[1]!.a && !same(p[0]!, p[1]!) ? align(left[0], right[0]) : null), [left, right, p]);
    const hue = (line: number): CSSProperties | undefined => (colours.has(line) ? ({ "--c": `oklch(var(--tpl) var(--tpc) ${colours.get(line)})` } as CSSProperties) : undefined);
    const open = (line: number) => !s.covered || seen.includes(line);
    const follow: Follow = { lit: pin.line || (open(hover.line) ? hover.line : 0), pinned: pin.line, from: pin.line ? pin.from : hover.from, shift };

    /** In the editor no line can be chosen, so the matching waits. */
    const paused = s.covered && edit;
    /** A line whose instructions are still to be found. */
    const asks = (line: number) => !open(line) && used.includes(line);

    const unpin = () => (setAnswer(null), setPin({ line: 0, from: "" }));
    const next = (after: number) => used.find((l) => l > after && asks(l)) ?? used.find((l) => l !== after && asks(l));
    const seek = (line: number) => {
        setAnswer(null);
        setPin({ line, from: "source" });
        if (!line) return;
        // what to do next stands below the code, over the builds
        if (phone) return void requestAnimationFrame(come);
        // the instructions to choose from come up as far as the line lets them, and a line that was scrolled past comes back
        const row = bench.current!.querySelector<HTMLElement>(`.csrc [data-c="${line}"]`)!;
        const code = row.closest<HTMLElement>(".hx-lines")!;
        if (row.offsetTop < code.scrollTop || row.offsetTop + row.offsetHeight > code.scrollTop + code.clientHeight) code.scrollTop = row.offsetTop - code.clientHeight / 2;
        const lists = [...bench.current!.querySelectorAll<HTMLElement>(".cpane .hx-lines[role=listbox]")].filter((b) => b.offsetParent);
        scrollPage(Math.min(Math.max(0, ...lists.map((b) => below(b, 12))), row.getBoundingClientRect().top - sight()[0] - 12));
    };
    const reveal = (line: number, given: boolean) => match({ seen: [...seen, line], shown: given ? [...shown, line] : shown.filter((l) => l !== line) });
    /** Gives the line away. Its instructions can be anywhere in a long list, which on a phone scrolls with the page. On a wide page each
     *  list turns to them by itself, and the page moves as far as they need to come over its end. */
    const show = () => {
        if (!phone) {
            const all = [...bench.current!.querySelectorAll<HTMLElement>(".cpane .hx-lines[role=listbox]")].filter((b) => b.offsetParent);
            shift.current = Math.min(Math.max(0, ...all.map((b) => missing(b, pin.line))), ...all.map((b) => spare(b, pin.line)));
            scrollPage(shift.current);
        }
        setAnswer("shown");
        reveal(pin.line, true);
        if (phone) follows(s.tab);
    };
    /** Brings the first instruction of the chosen line in a build under the strip that stays in sight. */
    const follows = (i: number) => requestAnimationFrame(() => {
        const row = bench.current?.querySelector(`#p${i} .hx-lines .cl[data-c="${pin.line}"]`);
        if (!row) return;
        if (!phone) return row.scrollIntoView({ block: "nearest" });
        const r = row.getBoundingClientRect();
        // where the strip stands once it sticks: its own place is a frame late when the build above changes its length
        const under = sight()[0] + strip.current!.offsetHeight;
        if (r.top < under || r.bottom > sight()[1]) scrollPage(r.top - under - 48);
    });
    /** On a narrow page one build is shown at a time: the other one opens at the same line of C. */
    const turn = (i: number) => {
        set({ tab: i });
        if (pin.line && open(pin.line)) follows(i);
    };
    const choose = (from: string) => (line: number, keep: boolean, id: string) => {
        // the arrows pass over what is open without leaving the line that is being matched
        if (from !== "source" && keep && asks(pin.line)) return;
        if (from !== "source" && asks(line)) {
            if (!asks(pin.line)) {
                setAnswer(pin.line ? "next" : "first");
                setNudge(nudge + 1);
                return void (phone && requestAnimationFrame(come));
            }
            setAnswer({ from: line, id });
            return void (line === pin.line && reveal(line, false));
        }
        const to = !keep && pin.line === line ? 0 : line;
        if (from === "source" && asks(to)) return seek(to);
        setAnswer(null);
        // the builds can stand below the window: the page comes up as far as the chosen line lets it
        if (to && from === "source" && !phone) {
            const at = bench.current!.querySelector(`.csrc [data-c="${to}"]`)!.getBoundingClientRect().top;
            const need = Math.max(0, ...[...bench.current!.querySelectorAll<HTMLElement>(".cpane .hx-lines[role=listbox]")].map((b) => missing(b, to)));
            shift.current = Math.max(0, Math.min(need, at - sight()[0] - 12));
            scrollPage(shift.current);
        }
        setPin({ line: to, from });
    };
    const point = (from: string) => (line: number) => {
        if (hover.line !== line || hover.from !== from) setHover({ line, from });
    };
    // on top of whatever the build is by then: flags that were just typed arrive a moment later
    const build = (i: number, part: Partial<Build>) => setS((o) => {
        const [x, before] = remake(all, o.builds[i]!, part, o.before[i]);
        return { ...o, builds: o.builds.map((y, j) => (i === j ? x : y)), before: { ...o.before, [i]: before } };
    });
    const view = (i: number, v: "asm" | "dec") => set({ views: s.views.map((x, j) => (i === j ? v : x)) });

    const pair = (k: Pair) => {
        const next: Partial<State> = { builds: PAIRS[k].of.map((x) => ({ ...x })), before: {}, tab: Math.min(s.tab, PAIRS[k].of.length - 1) };
        if (k === "can" && !s.mine && s.program !== "greet") Object.assign(next, { back: s.program, program: "greet" });
        else if (k !== "can" && s.back) Object.assign(next, { back: "", ...(s.program === "greet" && !s.mine ? { program: s.back } : {}) });
        // the chosen line stays as long as the code does: what it becomes in the next builds is the question
        if (next.program) (setEdit(false), unpin());
        else if (pin.line) setPin({ line: pin.line, from: "source" });
        set(next);
    };
    useLayoutEffect(() => {
        const on = row.current?.querySelector<HTMLElement>("[aria-pressed=true]");
        if (on && row.current!.scrollWidth > row.current!.clientWidth) row.current!.scrollLeft = on.offsetLeft - row.current!.offsetLeft - 16;
    }, [p]);

    const write = (t: string) => {
        const own = { ...s.own };
        const cleared = { ...s.cleared };
        if (t === original) delete own[s.program];
        else {
            own[s.program] = t;
            delete cleared[s.program];
        }
        setS((o) => ({ ...o, own, cleared: t === original ? o.cleared : cleared, mine: t !== original }));
    };
    /** Puts other code in the editor the way typing would, so the browser's own undo takes it back. */
    const replace = (t: string) => {
        const e = text.current;
        if (!e) return write(t);
        e.focus({ preventScroll: true });
        e.select();
        if (!document.execCommand("insertText", false, t)) write(t);
        e.setSelectionRange(0, 0);
    };
    const clear = () => {
        set({ cleared: { ...s.cleared, [s.program]: code } });
        replace(original);
    };
    /** The coloured code and the field over it are one wide sheet, so neither can slide from the other; the box around them follows the caret. */
    const caret = () => {
        const e = text.current;
        if (!e) return;
        const sheet = e.parentElement!;
        const box = sheet.parentElement!;
        const until = e.value.slice(0, e.selectionDirection === "backward" ? e.selectionStart : e.selectionEnd);
        const column = until.length - until.lastIndexOf("\n") - 1;
        const x = column ? spot(sheet.querySelector("pre")!, until.length - 1).right - sheet.getBoundingClientRect().left : 0;
        if (x < box.scrollLeft + 20) box.scrollLeft = Math.max(0, x - 40);
        else if (x > box.scrollLeft + box.clientWidth - 14) box.scrollLeft = x - box.clientWidth + 40;
        // the line above and the one below stay in sight with it
        const field = e.closest<HTMLElement>(".ced")!;
        const row = parseFloat(getComputedStyle(field).lineHeight);
        const y = (until.split("\n").length - 1) * row;
        field.scrollTop = Math.max(Math.min(field.scrollTop, Math.max(0, y - row)), y + 2 * row + 16 - field.clientHeight);
    };
    /** Whether the editor has more lines above and below what it shows. */
    const [hides, setHides] = useState("");
    const edges = () => {
        const b = text.current?.closest(".ced");
        if (b) setHides(`${b.scrollTop > 4 ? " up" : ""}${b.scrollHeight - b.scrollTop - b.clientHeight > 4 ? " dn" : ""}`);
    };
    useLayoutEffect(edges);
    /** Enter keeps the indent and goes one level deeper after a brace, and a closing brace comes back out. Undo takes it back like typing. */
    const indents = (e: KeyboardEvent<HTMLTextAreaElement>) => {
        const t = e.currentTarget;
        const [from, to] = [t.selectionStart, t.selectionEnd];
        const line = t.value.slice(t.value.lastIndexOf("\n", from - 1) + 1, from);
        const indent = line.match(/^[ \t]*/)![0];
        const level = " ".repeat(Math.min(...t.value.split("\n").map((l) => l.search(/[^ ]/)).filter((n) => n > 1), 4));
        const type = (words: string) => (e.preventDefault(), document.execCommand("insertText", false, words));
        if (e.key === "Enter") {
            const deeper = /\{\s*$/.test(line);
            const closes = deeper && t.value[to] === "}";
            if (!indent && !deeper) return;
            type(`\n${indent}${deeper ? level : ""}${closes ? `\n${indent}` : ""}`);
            if (closes) t.setSelectionRange(from + 1 + indent.length + level.length, from + 1 + indent.length + level.length);
        } else if (e.key === "}" && from === to && line && line === indent && line.endsWith(level)) {
            t.setSelectionRange(from - level.length, from);
            type("}");
        }
    };
    const gone = s.mine ? undefined : s.cleared[s.program];
    const bring = gone !== undefined && <button type="button" className="hx-lk" id="cb" onClick={() => (unpin(), replace(gone), text.current || editButton.current?.focus({ preventScroll: true }))}>Bring back your version</button>;
    const startEdit = () => {
        unpin();
        if (!edit && s.own[s.program] !== undefined) set({ mine: true });
        setEdit(!edit);
    };
    /** The same from the line that says what comes next, where the other button can be out of sight. */
    const finish = () => {
        startEdit();
        requestAnimationFrame(() => bench.current?.querySelector<HTMLElement>(".csrc .hx-lines")?.focus({ preventScroll: true }));
    };
    useEffect(() => {
        if (edit) text.current?.focus({ preventScroll: true });
    }, [edit]);

    const source = useMemo(() => codeLines(code), [code]);
    const plain = code.split("\n");
    /** Until something is built, no line of C became anything. */
    const some = lists.some(Boolean);
    const sourceRows = useMemo(
        (): Row[] => source.map((html, i) => ({ id: `cs${i + 1}`, line: i + 1, mark: i + 1, html: html || " ", live: some && !!plain[i]!.trim(), tinted: used.includes(i + 1), extra: s.covered && seen.includes(i + 1) ? shown.includes(i + 1) ? " given" : " got" : "" })),
        // eslint-disable-next-line react-hooks/exhaustive-deps
        [source, used, s.covered, seen, shown, some],
    );
    const waiting = sides.filter((i) => !lists[i] && !live[i]!.data);
    const busy = waiting.some((i) => live[i]!.isFetching);
    /** It takes long enough to offer a way out. */
    const [long, setLong] = useState(false);
    useEffect(() => {
        setLong(false);
        if (!busy) return;
        const t = setTimeout(() => setLong(true), 4000);
        return () => clearTimeout(t);
    }, [busy]);
    const qc = useQueryClient();
    const halted = useRef(false);
    /** How the last compile went, for who does not see the builds change. */
    const [told, setTold] = useState<"" | "Compiling" | "Compiled" | "Stopped">("");
    const builds = JSON.stringify(p);
    useEffect(() => {
        setTold((t) => (t === "Compiling" ? t : ""));
    }, [code, builds]);
    const since = useRef(0);
    const halt = () => {
        halted.current = true;
        void qc.cancelQueries({ queryKey: ["security-compile"] });
    };
    /** Where Compile was pressed: a side, or -1 for the button over the code. */
    const pressed = useRef<number | null>(null);
    const compile = (at: number | null = null) => {
        // what is being compiled is shown, and not that it has no decompiled view
        set({ views: s.views.map((v, i) => (p[i] && (at === null || at < 0 || at === i) && (s.mine || !decompiled(r, s.program, p[i]!)) ? "asm" : v)) });
        if (!waiting.length) return;
        pressed.current = at;
        if (busy) return;
        setTold("Compiling");
        since.current = Date.now();
        waiting.forEach((i) => void live[i]!.refetch());
    };
    const bench = useRef<HTMLDivElement>(null);
    /** How tall the text over the switch is: it goes under the header while the switch stays, and the names of the builds stand under it. */
    const strip = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const e = strip.current!;
        const ro = new ResizeObserver(() => e.parentElement!.style.setProperty("--cdh", `${(e.firstElementChild as HTMLElement).offsetHeight}px`));
        ro.observe(e.firstElementChild!);
        return () => ro.disconnect();
    }, []);
    /** The build whose pickers were just opened by hand: they come over the dock as far as the button lets them. */
    const opened = useRef<number | null>(null);
    useEffect(() => {
        const pane = opened.current === null ? null : bench.current!.querySelector(`#p${opened.current}`);
        opened.current = null;
        if (!pane || !s.open) return;
        const [top, low] = sight();
        const under = top + (phone ? strip.current!.offsetHeight : 0);
        scrollPage(Math.min(Math.max(0, pane.querySelector(".ccf")!.getBoundingClientRect().bottom - low + 8), pane.querySelector(".cbt")!.getBoundingClientRect().top - under - 8));
    }, [s.open]); // eslint-disable-line react-hooks/exhaustive-deps
    const longest = lists.every(Boolean) ? Math.max(...lists.map((l, i) => (s.views[i] === "dec" ? 0 : Math.max(0, ...l![0].map((t) => t.length))))) : undefined;
    const beside = useBeside(bench, code, setup.covered ?? false, edit, longest);
    // when another build sends the C above the builds or back, the pickers stay where they were pressed
    const was = useRef({ beside, at: 0 });
    useLayoutEffect(() => {
        const at = bench.current!.querySelector("#p0")!.getBoundingClientRect().top + scrollY;
        if (!!was.current.beside !== !!beside && s.open && !phone) scrollBy({ top: at - was.current.at, behavior: "instant" });
        was.current = { beside, at };
    });
    /** What the compiler answered can come below the fold: it is brought between the header and the dock. */
    const come = () => {
        const said = bench.current?.querySelector<HTMLElement>(".csay:is([role=status],:has([role=alert]))");
        const e = said ?? bench.current?.querySelector<HTMLElement>(".hx-cd");
        if (!e) return;
        const [top, low] = sight();
        const r = e.getBoundingClientRect();
        // a complaint stays with the code above it, a listing starts the screen
        if (said || phone) return void scrollPage(said ? Math.min(Math.max(0, r.bottom - low + 20), r.top - top - 12) : r.top - top);
        // on a wide page only as far as the first instructions
        const out = [...bench.current!.querySelectorAll<HTMLElement>(".cout")].find((x) => x.offsetParent)?.getBoundingClientRect();
        if (out) scrollPage(Math.max(0, Math.min(out.top + Math.min(out.height, 220) - low, r.top - top)));
    };
    // the lists have read it by now: children come before their parent
    useEffect(() => {
        shift.current = 0;
    });
    // the button has nothing left to do once there is something to read: the keyboard goes on from there
    useEffect(() => {
        if (pressed.current === null || busy) return;
        const at = pressed.current;
        pressed.current = null;
        // nothing came that would have to be brought into sight
        if (at < 0 && !halted.current) come();
        // what went wrong is said where it is shown
        setTold(halted.current ? "Stopped" : waiting.length || sides.some((i) => !lists[i]) ? "" : "Compiled");
        halted.current = false;
        const held = document.activeElement;
        if (held && held !== document.body && !held.matches(":disabled")) return;
        const find = (q: string) => [...(bench.current?.querySelectorAll<HTMLElement>(q) ?? [])].find((e) => e.offsetParent);
        // on a wide page the code is still in sight, on a phone the page has moved on to the answer
        (find(at < 0 ? ".ccp" : `#p${at} .cno .hx-btn`) ?? (at >= 0 ? undefined : phone ? (find(".csay .cer button") ?? find(".csay .cer")) : text.current) ?? find(`#p${at < 0 ? s.tab : at} .cvw [aria-pressed=true]`) ?? find(`#p${at < 0 ? s.tab : at} .cbt`))?.focus({ preventScroll: true });
    }, [busy, waiting.length]); // eslint-disable-line react-hooks/exhaustive-deps
    // more than one side to compile: one button for them all, over the code
    const central = data.live && waiting.length > 1;
    const name = `Compile ${waiting.length > 2 ? "all three" : "both"}`;
    const lost = central && !busy ? waiting.map((i) => live[i]!.error).find(Boolean) : undefined;
    // the same complaint from every side is said once, under the code
    const bad = sides.map((i) => (lists[i] || !live[i]!.data || live[i]!.data!.ok ? null : live[i]!.data!.messages.trim()));
    const complaint = bad.every((t) => t !== null && t === bad[0]) ? bad[0] || "The compiler gave no reason." : undefined;
    /** What the button over the code says; `went` stands in its place once it is done, until the code changes again. */
    const send = central ? (busy ? (long ? "Stop" : "Compiling…") : name) : null;
    const went = !central && edit && s.mine && data.live && !waiting.length ? !bad.some((t) => t !== null) : null;
    const broken = sides.filter((i) => bad[i] !== null);
    const outcome = went ? "Compiled" : broken.length === sides.length ? "Does not compile" : broken.length === 1 ? `${short(p, broken[0]!)} does not compile` : `${broken.length} of ${sides.length} do not compile`;
    /** The lines of your version that a compiler complains about, and a way to get there. */
    const wrong = new Set(edit ? bad.flatMap((t) => (t ? [...t.matchAll(PLACE)].filter((m) => /^:? (fatal )?error/.test(t.slice(m.index + m[0].length))).map((m) => Number(m[1] ?? m[3])) : [])) : []);
    const goTo = edit ? (line: number, column: number) => {
        const e = text.current;
        if (!e) return;
        const at = plain.slice(0, line - 1).reduce((n, l) => n + l.length + 1, 0) + Math.min(column - 1, plain[line - 1]?.length ?? 0);
        e.focus({ preventScroll: true });
        e.setSelectionRange(at, at);
        caret();
        e.closest(".ced")!.querySelector(`[data-n="${line}"]`)?.scrollIntoView({ block: "nearest" });
    } : undefined;

    /** What to do with the lines; until something is built, what has to come first. */
    const task = some ? undefined : `${data.live ? (waiting.length > 1 ? name : "Compile it") : "It has to be compiled"} to ${s.covered ? "match" : "see what became of"} the lines${s.mine ? " of your version" : ""}.`;

    /** What a build became before the code was changed, while nothing newer can be shown. */
    const old = (i: number) => (complaint || central ? good.current.get(buildKey(i)) : undefined);
    /** The code this bench was made for, in the builds it was made for. */
    const asked = s.program === setup.program && !s.mine && PAIRS[setup.pair].of.length === p.length && PAIRS[setup.pair].of.every((x, i) => same(x, p[i]!));
    const { title } = setup;
    /** Escape closes the pickers it is pressed in, and lets go of the chosen line anywhere else. */
    const escape = (e: KeyboardEvent<HTMLElement>) => {
        if (e.key !== "Escape") return;
        const pane = s.open && (e.target as Element).closest<HTMLElement>(".cbt,.ccf")?.closest(".cpane");
        if (!pane && !pin.line) return;
        e.stopPropagation();
        if (!pane) return unpin();
        set({ open: false });
        pane.querySelector<HTMLElement>(".cbt")?.focus({ preventScroll: true });
    };

    return (
        <div className="hx-bench cmp" role="group" aria-label={title} data-tab={s.tab} data-n={p.length} data-bad={complaint ? "" : undefined} data-covers={setup.covered ? "" : undefined} data-beside={p.length === 2 && beside ? "" : undefined} style={{ "--cw": `${beside || 0}px` } as CSSProperties} ref={bench} onPointerLeave={() => setHover({ line: 0, from: "" })} onKeyDown={escape}>
            <header>
                <h2>{title}</h2>
                <p className="cld"><Txt>{task ?? ((s.covered ? s.program === setup.program && !s.mine : asked && !setup.covered) ? setup.lead : s.covered ? MATCH : lead(p.length))}</Txt></p>
            </header>
            <div className="hx-cmpb">
                <div className="hx-cmpt">
                    <label>
                        Code
                        <span className="hx-sel">
                            <select
                                value={s.mine ? `${s.program}.own` : s.program}
                                onChange={(e) => {
                                    const [program, own] = e.target.value.split(".");
                                    unpin();
                                    setEdit(false);
                                    set({ program: program!, mine: !!own, back: "" });
                                }}
                            >
                                {Object.entries(r.prog).flatMap(([k, v]) => [
                                    <option key={k} value={k}>{v.t}</option>,
                                    ...(s.own[k] !== undefined ? [<option key={`${k}.own`} value={`${k}.own`}>{v.t}, your version</option>] : []),
                                ])}
                            </select>
                            <Chevron />
                        </span>
                    </label>
                    <div className="hx-prs" role="group" aria-label="Compare" ref={row}>
                        {(Object.keys(PAIRS) as Pair[]).map((k) => <button key={k} type="button" className="hx-tp" aria-pressed={PAIRS[k].of.length === p.length && PAIRS[k].of.every((x, i) => same(x, p[i]!))} onClick={() => pair(k)}>{PAIRS[k].name}</button>)}
                    </div>
                </div>
                <div className="hx-cmpg">
                    <section className="csrc" aria-label="C source">
                        <div className="bar">
                            <b>C</b>
                            <span>
                                <span className="vh" role="status">{told === "Compiled" ? "The compiler is done" : told}{told === "Stopped" && s.mine && ". Your code is kept."}</span>
                                {send && busy && long && <span className="cwt cwr" aria-hidden="true">Compiling… <Seconds since={since.current} /></span>}
                                {send && <button type="button" className={`hx-btn ccp${busy && long ? " hx-quiet" : ""}`} aria-disabled={(busy && !long) || undefined} aria-label={busy && long ? "Stop compiling" : undefined} onClick={() => (busy ? long && halt() : compile(-1))}>{send}</button>}
                                {went !== null && <span className={`cwt${went ? " ok" : ""}`}>{went ? <TickMark /> : <Small />}{outcome}</span>}
                                {setup.covered && !edit && lists.some(Boolean) && <button type="button" className="hx-copy" onClick={() => (unpin(), set({ covered: !s.covered }), !s.covered && used.every((l) => seen.includes(l)) && match(NONE))}>{s.covered ? "Show all" : "Cover again"}</button>}
                                <Copy text={code} />
                                <button type="button" className="hx-copy" ref={editButton} onClick={startEdit}>{edit ? "Done" : "Edit"}</button>
                            </span>
                        </div>
                        <div id="cs">
                            {edit ? (
                                <>
                                    <div className={`cew${hides}`}><div className="ced" onScroll={edges}>
                                        <pre className="cgt" aria-hidden="true">{plain.map((_, i) => <span key={i} data-n={i + 1} className={wrong.has(i + 1) ? "bad" : undefined}>{i + 1}{"\n"}</span>)}</pre>
                                        <div><div>
                                            <pre aria-hidden="true" dangerouslySetInnerHTML={{ __html: `${source.join("\n")}\n` }} />
                                            <textarea ref={text} value={code} wrap="off" spellCheck={false} autoCapitalize="off" autoComplete="off" autoCorrect="off" aria-label="C source, your version" onChange={(e) => write(e.target.value)} onSelect={caret} onKeyDown={(e) => {
                                                if (e.nativeEvent.isComposing) return;
                                                if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return e.altKey || e.ctrlKey || e.metaKey ? undefined : indents(e);
                                                e.preventDefault();
                                                if (data.live) compile(-1);
                                            }} />
                                        </div></div>
                                    </div></div>
                                    {s.mine ? <button type="button" className="hx-lk" id="cr" onClick={clear}>Start over from the original</button> : bring}
                                </>
                            ) : (
                                <>
                                    <Lines name="source" label={some ? "C source. Up and down choose a line." : "C source"} rows={sourceRows} hue={hue} follow={follow} onPin={choose("source")} onHover={point("source")} under={phone && lists.some(Boolean) && !asks(pin.line) && !answer ? <Answer key={pin.line} line={pin.line} builds={p} lists={lists} aligned={aligned} hue={hue(pin.line)} /> : undefined} />
                                    {s.mine && <button type="button" className="hx-lk" id="cm" onClick={() => (unpin(), set({ mine: false }), editButton.current?.focus({ preventScroll: true }))}>See the original</button>}
                                    {bring}
                                </>
                            )}
                        </div>
                        {central && <p className="csay">{lost ? <span role="alert">{reason(lost)}</span> : <>{told === "Stopped" && <><b>Stopped.</b>{s.mine && " Your code is kept."} </>}{name} sends your C and the flags to Compiler Explorer, a public website.{edit && <span className="key"> <kbd>{/mac|iphone|ipad/i.test(navigator.platform) ? "⌘" : "Ctrl"}</kbd> <kbd>Enter</kbd> does it too.</span>}</>}</p>}
                        {complaint && <div className="csay" role="status"><b className={went === null ? undefined : "vh"}>It does not compile</b><Complaint text={complaint} goTo={goTo} /></div>}
                    </section>
                    {/* while lines are matched, what to find and how the last guess went stay in sight over the instructions */}
                    {/* and where one build is shown at a time, the switch between them always */}
                    <div className="hx-cdw" ref={strip}>
                        <div className={`hx-cd${s.covered && (pin.line || answer) ? " on" : ""}`}><div><Tell s={s} seen={seen} shown={shown} r={r} pin={pin.line} lists={lists} aligned={aligned} lines={used} code={plain} answer={answer} asks={asks(pin.line)} paused={paused} left={next(pin.line)} nudge={nudge} end={end?.(shown.some((l) => used.includes(l)))} onNext={seek} onShow={show} onAgain={again} onDone={finish} /></div></div>
                        <div className="hx-segm ctab" role="group" aria-label="Build to show">
                            {sides.map((i) => <button key={i} type="button" aria-pressed={s.tab === i} onClick={() => turn(i)}>{short(p, i)}</button>)}
                        </div>
                    </div>
                    {sides.map((i) => {
                        const x = p[i]!;
                        const list = lists[i];
                        const dec = s.mine ? undefined : decompiled(r, s.program, x);
                        const where = side(i, p.length);
                        const back = <button type="button" className="hx-btn hx-quiet" onClick={(e) => (view(i, "asm"), e.currentTarget.closest(".cpane")?.querySelector<HTMLElement>(".cvw button")?.focus({ preventScroll: true }))}>Back to the assembly</button>;
                        return (
                            <section key={i} className={`cpane${s.open ? " opn" : ""}`} id={`p${i}`} aria-label={`Build on the ${where}`}>
                                <button type="button" className="cbt" aria-expanded={s.open} aria-controls={`cf${i}`} onClick={() => ((opened.current = i), set({ open: !s.open }))}>
                                    <span className="vh">{capital(where)} build: </span><b>{whole(full(x))}</b><span>{s.open ? "Done" : "Change builds"}<Chevron /></span>
                                </button>
                                <div className="ccf" id={`cf${i}`}>
                                    <Choice name={`Compiler, ${where}`} value={x.c} of={Object.entries(CC)} onChange={(c) => build(i, { c: c as Cc })} />
                                    <Choice name={`Processor, ${where}`} value={x.a} of={archs(all, x).map((a) => [a, ARCH[a]])} onChange={(a) => build(i, { a: a as Arch })} />
                                    <Choice name={`System, ${where}`} value={x.o} of={systems(all, x).map((o) => [o, OS[o]])} onChange={(o) => build(i, { o: o as Os })} />
                                    <Choice name={`Optimisation, ${where}`} value={x.l} of={Object.entries(OPT).map(([l, t]) => [l, t.replace(/^\S+(?=,)/, optFlag({ ...x, l: l as Opt }))])} onChange={(l) => build(i, { l: l as Opt })} />
                                    <Flags name={`More flags, ${where}`} value={x.x} onChange={(f) => build(i, { x: f })} onSend={() => data.live && compile(central ? -1 : i)} />
                                    <button type="button" className="hx-tp" aria-pressed={x.g} onClick={() => build(i, { g: !x.g })}>Stack canary<span className="vh">, {where}</span></button>
                                </div>
                                <div className="bar">
                                    <div className="cvw" role="group" aria-label={`View, ${where}`}>
                                        <button type="button" aria-pressed={s.views[i] === "asm"} onClick={() => view(i, "asm")}>Assembly<span className="vh">, {where}</span></button>
                                        <button type="button" aria-pressed={s.views[i] === "dec"} onClick={() => view(i, "dec")}>Decompiled<span className="vh">, {where}</span></button>
                                    </div>
                                    {(s.views[i] === "dec" ? dec : list) && <Copy text={s.views[i] === "dec" ? dec! : list![0].join("\n")} label={`Copy the ${where} side`} />}
                                    {s.views[i] === "asm" && !list && old(i) && <span className="cold">{busy ? "Compiling…" : "Last that compiled"}</span>}
                                </div>
                                {/* comes out from under the bar once that has scrolled away: which build this column is */}
                                <div className="cnm" aria-hidden="true">{short(p, i)}</div>
                                <div className="cout">
                                    {s.views[i] === "dec" ? (
                                        dec ? <Decompiled code={dec} label={`Decompiled, ${where}`} /> : (
                                            s.mine ? <div className="cno">
                                                <p><b>Your version has no decompiled view</b></p>
                                                <p>Only the original code was recorded. Dogbolt decompiles a program you built yourself: it is linked under the bench.</p>
                                                <div className="hx-row">
                                                    {back}
                                                    <button type="button" className="hx-lk" onClick={(e) => { const pane = e.currentTarget.closest(".cpane"); unpin(); setEdit(false); set({ mine: false }); pane?.querySelector<HTMLElement>(".cvw [aria-pressed=true]")?.focus({ preventScroll: true }); }}>See the original</button>
                                                </div>
                                            </div> : <div className="cno">
                                                <p><b>No decompiled view of this build</b></p>
                                                <p>Only some builds were recorded. To see one decompiled, {toDecompile(r, s.program, x)}.</p>
                                                {back}
                                            </div>
                                        )
                                    ) : list ? (
                                        <Assembly name={`r${i}`} label={`Assembly, ${where}. Up and down follow the instructions.${s.covered && !paused ? " Enter matches one with the chosen line." : ""}`} list={list} marks={aligned?.near ? aligned.marks[i as 0 | 1] : undefined} open={open} covered={s.covered} paused={paused} seen={seen} wrong={answer && typeof answer === "object" && asks(answer.from) ? answer.id : undefined} hue={hue} follow={follow} onPin={choose(`r${i}`)} onHover={point(`r${i}`)} />
                                    ) : (
                                        <Ask q={live[i]!} x={x} data={data} code={code} central={central ? name : undefined} said={!!complaint} last={old(i)} goTo={goTo} compile={() => compile(i)} halt={long ? halt : undefined} since={since.current} stopped={told === "Stopped"} mine={s.mine} />
                                    )}
                                </div>
                                <p className="cft">
                                    {s.views[i] === "dec" && dec && pin.line > 0 && <span className="cfd">Decompiled code isn't tied to lines. <button type="button" className="hx-lk" onClick={(e) => (view(i, "asm"), e.currentTarget.closest(".cpane")?.querySelector<HTMLElement>(".cvw button")?.focus({ preventScroll: true }))}>Open the assembly</button> to follow line {pin.line}.</span>}
                                    {s.views[i] === "dec" ? dec && `Decompiled by ${r.dec.by}. ` : list && `${instructions(list)} ${count(instructions(list))}. `}
                                    {(s.views[i] === "dec" ? dec : kept[i]) && `Recorded with ${CC[x.c]} ${r.ver[x.c]}${x.o === "macos" ? ", using Clang's macOS target" : ""}.`}
                                    {s.views[i] === "asm" && !list && old(i) && `${instructions(old(i)!)} ${count(instructions(old(i)!))}, from the last code that compiled.`}
                                    {s.views[i] === "asm" && !kept[i] && list && `Compiled ${live[i]!.isFetchedAfterMount ? "live" : "earlier"} with ${compilerOf(all, x)?.name}.`}
                                </p>
                            </section>
                        );
                    })}
                </div>
                <Foot s={s} r={r} data={data} code={code} kept={kept} />
            </div>
        </div>
    );
}

function Choice({ name, value, of, onChange }: { name: string; value: string; of: [string, string][]; onChange: (v: string) => void }) {
    return (
        <label>
            <span className="vh">{name}</span>
            <span className="hx-sel"><select value={value} onChange={(e) => onChange(e.target.value)}>{of.map(([k, v]) => <option key={k} value={k}>{v}</option>)}</select><Chevron /></span>
        </label>
    );
}

/** Typed flags take effect a moment after the last key, so half a flag is never a build. Enter takes them at once and compiles. */
function Flags({ name, value, onChange, onSend }: { name: string; value: string; onChange: (v: string) => void; onSend: () => void }) {
    const [text, setText] = useState(value);
    const [send, setSend] = useState(false);
    useEffect(() => {
        if (!send || text !== value) return;
        setSend(false);
        // after the effects of the page around it: until then the query still has the flags of before
        queueMicrotask(onSend);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [send, text, value]);
    useEffect(() => {
        setText(value);
    }, [value]);
    useEffect(() => {
        if (text === value) return;
        const t = setTimeout(() => onChange(text), 250);
        return () => clearTimeout(t);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [text, value]);
    return <label className="cfl"><span className="vh">{name}</span><input value={text} maxLength={200} placeholder="More flags" autoCapitalize="off" autoComplete="off" spellCheck={false} enterKeyHint="go" onChange={(e) => (setSend(false), setText(e.target.value))} onKeyDown={(e) => {
        if (e.key !== "Enter" || e.repeat) return;
        e.preventDefault();
        if (text !== value) onChange(text);
        setSend(true);
    }} /></label>;
}

function Copy({ text, label }: { text: string; label?: string }) {
    const [said, setSaid] = useState(false);
    useEffect(() => {
        if (!said) return;
        const t = setTimeout(() => setSaid(false), 1500);
        return () => clearTimeout(t);
    }, [said]);
    const copy = () => navigator.clipboard.writeText(text).then(() => setSaid(true), () => toast("er", "Copying is blocked here", "Select the text and copy it yourself."));
    return <button type="button" className="hx-copy" aria-label={said ? undefined : label} aria-live="polite" onClick={copy}>{said ? "Copied" : "Copy"}</button>;
}

function rowsOf(name: string, list: Listing, marks: Aligned["marks"][number] | undefined, open: (line: number) => boolean, wrong?: string, paused = false): Row[] {
    return list[0].map((l, n) => {
        const line = list[1][n] ?? 0;
        const ok = open(line);
        const id = `${name}-${n}`;
        // a wrong guess says on the spot which line it is from
        return { id, line, mark: line ? (ok ? line : id === wrong ? <b className="no">{line}</b> : !paused && <span aria-label="covered">?</span>) : "", html: instruction(l, marks?.get(n), ok), live: line > 0 && (ok || !paused), asks: line > 0 && !ok && !paused, tinted: line > 0 && ok, extra: marks?.get(n) === "only" ? " hx-add" : "" };
    });
}

function Assembly({ name, label, list, marks, open, covered, paused, seen, wrong, ...rest }: { name: string; label: string; list: Listing; marks: Aligned["marks"][number] | undefined; open: (line: number) => boolean; covered: boolean; paused: boolean; seen: number[]; wrong: string | undefined } & Pick<Parameters<typeof Lines>[0], "hue" | "follow" | "onPin" | "onHover">) {
    // eslint-disable-next-line react-hooks/exhaustive-deps
    const rows = useMemo(() => rowsOf(name, list, marks, open, wrong, paused), [name, list, marks, covered, paused, seen, wrong]);
    return <Lines name={name} label={label} rows={rows} marks={!!marks} {...rest} />;
}

function Decompiled({ code, label }: { code: string; label: string }) {
    const lines = useMemo(() => codeLines(code), [code]);
    const box = useRef<HTMLDivElement>(null);
    const [edge, setEdge] = useState("");
    const measure = () => {
        const b = box.current!;
        setEdge(`${b.scrollWidth - b.scrollLeft - b.clientWidth > 4 ? " mx" : ""}${b.scrollHeight - b.scrollTop - b.clientHeight > 12 ? " my" : ""}`);
    };
    useLayoutEffect(() => {
        measure();
        const ro = new ResizeObserver(measure);
        ro.observe(box.current!);
        return () => ro.disconnect();
    }, [lines]);
    return <div className={`hx-lines dec${edge}`} tabIndex={0} role="region" aria-label={label} ref={box} onScroll={measure}>{lines.map((l, n) => <div key={n} className="cl"><i>{n + 1}</i><code dangerouslySetInnerHTML={{ __html: l || " " }} /></div>)}</div>;
}

/** On a phone the instructions of the chosen line open right under it. */
function Answer({ line, builds, lists, aligned, hue }: { line: number; builds: readonly Build[]; lists: readonly (Listing | undefined)[]; aligned: Aligned | null; hue: CSSProperties | undefined }) {
    const box = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const b = box.current!;
        b.style.width = `${b.parentElement!.clientWidth}px`;
        // as much of the answer as fits, and never at the cost of the line it answers
        const [top, low] = sight();
        const line = b.previousElementSibling!.getBoundingClientRect().top;
        scrollPage(Math.max(Math.min(0, line - top - 8), Math.min(b.getBoundingClientRect().bottom - low + 8, line - top - 8)));
        if (!calm()) b.animate([{ opacity: 0, transform: "translateY(-4px)" }, { opacity: 1, transform: "none" }], { duration: 150, easing: "ease-out" });
    }, []);
    return (
        <div className="ans" aria-hidden="true" style={hue} ref={box}>
            {lists.map((l, i) => (
                <div key={i}>
                    <b>{short(builds, i)}</b>
                    {!l ? <span>Not compiled</span> : became(l, line) ? (
                        <div className="ar">{rowsOf("a", l, aligned?.near ? aligned.marks[i as 0 | 1] : undefined, () => true).filter((r) => r.line === line).map((r) => <div key={r.id} className={`cl u${r.extra}`} style={hue}><i>{r.mark}</i><code dangerouslySetInnerHTML={{ __html: r.html }} /></div>)}</div>
                    ) : <span>None of its own</span>}
                </div>
            ))}
        </div>
    );
}

/** An answer without a sentence of ours comes from something between here and Anneal, and no answer at all from nobody: neither is
 *  about Compiler Explorer, whose failures Anneal puts in words itself. */
const reason = (e: Error | null) => (e?.name === "TimeoutError" ? "No answer after 30 seconds. Your code is kept. Try again in a moment." : e instanceof ApiError && e.status === 429 ? "That was a lot of builds at once. Wait a minute, then try again." : e instanceof ApiError && e.code !== "unknown" ? e.message : "Anneal could not be reached. Your code is kept. Try again in a moment.");

/** Where a letter of a text stands in the window. */
function spot(of: HTMLElement, at: number): DOMRect {
    const walk = document.createTreeWalker(of, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    for (let n = walk.nextNode() as Text | null; n; n = walk.nextNode() as Text | null) {
        if (at < n.length) {
            range.setStart(n, at);
            range.setEnd(n, at + 1);
            break;
        }
        at -= n.length;
    }
    return range.getBoundingClientRect();
}

/** Where a compiler says the trouble is: `<source>:3:7` from GCC and Clang, `<source>(3)` or `(3,7)` from Microsoft's. */
const PLACE = /<source>(?::(\d+)(?::(\d+))?|\((\d+)(?:,(\d+))?\))/g;
type GoTo = (line: number, column: number) => void;
/** What a compiler complains about. While the code is being edited its places lead there. */
function Complaint({ text, goTo }: { text: string; goTo?: GoTo }) {
    if (!goTo) return <pre className="cer" tabIndex={0}>{text}</pre>;
    const out: ReactNode[] = [];
    let at = 0;
    for (const m of text.matchAll(PLACE)) {
        const [line, column] = [Number(m[1] ?? m[3]), Number(m[2] ?? m[4] ?? 1)];
        out.push(text.slice(at, m.index), <button key={m.index} type="button" className="hx-lk" aria-label={`Go to line ${line}, column ${column}`} onClick={() => goTo(line, column)}>{m[0]}</button>);
        at = m.index + m[0].length;
    }
    return <pre className="cer" tabIndex={0}>{out}{text.slice(at)}</pre>;
}

/** A build that is not recorded: what would be sent where, and the button that sends it, unless one over the code does (`central`). */
function Ask({ q, x, data, code, central, said, last, goTo, compile, halt, since, stopped, mine }: { q: ReturnType<typeof useLive>; x: Build; data: SecBench; code: string; central: string | undefined; said: boolean; last: Listing | undefined; goTo: GoTo | undefined; compile: () => void; halt: (() => void) | undefined; since: number; stopped: boolean; mine: boolean }) {
    const k = compilerOf(data.compilers, x)!;
    const flags = flagsOf(x, k.flags);
    const link = <a className={`hx-btn${data.live ? " hx-quiet" : ""}`} href={explorerLink(code, [{ id: k.id, options: flags }])} target="_blank" rel="noopener">Open in Compiler Explorer<Out /></a>;
    // the message under the code is for every build
    // what there was before stays until there is something new to compare it with
    if (last && (said || central))
        return (
            <div className="hx-lines old" tabIndex={0} role="region" aria-label="From the last code that compiled">{last![0].map((l, n) => <div key={n} className="cl"><i /><code dangerouslySetInnerHTML={{ __html: instruction(l, undefined, false) }} /></div>)}</div>
        );
    if (said) return <div className="cno">Nothing to show until it compiles.</div>;
    if (q.data && !q.data.ok)
        return (
            <div className="cno" role="status">
                <p><b>It does not compile</b></p>
                <Complaint text={q.data.messages.trim() || "The compiler gave no reason."} goTo={goTo} />
                {link}
            </div>
        );
    const failed = q.isError && !q.isFetching;
    return (
        <div className="cno" role="status">
            <p><b>{k.name}</b><code>{whole(flags)}</code></p>
            {failed && !central && <p className="cer">{reason(q.error)}</p>}
            {stopped && !central && <p><b>Stopped.</b>{mine && " Your code is kept."}</p>}
            {central && q.isFetching ? <p>Compiling…{halt && " This takes longer than usual."}</p> : central ? (
                <p>{mine ? "Your own code" : "This build"} is not recorded here. Press {central} over the code to see what it becomes.</p>
            ) : data.live ? (
                <>
                    <p>{mine ? "Your own code is" : x.c === "msvc" ? "Microsoft's compiler is" : "These flags are"} not recorded here. Compile sends your C and these flags to Compiler Explorer, a public website.</p>
                    {q.isFetching && halt && <p>Compiling… <Seconds since={since} /> This takes longer than usual.</p>}
                    <button type="button" className="hx-btn" disabled={q.isFetching && !halt} onClick={q.isFetching ? halt : compile}>{q.isFetching ? (halt ? "Stop compiling" : "Compiling…") : failed ? "Try again" : "Compile"}</button>
                </>
            ) : (
                <><p>This build is not recorded here, and live compiling is turned off on this server.</p>{link}</>
            )}
        </div>
    );
}

/** How long it has taken, counted on. A screen reader is not told every second. */
function Seconds({ since }: { since: number }) {
    const passed = () => Math.max(0, Math.round((Date.now() - since) / 1000));
    const [n, setN] = useState(passed);
    useEffect(() => {
        const t = setInterval(() => setN(passed()), 1000);
        return () => clearInterval(t);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [since]);
    return <span className="nb" aria-hidden="true">{n} s</span>;
}

/** A flag never breaks after its hyphen. */
const whole = (t: string) => t.split(/(-\S+)/).map((w, j) => (j % 2 ? <span key={j} className="nb">{w}</span> : w));
const capital = (t: string) => t && t[0]!.toUpperCase() + t.slice(1);
const count = (n: number) => `instruction${n === 1 ? "" : "s"}`;

/** What the sides say about the chosen line, or about the whole function. */
function Tell({ s, seen: found, shown, r, pin, lists, aligned, lines, code, answer, asks, paused, left, nudge, end, onNext, onShow, onAgain, onDone }: {
    s: State;
    /** What was matched in this code, and what of it was shown. */
    seen: number[];
    shown: number[];
    r: Recorded;
    pin: number;
    lists: readonly (Listing | undefined)[];
    aligned: Aligned | null;
    lines: number[];
    code: string[];
    answer: Guess;
    /** The chosen line's instructions are still to be found. */
    asks: boolean;
    paused: boolean;
    /** The line to match after this one. */
    left: number | undefined;
    nudge: number;
    end: ReactNode;
    onNext: (line: number) => void;
    onShow: () => void;
    onAgain: () => void;
    onDone: () => void;
}) {
    const p = s.builds;
    const there = lists.flatMap((l, i) => (l ? [{ l, i }] : []));
    let head: ReactNode = null;
    let more: ReactNode = null;
    /** What to press next. One button whatever it says, so the keyboard stays on it from line to line. */
    let press: [string, () => void] | null = null;
    const how = answer ? "Press another." : "Press an instruction it became.";
    const foot = useRef<HTMLParagraphElement>(null);
    const pressed = useRef(false);
    useEffect(() => {
        // after the last line it is gone, and what comes next takes the keyboard
        if (pressed.current && document.activeElement === document.body) foot.current?.querySelector<HTMLElement>("button,a")?.focus({ preventScroll: true });
        pressed.current = false;
    });
    const seen = lines.filter((l) => found.includes(l));
    const given = seen.filter((l) => shown.includes(l)).length;
    /** How the matching went so far; empty before the first line. */
    const score = seen.length ? `You matched ${seen.length - given} of ${lines.length} line${lines.length === 1 ? "" : "s"}.${given ? ` ${given} ${given === 1 ? "was" : "were"} shown.` : ""}` : "";
    const repeat = <button type="button" className={given && end ? "hx-btn cag" : "hx-lk"} onClick={onAgain}>Match them again</button>;
    const last = given ? <>{repeat} {end}</> : <>{end} {repeat}</>;
    /** `At -O0: 12 instructions. At -O2: 3.` */
    const counts = (of: (l: Listing) => number, of2 = there) => of2.map(({ l, i }, k) => <span key={i}>{whole(capital(say(p, i)))}: <b>{of(l)}</b>{k === 0 && ` ${count(of(l))}`}. </span>);
    if (!there.length) head = s.mine ? "This is your version. It is kept on this device." : null;
    else if (pin && asks) {
        head = (
            <>
                {answer && typeof answer === "object" && <strong className="no">No, that one came from line {answer.from}. </strong>}
                <strong>Line {pin}</strong> <code>{code[pin - 1]!.trim()}</code> <span className="how">{how}</span>
            </>
        );
        press = ["Show this line", onShow];
    } else if (pin && answer === "next" && left) {
        head = <><strong>{lines.includes(pin) ? `Line ${pin} is done.` : `Line ${pin} became nothing.`}</strong> Choose another line of C, or press Next line.</>;
        press = ["Next line", () => onNext(left)];
    } else if (pin) {
        const n = there.map(({ l }) => became(l, pin));
        const gone = n.indexOf(0);
        if (n.every((x) => !x)) head = `Line ${pin} has no instructions of its own in ${there.length > 2 ? "any of these builds" : there.length > 1 ? "either build" : "this build"}.`;
        else {
            const right = s.covered && answer && typeof answer === "object" && answer.from === pin;
            head = <>{right && <strong className="yes">Right. </strong>}<strong>Line {pin}.</strong> {counts((l) => became(l, pin), there.filter(({ i }) => s.views[i] === "asm"))}</>;
            if (gone >= 0) more = `No instruction carries this line's number ${say(p, there[gone]!.i)}. The compiler merged it into other lines or dropped it.`;
        }
        if (s.covered) more = <>{more}{more && " "}{!left && <>{score} {last}</>}</>;
        if (s.covered && left && !paused) press = ["Next line", () => onNext(left)];
    } else if (paused) head = <button type="button" className="hx-lk" onClick={onDone}>Done editing, match its lines</button>;
    else if (s.covered) {
        head = answer === "first" ? "Choose a line of C first, then press an instruction it became." : score || `${lines.length === 1 ? "One line" : `${lines.length} lines`} to match.`;
        if (!left && score) more = last;
    } else if (p.length === 2 && same(p[0]!, p[1]!)) head = "Both sides are the same build. Change one of them.";
    else {
        const marked = aligned?.near && (aligned.changed > 0 || aligned.only[0] > 0 || aligned.only[1] > 0);
        head = counts(instructions);
        more = (
            <>
                <Txt>{why(p, lists, aligned)}</Txt>
                {marked && <span className="ckey">{(aligned.only[0] > 0 || aligned.only[1] > 0) && <><b>+</b> is only on that side.</>}{aligned.changed > 0 && <> <u>Underlined</u> parts differ.</>}</span>}
            </>
        );
    }
    return (
        <>
            <p role="status" className={asks ? "ask" : undefined}>{head}</p>
            {(more || press || s.back) && <p ref={foot}>{s.back && <>Switched to <b>{r.prog[s.program]!.t}</b>, because <code>{s.back}</code> has no array to protect. </>}{more}{more && press && " "}{press && <>{s.covered && seen.length > 0 && <span className="csc">{seen.length} of {lines.length} </span>}{asks && <span className="cho" aria-hidden="true">{how}</span>}<button type="button" className="hx-lk" onClick={() => ((pressed.current = true), press![1]())}>{answer === "next" ? <span key={nudge} className="cnu">{press[0]}</span> : press[0]}</button></>}</p>}
        </>
    );
}

function Foot({ s, r, data, code, kept }: { s: State; r: Recorded; data: SecBench; code: string; kept: readonly (Listing | undefined)[] }) {
    const p = s.builds;
    const all = data.compilers;
    const names = [...new Set(p.map((x) => compilerOf(all, x)?.name))].join(" and ");
    const old = [...new Set(p.filter((_, i) => kept[i]).map((x) => `${CC[x.c]} ${r.ver[x.c]}`))].join(" and ");
    // Dogbolt needs a file, so the command follows the side shown, unless only Microsoft's compiler could build it
    const i = p[s.tab]?.c !== "msvc" ? s.tab : p.findIndex((x) => x.c !== "msvc");
    const file = s.mine ? "mine" : s.program;
    const command = i >= 0 ? buildCommand(all, p[i]!, file) : "";
    return (
        <footer>
            <div className="cgo">
                <a className="hx-btn hx-quiet" href={explorerLink(code, p.map((x) => ({ id: compilerOf(all, x)!.id, options: flagsOf(x, compilerOf(all, x)!.flags) })))} target="_blank" rel="noopener">Open {p.length > 2 ? "all three" : "both"} in Compiler Explorer<Out /></a>
                <span>It opens with {names}.{old && ` That is newer than the ${old} recorded here, so the output may differ.`}</span>
            </div>
            <details className="hx-hint dog">
                <summary>Compare 13 decompilers on Dogbolt<Chevron /></summary>
                <div>
                    <p><b>Dogbolt keeps every file you upload</b> and shares it with the makers of the decompilers. It takes files under 2 MB. Send only programs you may share, never private work or malware samples. Nothing is sent from here.</p>
                    {command && (
                        <div>
                            <p>Save the C above as <code>{file}.c</code> and build it {differs(p).length ? whole(say(p, i)) : ""}. Then drop <code>{file}.o</code> on their page.</p>
                            <div className="hx-cmd"><pre tabIndex={0}>{command.split(" ").map((w, j) => <Fragment key={j}>{j > 0 && " "}<span className="nb">{w}</span></Fragment>)}</pre><Copy text={command} /></div>
                        </div>
                    )}
                    <a className="hx-btn hx-quiet" href="https://dogbolt.org/" target="_blank" rel="noopener">Open Dogbolt<Out /></a>
                </div>
            </details>
        </footer>
    );
}
