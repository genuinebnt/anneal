// A hex editor over the read-only data of `lock`. Change bytes, run the program, see what it prints.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { Txt } from "../html";
import { scrollPage, sight } from "../sight";
import { hex, printable } from "./cpu";
import { BASE, BYTES, REGIONS, runLock } from "./hexdata";

const shown = (c: number) => (c === 32 || printable(c) ? String.fromCharCode(c) : ".");
const region = (i: number) => REGIONS.find(([a, b]) => i >= a && i < b);

/** The bytes as they were left, kept on this device like the compiler bench's own version. */
const KEY = "anneal.security.hex.lock";
function kept(): readonly number[] {
    try {
        const t = localStorage.getItem(KEY) ?? "";
        if (new RegExp(`^[0-9a-f]{${BYTES.length * 2}}$`).test(t)) return t.match(/../g)!.map((h) => parseInt(h, 16));
    } catch {
        // storage is off: start from the real bytes
    }
    return BYTES;
}
/** What one step changed: each byte's place and what it was. Reset changes many at once. */
type Change = [at: number, was: number][];
/** What the changed bytes were before, oldest first, so Undo goes on after a reload. */
function keptPast(): Change[] {
    const now = kept();
    try {
        const t = JSON.parse(localStorage.getItem(`${KEY}.past`) ?? "") as unknown;
        // a step used to be a single byte, kept without the list around it
        const l = Array.isArray(t) ? t.map((e) => (Array.isArray(e) && typeof e[0] === "number" ? [e] : e)) : [];
        if (l.length && l.every((c) => Array.isArray(c) && c.length && c.every((e) => Array.isArray(e) && BYTES[e[0]] !== undefined && Number.isInteger(e[1]) && e[1] >= 0 && e[1] < 256))) return l as Change[];
    } catch {
        // kept without its order, or not at all: back to the real bytes one by one
    }
    return BYTES.flatMap((v, i): Change[] => (v === now[i] ? [] : [[[i, v]]]));
}

