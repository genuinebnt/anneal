// One rep in the drill editor: the buffer line, the editor, the status line (mode, keys, keys against par, the ghost race,
// the time) and, under it, the keyboard guide with the next key and the finger that types it. Lessons and infinite practice
// both use it; the page decides what happens when a rep is done.
import { forwardRef, useEffect, useImperativeHandle, useRef, useState, type ReactNode } from "react";
import type { VimRep, VimSettings } from "../../api";
import { createDrill, type DrillEngine } from "../../vim/engine";
import { KEY_ROWS, capsFor, finger } from "../../vim/keys";
import { parCount, parEffort, parKeys, parTokens } from "../../vim/par";
import { ghostMs, goalMs, stars as starsFor, typedEffort, type Typed } from "../../vim/score";
import { Kc, beep, buzz, mmss } from "./shared";

export type Outcome = {
    done: boolean;
    skipped: boolean;
    keys: number;
    par: number;
    effort: number;
    parEffort: number;
    ms: number;
    firstKeyMs: number | null;
    ghostMs: number;
    goalMs: number;
    typed: Typed[];
    stopped: string[];
    stars: number;
};

export type PaneHandle = { restart: () => void; snapshot: () => Outcome };

type Props = {
    rep: VimRep;
    ghost: { pause: number; key: number };
    settings: VimSettings;
    size: number;
    lineHeight: number;
    /** Show the keyboard and the keys to press. */
    guide: boolean;
    /** The rep's file name in the buffer line. */
    file: string;
    onDone: (o: Outcome) => void;
    /** Over the editor: the sheet after a rep. */
    children?: ReactNode;
    /** Time already spent in this lesson, for the status line's lesson clock, and the lesson's goal. */
    clock?: { spent: number; goal: number };
};

/** The buffer line's name: the rep's file, the file its snippet was cut from, or a guess from the text. */
export function bufferName(rep: VimRep): string {
    const path = rep.file ?? rep.source?.replace(/:\d+$/, "");
    return path?.split("/").pop() || fileFor(rep.start);
}

