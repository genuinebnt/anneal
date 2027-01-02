// Registers, one instruction at a time: type a name, step through the program, and read the serial it makes.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { getPref, setPref } from "../../prefs";
import { toast } from "../../components/toasts";
import { asmLine, highlight } from "../code";
import { Left, Right } from "../icons";
import { calm } from "../morph";
import { useNarrow } from "../narrow";
import { scrollPage, sight } from "../sight";
import { PROGRAM, SOURCE, hex, printable, serial, trace, type Step } from "./cpu";

const REGISTERS = ["eax", "ecx", "edx"] as const;
const LINES = SOURCE.map((l) => highlight(l, "c").replace(/^<span class="hx-l">|\n<\/span>$/g, ""));
const ASM = PROGRAM.map((l) => asmLine(l.text));
const JUMPS = PROGRAM.flatMap((l, from) => (l.to === undefined ? [] : [{ from, to: l.to }]));
/** How many letters of a name fit in the strip over the code. */
const ROOM = 16;
const FAST = "security.stepper.fast";
/** What a step did, in a sentence. */
const said = (s: Step) => {
    const l = PROGRAM[s.pc]!;
    return l.did ? l.did[s.now.zf ? "zero" : "not"] : l.does!;
};

export function CpuBench() {
    const [name, setName] = useState("Alice");
    const [cut, setCut] = useState(false);
    const { bytes, steps } = useMemo(() => trace(name), [name]);
    const [k, setK] = useState(0);
    const [running, setRunning] = useState(false);
    const [fast, setFast] = useState(() => getPref(FAST, false));
    /** The line the keyboard is on, 0 for none. */
    const [pick, setPick] = useState(0);
    const src = useRef<HTMLPreElement>(null);
    const asm = useRef<HTMLPreElement>(null);
    const last = steps.length - 1;
    const step = steps[Math.min(k, last)]!;
    const line = PROGRAM[step.pc]!;
    const end = k >= last;

    useEffect(() => {
        if (!running || end) return;
        // slow leaves each sentence the time it takes to read, and is quicker once it has been read
        const text = said(step);
        const again = steps.findIndex((s) => said(s) === text) < k;
        const t = setTimeout(() => setK(k + 1), fast ? 170 : again ? 800 : 700 + 45 * text.length);
        return () => clearTimeout(t);
    }, [running, end, fast, k, step, steps]);
    useEffect(() => {
        if (end) setRunning(false);
    }, [end]);

    // the bar behind the line that runs moves from the last one, so the eye can follow it
    const light = (box: HTMLPreElement | null, i: number) => {
        const row = box?.querySelectorAll<HTMLElement>(":scope>span")[i];
        const bar = box?.querySelector<HTMLElement>(".hx-bar");
        if (!box || !row || !bar) return;
        bar.style.transform = `translateY(${row.offsetTop}px)`;
        bar.style.height = `${row.offsetHeight}px`;
        if (box.scrollHeight > box.clientHeight + 2) box.scrollTo({ top: Math.max(0, i - 2) * row.offsetHeight, behavior: calm() || running ? "instant" : "smooth" });
    };
    const place = () => {
        light(src.current, line.source!);
        light(asm.current, step.pc);
    };
    useLayoutEffect(place);
    useEffect(() => {
        const ro = new ResizeObserver(() => place());
        ro.observe(asm.current!);
        void document.fonts?.ready.then(() => asm.current && place());
        return () => ro.disconnect();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    useEffect(() => {
        if (pick) asm.current?.querySelector(`#pc${pick}`)?.scrollIntoView({ block: "nearest" });
    }, [pick]);

    const phone = useNarrow(720);
    const bench = useRef<HTMLDivElement>(null);
    /** On a phone Run and the steps stay at the bottom of the screen: pressing one brings up what they move, if it is out of sight. Where
     *  the whole machine has no room, that is the registers and the instructions over them. */
    const face = () => {
        const foot = bench.current!.querySelector<HTMLElement>(".hx-ctl")!;
        if (getComputedStyle(foot).position !== "sticky") return;
        const [top] = sight();
        const low = foot.getBoundingClientRect().top;
        const asm = bench.current!.querySelector("#ba")!.getBoundingClientRect();
        const regs = bench.current!.querySelector(".regs")!.getBoundingClientRect();
        if (asm.top >= top - 1 && regs.bottom <= low + 1) return;
        const head = bench.current!.getBoundingClientRect().top;
        scrollPage(regs.bottom - head <= low - top ? head - top : regs.bottom - low);
    };
    const go = (n: number) => {
        setRunning(false);
        setK(Math.max(0, Math.min(last, n)));
    };
    const runTo = (pc: number) => {
        let n = steps.findIndex((s, i) => i > k && s.pc === pc);
        if (n < 0) n = steps.findIndex((s) => s.pc === pc);
        if (n < 0) toast("in", "This name never reaches that line");
        else go(n);
    };
    const keys = (e: KeyboardEvent) => {
        const d = { ArrowDown: 1, ArrowUp: -1 }[e.key];
        if (d) {
            e.preventDefault();
            let i = (pick || step.pc) + d;
            while (PROGRAM[i] && !PROGRAM[i]!.does) i += d;
            if (PROGRAM[i]) setPick(i);
        } else if ((e.key === "Enter" || e.key === " ") && pick) {
            e.preventDefault();
            runTo(pick);
        }
    };
    const h = steps[last]!.now.eax;
    const long = bytes.length >= 4;
    const { now, before } = step;
    const at = bytes[now.i];
    /** The jump that just ran went to its target, not on to the next line. */
    const jumped = line.to !== undefined && steps[k + 1]?.pc === line.to;
    const sentence = <p className="hx-say" aria-live="polite">{running && fast ? <><small>Running fast</small><span>{at === undefined ? "The end of the name" : <>Letter {now.i + 1} of {bytes.length}: {printable(at) ? String.fromCharCode(at) : `byte ${hex(at, 2)}`}</>}</span></> : <><small>Step {k + 1}, just ran</small><span>{said(step)}</span>{end && <span className="res" aria-hidden="true">{serial(h)} <b className={long ? "g" : "w"}>{long ? "Registered" : "Wrong serial"}</b></span>}</>}</p>;
    return (
        <div
            ref={bench}
            className="hx-bench cpu"
            role="group"
            aria-label="Run the program one instruction at a time"
            onKeyDown={(e) => {
                const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
                if (!d || e.target instanceof HTMLInputElement) return;
                e.preventDefault();
                go(k + d);
            }}
        >
            <header>
                <h2>Run it yourself</h2>
                <label>Name<input className="hx-in2" id="nm" value={name} autoComplete="off" autoCapitalize="off" spellCheck={false} aria-describedby="nc" onChange={(e) => {
                    const letters = [...e.target.value];
                    setName(letters.slice(0, ROOM).join(""));
                    setCut(letters.length > ROOM);
                    setK(0);
                    setRunning(false);
                }} /></label>
                <p className="ncut" id="nc" role="status">{cut && `Only the first ${ROOM} letters are used.`}</p>
            </header>
            <div className="hx-name" id="bn" aria-hidden="true">
                {[...bytes, 0].map((c, i) => <i key={i} className={i === now.i ? "at" : i < now.i ? "past" : ""}>{c ? (printable(c) ? String.fromCharCode(c) : "·") : "end"}<small>{hex(c, 2)}</small></i>)}
            </div>
            <div className="hx-tri">
                <section className="src">
                    <h3>Source</h3>
                    <pre className="hx-code" id="bc" tabIndex={0} aria-label="C source" ref={src}>
                        <i className="hx-bar" />
                        {LINES.map((l, i) => <span key={i} className={i === line.source ? "hot" : undefined} dangerouslySetInnerHTML={{ __html: l }} />)}
                    </pre>
                    {!phone && sentence}
                    <div className="regs">
                        <h3>Registers</h3>
                        {REGISTERS.map((r) => (
                            <div key={r} className={`hx-reg${now[r] !== before[r] ? " ch" : ""}`} data-r={r}>
                                <b>{r}</b>
                                <span>{hex(now[r])}</span>
                                <span className="hx-bits" aria-hidden="true">
                                    {Array.from({ length: 32 }, (_, i) => {
                                        const on = (now[r] >>> (31 - i)) & 1;
                                        const flipped = on !== ((before[r] >>> (31 - i)) & 1);
                                        return <i key={`${i}${flipped ? k : ""}`} className={`${on ? "on" : ""}${flipped ? " fl" : ""}`} />;
                                    })}
                                </span>
                            </div>
                        ))}
                        <div className={`hx-reg${now.i !== before.i ? " ch" : ""}`} data-r="rdi">
                            <b>rdi</b><span>name{now.i > 0 && `+${now.i}`}</span>
                            <span className="rn">points at {at ? (printable(at) ? <code>{String.fromCharCode(at)}</code> : `byte ${hex(at, 2)}`) : "the end"}</span>
                        </div>
                        <div className={`hx-reg${now.zf !== before.zf ? " ch" : ""}`} data-r="zf">
                            <b>ZF</b><span>{now.zf === null ? "\u2013" : Number(now.zf)}</span>
                            <span className="rn">{now.zf === null ? "no test yet" : <><span className="lt">last test: </span>{now.zf ? "zero" : "not zero"}</>}</span>
                        </div>
                    </div>
                </section>
                <section className="asm">
                    <h3>Assembly<small>=&gt; runs next. Pick a line to run to it</small></h3>
                    <pre className="hx-code" id="ba" tabIndex={0} role="listbox" aria-label="Assembly. Up and down choose a line, Enter runs to it." aria-activedescendant={pick ? `pc${pick}` : undefined} ref={asm} onKeyDown={keys} onBlur={() => setPick(0)}>
                        <i className="hx-bar" role="presentation" />
                        {JUMPS.map((j, lane) => <i key={j.from} className={`hx-jl${j.to < j.from ? " up" : ""}${jumped && step.pc === j.from ? " on" : ""}`} role="presentation" style={{ "--a": Math.min(j.from, j.to), "--n": Math.abs(j.to - j.from), "--lane": lane } as CSSProperties} />)}
                        {PROGRAM.map((l, i) =>
                            l.does ? (
                                <span key={i} id={`pc${i}`} role="option" aria-selected={pick === i} data-pc={i} data-way={jumped && step.pc === i ? l.way : undefined} className={`${i === step.pc ? "hot" : ""}${pick === i ? " pk" : ""}${!end && steps[k + 1]!.pc === i ? " nx" : ""}`} onClick={() => (setPick(0), runTo(i))} dangerouslySetInnerHTML={{ __html: ASM[i]! }} />
                            ) : <span key={i} className="lb" role="presentation" dangerouslySetInnerHTML={{ __html: ASM[i]! }} />,
                        )}
                    </pre>
                </section>
            </div>
            <div className="hx-ctl">
                {phone && sentence}
                <button type="button" className="hx-btn" id="bp" onClick={() => (running ? setRunning(false) : (face(), setK(end ? 0 : k + 1), setRunning(true)))}>{running ? "Pause" : end ? "Run again" : "Run"}</button>
                <button type="button" className="hx-ib" aria-label="Step back" aria-disabled={k === 0} onClick={() => (face(), go(k - 1))}><Left /></button>
                <button type="button" className="hx-ib" aria-label="Step forward" aria-disabled={end} onClick={() => (face(), go(k + 1))}><Right /></button>
                <div className="hx-segm" role="group" aria-label="Speed of Run">
                    {[false, true].map((f) => <button key={String(f)} type="button" aria-pressed={fast === f} onClick={() => (setFast(f), setPref(FAST, f))}>{f ? "Fast" : "Slow"}</button>)}
                </div>
                <input type="range" id="bg" min={0} max={last} value={k} aria-label="Step" onChange={(e) => go(Number(e.target.value))} />
                <span id="bi">{k + 1} of {steps.length}</span>
            </div>
            <div className="hx-out" aria-live="polite">
                {end ? (
                    <>
                        <span>{hex(h)} ^ 0000c0de = <b>{serial(h)}</b></span>
                        <span>$ ./serial {/^\w+$/.test(name) ? name : `'${name}'`} {serial(h)}<br /><b className={long ? "g" : "w"}>{long ? "Registered" : "Wrong serial"}</b></span>
                        {!long && <span className="hx-sans">The number is right, but main also wants four letters.</span>}
                    </>
                ) : <span className="hx-sans">Run to the end to get the serial for this name.</span>}
            </div>
        </div>
    );
}