/** `onOpen`: the lock was opened with its real password. */
export function HexBench({ onOpen }: { onOpen?: () => void }) {
    const box = useRef<HTMLDivElement>(null);
    const out = useRef<HTMLDivElement>(null);
    const [bytes, setBytes] = useState<readonly number[]>(kept);
    const [cur, setCur] = useState(0x2e);
    /** The first digit of a byte that is half typed. */
    const [half, setHalf] = useState("");
    const [past, setPast] = useState(keptPast);
    /** Why what was typed into Hex or Letter is not a byte. */
    const [bad, setBad] = useState("");
    // a wrong one, so the first run after the change says what the lesson is about: the program prints what the bytes tell it to
    const [password, setPassword] = useState("nope1234");
    const [run, setRun] = useState<{ password: string; prints: string; why: [string, number, string]; ok: boolean; of: readonly number[] } | null>(null);
    const [wide, setWide] = useState(true);
    /** Set when the next drawing should put the focus on the chosen byte. */
    const focus = useRef(false);

    useLayoutEffect(() => {
        const look = () => setWide(box.current!.clientWidth >= 640);
        look();
        const ro = new ResizeObserver(look);
        ro.observe(box.current!);
        return () => ro.disconnect();
    }, []);
    useEffect(() => {
        if (focus.current) box.current?.querySelector<HTMLElement>(`[data-h="${cur}"]`)?.focus({ preventScroll: true });
        focus.current = false;
    });

    const n = wide ? 16 : 8;
    /** What was printed came from other bytes than these. */
    const old = !!run && run.of.some((v, i) => v !== bytes[i]);
    const changed = bytes.filter((v, i) => v !== BYTES[i]).length;
    const write = (m: readonly number[], before: Change[]) => {
        setBytes(m);
        setPast(before);
        try {
            if (m.every((v, i) => v === BYTES[i])) localStorage.removeItem(KEY);
            else localStorage.setItem(KEY, m.map((v) => hex(v, 2)).join(""));
            if (before.length) localStorage.setItem(`${KEY}.past`, JSON.stringify(before));
            else localStorage.removeItem(`${KEY}.past`);
        } catch {
            // not kept
        }
    };
    const select = (i: number) => {
        const to = Math.max(0, Math.min(bytes.length - 1, i));
        // the byte that is chosen already draws nothing new, so the focus can't wait for a drawing
        if (to === cur) box.current?.querySelector<HTMLElement>(`[data-h="${to}"]`)?.focus({ preventScroll: true });
        else focus.current = true;
        setHalf("");
        setCur(to);
    };
    /** Puts a byte at the cursor and moves on. */
    const put = (v: number) => {
        if (bytes[cur] !== v) write(bytes.map((x, i) => (i === cur ? v : x)), [...past, [[cur, bytes[cur]!]] as Change].slice(-500));
        setHalf("");
        setCur(Math.min(bytes.length - 1, cur + 1));
    };
    const undo = () => {
        const last = past.at(-1);
        if (!last) return;
        const was = new Map(last);
        write(bytes.map((x, i) => was.get(i) ?? x), past.slice(0, -1));
        setHalf("");
        setCur(last[0]![0]);
    };
    const reset = () => {
        if (!changed) return;
        setHalf("");
        write(BYTES, [...past, bytes.flatMap((v, i): Change => (v === BYTES[i] ? [] : [[i, v]]))].slice(-500));
    };
    const keys = (e: KeyboardEvent) => {
        const move = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -n, ArrowDown: n }[e.key];
        const command = e.metaKey || e.ctrlKey;
        if (move) select(cur + move);
        else if ((e.key === "Backspace" || e.key === "Escape") && half) setHalf("");
        else if (e.key.toLowerCase() === "z" && command && !e.shiftKey) {
            focus.current = past.length > 0;
            undo();
        } else if (/^[0-9a-f]$/i.test(e.key) && !command && !e.altKey) {
            if (half) {
                focus.current = true;
                put(parseInt(half + e.key, 16));
            } else setHalf(e.key.toLowerCase());
        } else return;
        e.preventDefault();
        e.stopPropagation();
    };
    const rows = Array.from({ length: Math.ceil(bytes.length / n) }, (_, r) => bytes.slice(r * n, r * n + n).map((v, j) => ({ v, i: r * n + j })));
    return (
        <div className="hx-bench" role="group" aria-label="Hex editor: the program's read-only data" ref={box}>
            <header>
                <h2>The program's read-only data</h2>
                <p><Txt>These are the real bytes of `lock`, built with GCC. Change some, then run the program and see what it prints.</Txt></p>
            </header>
            <div className="hx-key">{REGIONS.map(([a, , c, name]) => <button key={a} type="button" style={{ "--t": `var(--${c})` } as CSSProperties} onClick={() => select(a)}><i />{name}</button>)}</div>
            <div className="hx-hex" role="group" aria-label="Bytes of the program" onKeyDown={keys}>
                {rows.map((row) => (
                    <div key={row[0]!.i} className="hx-hl" style={{ "--n": n } as CSSProperties}>
                        <i>{hex(BASE + row[0]!.i, 4)}</i>
                        <div>
                            {row.map(({ v, i }) => {
                                const g = region(i);
                                return <button key={i} type="button" data-h={i} className={`hx-hx${v !== BYTES[i] ? " ed" : ""}${i === cur ? " sel" : ""}`} style={g && ({ "--t": `var(--${g[2]})` } as CSSProperties)} tabIndex={i === cur ? 0 : -1} aria-label={`Byte ${hex(BASE + i, 4)}, ${hex(v, 2)}`} onClick={() => select(i)}>{i === cur && half ? `${half}_` : hex(v, 2)}</button>;
                            })}
                        </div>
                        <div className="hx-asc" aria-hidden="true">{row.map(({ v, i }) => <span key={i} className={`${i === cur ? "sel" : ""}${v !== BYTES[i] ? " ed" : ""}`}>{shown(v)}</span>)}</div>
                    </div>
                ))}
            </div>
            <div className="hx-dec" onFocus={(e) => e.target instanceof HTMLInputElement && e.target.select()}>
                <div>Address<b>{hex(BASE + cur, 4)}</b></div>
                <div>Decimal<b>{bytes[cur]}</b></div>
                <div className="bn">Binary<b>{bytes[cur]!.toString(2).padStart(8, "0")}</b></div>
                <Cell at={cur} name="Hex" value={hex(bytes[cur]!, 2)} length={2} only={/[^0-9a-f]/gi} no={() => "Hex digits are 0 to 9 and a to f."} say={setBad} read={(t) => (/^[0-9a-f]{2}$/i.test(t) ? parseInt(t, 16) : null)} put={put} />
                <Cell at={cur} name="Letter" value={printable(bytes[cur]!) ? String.fromCharCode(bytes[cur]!) : ""} length={1} no={(t) => (t.charCodeAt(0) > 126 ? `${t} is more than one byte. Use a plain letter.` : "That is not a letter.")} say={setBad} read={(t) => (t.charCodeAt(0) > 31 && t.charCodeAt(0) < 127 ? t.charCodeAt(0) : null)} put={put} />
                <div className="ed">
                    {/* in the same place, so nothing below moves */}
                    <span id="hn" hidden={!!bad}>{changed} changed</span>
                    <span role="status" id="hxbad">{bad}</span>
                    <button type="button" className="hx-btn hx-quiet" aria-disabled={!past.length} onClick={undo}>Undo</button>
                    <button type="button" className="hx-btn hx-quiet" aria-disabled={!changed} onClick={reset}>Reset</button>
                </div>
            </div>
            <div className="hx-run">
                <form onSubmit={(e) => {
                    e.preventDefault();
                    const { real, ...went } = runLock(bytes, password);
                    setRun({ password, ...went, of: bytes });
                    if (real) onOpen?.();
                    // on a phone the letters go away, and what it printed comes up over the dock
                    if (matchMedia("(pointer:coarse)").matches && document.activeElement instanceof HTMLInputElement) out.current?.focus({ preventScroll: true });
                    requestAnimationFrame(() => {
                        const [top, low] = sight();
                        const r = out.current!.getBoundingClientRect();
                        scrollPage(Math.max(0, Math.min(r.bottom - low + 16, r.top - top - 12)));
                    });
                }}>
                    <label>Password to try<input className="hx-in2" id="pw" value={password} maxLength={32} autoComplete="off" autoCapitalize="off" spellCheck={false} onChange={(e) => setPassword(e.target.value)} /></label>
                    <button className="hx-btn" type="submit">Run lock</button>
                </form>
                <div className={`hx-out${old ? " old" : ""}`} aria-live="polite" ref={out} tabIndex={-1}>
                    {run ? (
                        <>
                            <span>$ ./lock {run.password}<br /><b className={run.ok ? "g" : undefined}>{[...run.prints].map((c) => shown(c.charCodeAt(0))).join("") || "(an empty line)"}</b></span>
                            <span className="hx-sans"><Txt>{run.why[0]}</Txt><button type="button" className="hx-lk" aria-label={`Go to byte ${hex(BASE + run.why[1], 4)}`} onClick={() => select(run.why[1])}>{hex(BASE + run.why[1], 4)}</button><Txt>{run.why[2]}</Txt></span>
                            {/* always there, so nothing below moves when a byte changes */}
                            <span className={`hx-sans${old ? " lt" : " at"}`}>{old ? "You changed bytes since. Run it again." : "Ran with the bytes above."}</span>
                        </>
                    ) : <span className="hx-sans">Not run yet.</span>}
                </div>
            </div>
        </div>
    );
}