/** A file name for the buffer line, from the text: `main.rs`, `app.py`, `notes.md`. */
export function fileFor(text: string): string {
    if (/\b(fn|let|impl|pub|use|struct|match)\b|::/.test(text)) return "main.rs";
    if (/^\s*(def|class|import|from)\b/m.test(text)) return "app.py";
    if (/^\s*(SELECT|CREATE|INSERT|UPDATE)\b/im.test(text)) return "query.sql";
    if (/^\s*(const|function|export|interface)\b/m.test(text)) return "index.ts";
    if (/^\s*#{1,3} |^\s*- \[/m.test(text)) return "notes.md";
    if (/^\s*\[[\w.-]+\]\s*$/m.test(text)) return "config.toml";
    if (/^\s*\w+:\s/m.test(text)) return "config.yaml";
    return "scratch.txt";
}

export const DrillPane = forwardRef<PaneHandle, Props>(function DrillPane({ rep, ghost, settings, size, lineHeight, guide, file, onDone, children, clock }, ref) {
    const host = useRef<HTMLDivElement>(null);
    const drill = useRef<DrillEngine | null>(null);
    const typed = useRef<Typed[]>([]);
    const stopped = useRef<string[]>([]);
    const start = useRef(performance.now());
    const end = useRef<number | null>(null);
    const [, setTick] = useState(0);
    const par = parCount(rep.par);
    const pk = parKeys(rep.par);
    const g = ghostMs(par, ghost.pause, ghost.key);
    const goal = goalMs(g);
    const done = useRef(onDone);
    done.current = onDone;
    const sound = useRef(settings.sound);
    sound.current = settings.sound;
    const haptics = useRef(settings.haptics);
    haptics.current = settings.haptics;

    // the Drill's callbacks are made once; they read the rep in view through this
    const live = useRef({ rep, par, g, goal });
    live.current = { rep, par, g, goal };

    const snapshot = (finished: boolean): Outcome => {
        const { rep, par, g, goal } = live.current;
        const t = end.current ?? performance.now();
        const ms = Math.round(t - start.current);
        const keys = typed.current.length;
        const first = typed.current[0];
        const o = { done: finished, keys, par, ms, goal, ghost: g };
        return {
            done: finished,
            skipped: false,
            keys,
            par,
            effort: typedEffort(typed.current),
            parEffort: parEffort(rep.par),
            ms,
            firstKeyMs: first ? Math.round(first.t - start.current) : null,
            ghostMs: g,
            goalMs: goal,
            typed: [...typed.current],
            stopped: [...stopped.current],
            stars: starsFor(o),
        };
    };

    const load = () => {
        typed.current = [];
        stopped.current = [];
        end.current = null;
        start.current = performance.now();
        const { rep } = live.current;
        drill.current?.load({ start: rep.start, cursor: rep.cursor, expect: rep.expect, target: rep.target });
        setTick((n) => n + 1);
    };

    useImperativeHandle(ref, () => ({ restart: load, snapshot: () => snapshot(false) }));

    useEffect(() => {
        const d = createDrill(host.current!, {
            relative: settings.relative_numbers,
            blockArrows: settings.block_arrows,
            blockMouse: settings.block_mouse,
            onKey: (k) => {
                typed.current.push(k);
                setTick((n) => n + 1);
            },
            onStopped: (k, why) => {
                if (why !== "mouse") stopped.current.push(k);
                beep("stop", sound.current);
                buzz(haptics.current);
                setTick((n) => n + 1);
            },
            onChange: () => setTick((n) => n + 1),
            onDone: () => {
                end.current = performance.now();
                const o = snapshot(true);
                beep(o.keys > o.par ? "over" : "ok", sound.current);
                done.current(o);
            },
        });
        drill.current = d;
        return () => {
            d.destroy();
            drill.current = null;
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    useEffect(() => {
        drill.current?.setOptions({ blockArrows: settings.block_arrows, blockMouse: settings.block_mouse });
    }, [settings.block_arrows, settings.block_mouse]);
    useEffect(() => {
        drill.current?.setOptions({ relative: settings.relative_numbers });
    }, [settings.relative_numbers]);
    // eslint-disable-next-line react-hooks/exhaustive-deps
    useEffect(load, [rep.id]);

    // the status line's clocks
    useEffect(() => {
        const id = setInterval(() => end.current === null && setTick((n) => n + 1), 200);
        return () => clearInterval(id);
    }, []);

    const d = drill.current;
    const mode = d?.mode() ?? "normal";
    const now = (end.current ?? performance.now()) - start.current;
    const keysTyped = typed.current.map((k) => k.key);
    const norm = (k: string | undefined) => (k === "<Space>" ? " " : k === "<lt>" ? "<" : k);
    // how far along par the keys so far go: the next par key, for the guide
    let p = 0;
    while (p < keysTyped.length && p < pk.length && norm(keysTyped[p]) === norm(pk[p])) p++;
    const on = p === keysTyped.length;
    const next = on ? pk[p] : undefined;
    const ghostTyped = Math.max(0, Math.min(pk.length, Math.floor((now / 1000 - ghost.pause) / ghost.key)));
    const [line, col] = d?.cursor() ?? rep.cursor;
    const nextCaps = new Set(next ? capsFor(next) : []);
    const known = new Set(pk.flatMap(capsFor));
    return (
        <>
            <section className="vm-win" aria-label="Editor" style={{ "--vd-size": `${size}px`, "--vd-line": String(lineHeight) } as React.CSSProperties}>
                <div className="vm-bl"><span className="on">{file}</span></div>
                <div className="vm-ed" ref={host} data-testid="vim-editor" />
                <footer className="vm-sl" aria-label="Status">
                    <span className={`md ${mode.split(" ")[0]}`}>{mode.toUpperCase()}</span>
                    <span style={{ gap: 5 }} aria-label="Keys typed">
                        {keysTyped.slice(-6).map((k, i) => <Kc key={i} k={k} />)}
                        {guide && on && pk.slice(p, p + 6).map((k, i) => <Kc key={`g${i}`} k={k} cls="ghost" />)}
                        {d?.pending() && <b>{d.pending()}</b>}
                    </span>
                    <span className="vm-sp" style={{ padding: 0 }} />
                    <span data-testid="vim-count"><b>{keysTyped.length}</b> keys · par {par}</span>
                    {stopped.current.length > 0 && <span className="stop">{stopped.current.length} {stopped.current.length === 1 ? "key" : "keys"} stopped</span>}
                    <span>
                        <span className="vm-race" role="img" aria-label={`The ghost has typed ${ghostTyped} of ${pk.length} keys`}>
                            <i style={{ left: `${Math.min(100, (keysTyped.length / Math.max(1, par)) * 100)}%`, background: "var(--fg)" }} />
                            <i style={{ left: `${(ghostTyped / Math.max(1, pk.length)) * 100}%`, background: "var(--vc)" }} />
                        </span>
                        ghost {ghostTyped >= pk.length ? `done in ${(g / 1000).toFixed(1)} s` : pk.slice(0, ghostTyped).slice(-3).join(" ") || "thinking"}
                    </span>
                    <span><b>{clock ? mmss(clock.spent + now) : mmss(now)}</b> / {clock ? mmss(clock.goal) : mmss(goal)}</span>
                    <span>{line}:{col}</span>
                    <span>F5 restart · F6 skip</span>
                </footer>
                {children}
            </section>
            <section className="vm-under" aria-label="Keyboard guide">
                {guide && (
                    <>
                        <div className="vm-kb" aria-hidden="true">
                            {KEY_ROWS.map((row, r) => (
                                <div className="vm-kbr" key={r}>
                                    {row.map((k, i) => {
                                        const cap = k.k === "Space" ? "Space" : k.k;
                                        const cls = `vm-key${k.k === "f" || k.k === "j" ? " home" : ""}${nextCaps.has(cap) ? " next" : known.has(cap) ? " known" : ""}`;
                                        return <span key={i} className={cls} style={{ flexGrow: k.w ?? 1 }}>{k.k}</span>;
                                    })}
                                </div>
                            ))}
                        </div>
                        {settings.finger_guide && next && finger(next) && (
                            <span className="vm-finger"><Kc k={next} /> {finger(next)}</span>
                        )}
                    </>
                )}
            </section>
        </>
    );
});

/** The keys to press, in words: "Press c w, type sum, Esc". */
export function GuideLine({ par }: { par: string }) {
    return (
        <span className="vm-guide">
            {parTokens(par).map((t, i) => (
                <span key={i} style={{ display: "inline-flex", gap: 4, alignItems: "center" }}>
                    {t.text ? <>type <span className="vm-kc">{t.keys}</span></> : <>{i === 0 ? "Press " : ""}{t.keys.match(/<[^>]+>|./g)?.map((k, j) => <Kc key={j} k={k} cls={j === 0 && i === 0 ? "new" : ""} />)}</>}
                </span>
            ))}
        </span>
    );
}

/** A goal with its `code` shown as code. */
export function Goal({ text }: { text: string }) {
    return (
        <>
            {text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : <span key={i}>{part}</span>))}
        </>
    );
}