/** One byte as text. A whole value is taken at once and the cursor moves on; anything else waits. */
function Cell({ name, at, value, length, only, no, say, read, put }: { name: string; at: number; value: string; length: number; only?: RegExp; no: (t: string) => string; say: (why: string) => void; read: (t: string) => number | null; put: (v: number) => void }) {
    const [text, setText] = useState(value);
    const [wrong, setWrong] = useState(false);
    const tell = (why: string) => (setWrong(!!why), say(why));
    const box = useRef<HTMLInputElement>(null);
    useEffect(() => {
        setText(value);
    }, [at, value]);
    useEffect(() => {
        if (document.activeElement === box.current) box.current?.select();
    }, [at]);
    return (
        <label>
            {name}
            <input
                ref={box}
                value={text}
                maxLength={length}
                aria-invalid={wrong || undefined}
                aria-describedby={wrong ? "hxbad" : undefined}
                onBlur={() => (setText(value), wrong && tell(""))}
                autoCapitalize="off"
                autoComplete="off"
                spellCheck={false}
                onChange={(e) => {
                    const typed = e.target.value;
                    const t = only ? typed.replace(only, "") : typed;
                    const v = read(t);
                    // what can't be a byte is not put in the box: the byte it shows stays the one that is there
                    const off = t !== typed || (t.length === length && v === null);
                    tell(off ? no(typed) : "");
                    if (off && (!only || !t)) return box.current?.select();
                    setText(t);
                    if (v !== null) put(v);
                }}
            />
        </label>
    );
}
