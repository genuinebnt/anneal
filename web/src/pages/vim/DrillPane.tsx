// One rep in the drill editor: the buffer line, the editor, the status line (mode, keys, keys against par, the ghost race,
// the time) and, under it, the keyboard guide with the next key and the finger that types it. Lessons and infinite practice
// both use it; the page decides what happens when a rep is done.
import { forwardRef, useEffect, useImperativeHandle, useRef, useState, type ReactNode } from "react";
import type { VimRep, VimSettings } from "../../api";
import { createDrill, neovimSupported, type DrillEngine } from "../../vim/engine";
import { KEY_ROWS, capsFor, finger } from "../../vim/keys";
import { parCount, parEffort, parKeys, parTokens } from "../../vim/par";
import { ghostMs, goalMs, stars as starsFor, typedEffort, type Typed } from "../../vim/score";
import { Kc, beep, buzz, mmss } from "./shared";
import { parRepeats, slowHints, type Hint } from "../../vim/habits";
import { fileFor } from "../../vim/lang";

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
    /** Slow habits: keys stopped (strict), or let through and marked (coach), and clicks. */
    stopped: Stopped[];
    /** Slow patterns in what was typed that have a one-command form. */
    hints: Hint[];
    stars: number;
};

export type Stopped = { key: string; passed: boolean; why: "move" | "repeat" | "mouse" | "limit" };

export type PaneHandle = {
    restart: () => void;
    snapshot: () => Outcome;
    focus: () => void;
    /** Starts the rep again and plays par in it at the ghost's pace (F7); `after` runs once its end has shown a moment. */
    watch: (after?: () => void) => void;
    stopWatching: () => void;
};

/** How long the ghost's finished rep stays before the page moves on. */
const HOLD_MS = 1500;

type Props = {
    rep: VimRep;
    ghost: { pause: number; key: number };
    settings: VimSettings;
    size: number;
    lineHeight: number;
    /** Show the keyboard and the keys to press. */
    guide: boolean;
    /** What slow habits do here (the lesson or the practice setting). */
    habits: "strict" | "coach";
    /** Counts have been taught, so a motion pressed over and over has a faster form. */
    countsLearned: boolean;
    /** The rep's file name in the buffer line. */
    file: string;
    onDone: (o: Outcome) => void;
    /** The ghost started or stopped playing the rep. */
    onWatch?: (watching: boolean) => void;
    /** Over the editor: the sheet after a rep. */
    children?: ReactNode;
    /** Time already spent in this lesson, for the status line's lesson clock, and the lesson's goal. */
    clock?: { spent: number; goal: number };
    /** A speed test: no ghost and no clock of the rep's own, and the test's own status-line keys. */
    test?: boolean;
    /** A key reached the editor. */
    onKey?: () => void;
};

/** The buffer line's name: the rep's file (the one Neovim edits), the file its snippet was cut from, or a guess from
 *  the text. */
export function bufferName(rep: VimRep): string {
    const path = rep.fixtures?.file ?? rep.file ?? rep.source?.replace(/:\d+$/, "");
    return path?.split("/").pop() || fileFor(rep.start);
}

export const DrillPane = forwardRef<PaneHandle, Props>(function DrillPane({ rep, ghost, settings, size, lineHeight, guide, habits, countsLearned, file, onDone, onWatch, children, clock, test = false, onKey }, ref) {
    const host = useRef<HTMLDivElement>(null);
    const drill = useRef<DrillEngine | null>(null);
    const typed = useRef<Typed[]>([]);
    const stopped = useRef<Stopped[]>([]);
    /** The motion the repeat limit just stopped, shown over the editor until the next key. */
    const over = useRef<string | null>(null);
    const limit = settings.limit_repeats && countsLearned;
    const start = useRef(performance.now());
    const end = useRef<number | null>(null);
    const [, setTick] = useState(0);
    const par = parCount(rep.par);
    const pk = parKeys(rep.par);
    const g = ghostMs(par, ghost.pause, ghost.key);
    const goal = goalMs(g);
    const done = useRef(onDone);
    done.current = onDone;
    const keyed = useRef(onKey);
    keyed.current = onKey;
    const sound = useRef(settings.sound);
    sound.current = settings.sound;
    const haptics = useRef(settings.haptics);
    haptics.current = settings.haptics;

    // the Drill's callbacks are made once; they read the rep in view through this
    const live = useRef({ rep, par, g, goal, hints: settings.slow_hints });
    live.current = { rep, par, g, goal, hints: settings.slow_hints };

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
            hints: live.current.hints ? slowHints(typed.current, parKeys(rep.par)) : [],
            stars: starsFor(o),
        };
    };

    /** The ghost's replay, when one is on: how many keys it has typed, and its next timer. */
    const replay = useRef<{ n: number; timer: number } | null>(null);
    const watched = useRef(onWatch);
    watched.current = onWatch;
    const endReplay = () => {
        if (!replay.current) return;
        clearTimeout(replay.current.timer);
        replay.current = null;
        watched.current?.(false);
    };

    const load = () => {
        endReplay();
        typed.current = [];
        stopped.current = [];
        over.current = null;
        end.current = null;
        start.current = performance.now();
        const { rep } = live.current;
        drill.current?.load({ start: rep.start, cursor: rep.cursor, expect: rep.expect, target: rep.target, fixtures: rep.fixtures, checks: rep.checks, screen: rep.screen, wide: rep.wide, repeats: parRepeats(parKeys(rep.par)) });
        setTick((n) => n + 1);
    };

    const loadRef = useRef(load);
    loadRef.current = load;

    const watch = (after?: () => void) => {
        load();
        const d = drill.current;
        // no Neovim, no replay: the editor already says why
        if (!d || !neovimSupported()) return;
        // frozen: the learner's keys and clicks are ignored, and the rep ending does not score
        d.freeze();
        end.current = start.current;
        const keys = parKeys(live.current.rep.par);
        const r = { n: 0, timer: 0 };
        replay.current = r;
        watched.current?.(true);
        const type = () => {
            if (r.n < keys.length) {
                d.feed(keys[r.n]!);
                r.n++;
                setTick((n) => n + 1);
                r.timer = window.setTimeout(type, ghost.key * 1000);
            } else {
                r.timer = window.setTimeout(() => {
                    endReplay();
                    after?.();
                }, HOLD_MS);
            }
        };
        // the ghost's thinking time starts once the rep's Neovim is up
        const wait = () => {
            r.timer = window.setTimeout(d.ready() ? type : wait, d.ready() ? ghost.pause * 1000 : 50);
        };
        wait();
    };

    useImperativeHandle(ref, () => ({ restart: load, snapshot: () => snapshot(false), focus: () => drill.current?.focus(), watch, stopWatching: endReplay }));

    useEffect(() => {
        const d = createDrill(host.current!, {
            relative: settings.relative_numbers,
            blockArrows: settings.block_arrows,
            blockMouse: settings.block_mouse,
            limitRepeats: limit,
            habits,
            onKey: (k) => {
                over.current = null;
                typed.current.push(k);
                keyed.current?.();
                setTick((n) => n + 1);
            },
            onStopped: (k, why, passed) => {
                stopped.current.push({ key: why === "mouse" ? "click" : k, passed, why });
                if (why === "limit" && !passed) over.current = k;
                beep("stop", sound.current);
                buzz(haptics.current);
                setTick((n) => n + 1);
            },
            onChange: () => setTick((n) => n + 1),
            // Neovim stopped (`:q`): the rep starts again, with nothing counted
            onLost: () => loadRef.current(),
            onDone: () => {
                end.current = performance.now();
                const o = snapshot(true);
                beep(o.keys > o.par ? "over" : "ok", sound.current);
                done.current(o);
            },
        });
        drill.current = d;
        return () => {
            if (replay.current) clearTimeout(replay.current.timer);
            d.destroy();
            drill.current = null;
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    useEffect(() => {
        drill.current?.setOptions({ blockArrows: settings.block_arrows, blockMouse: settings.block_mouse, limitRepeats: limit, habits });
    }, [settings.block_arrows, settings.block_mouse, limit, habits]);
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
    // while the ghost plays, the status line shows its keys
    const ghostPlay = replay.current;
    const keysTyped = ghostPlay ? pk.slice(0, ghostPlay.n) : typed.current.map((k) => k.key);
    const norm = (k: string | undefined) => (k === "<Space>" ? " " : k === "<lt>" ? "<" : k);
    // how far along par the keys so far go: the next par key, for the guide
    let p = 0;
    while (p < keysTyped.length && p < pk.length && norm(keysTyped[p]) === norm(pk[p])) p++;
    const on = p === keysTyped.length;
    const next = on ? pk[p] : undefined;
    // in a replay the ghost is where the replay is; otherwise it races your clock
    const ghostTyped = ghostPlay ? ghostPlay.n : Math.max(0, Math.min(pk.length, Math.floor((now / 1000 - ghost.pause) / ghost.key)));
    const [line, col] = d?.cursor() ?? rep.cursor;
    const nextCaps = new Set(next ? capsFor(next) : []);
    const known = new Set(pk.flatMap(capsFor));
    return (
        <>
            <section className="vm-win" aria-label="Editor" style={{ "--vd-size": `${size}px`, "--vd-line": String(lineHeight) } as React.CSSProperties}>
                <div className="vm-bl"><span className="on">{file}</span></div>
                <div className="vm-ed" ref={host} data-testid="vim-editor" />
                {over.current && end.current === null && !ghostPlay && <StoppedSheet k={over.current} par={rep.par} ghost={!test} />}
                <footer className="vm-sl" aria-label="Status">
                    <span className={`md ${mode.split(" ")[0]}`}>{mode.toUpperCase()}</span>
                    <span style={{ gap: 5 }} aria-label="Keys typed">
                        {keysTyped.slice(-6).map((k, i) => <Kc key={i} k={k} />)}
                        {guide && !ghostPlay && on && pk.slice(p, p + 6).map((k, i) => <Kc key={`g${i}`} k={k} cls="ghost" />)}
                        {d?.pending() && <b>{d.pending()}</b>}
                    </span>
                    <span className="vm-sp" style={{ padding: 0 }} />
                    {ghostPlay && <span data-testid="vim-watching" style={{ color: "var(--vc)" }}>the ghost's run</span>}
                    <span data-testid="vim-count"><b>{keysTyped.length}</b> keys · par {par}</span>
                    {stopped.current.length > 0 && <span className="stop" data-testid="vim-habits">{habitsLine(stopped.current)}</span>}
                    {!test && <span>
                        <span className="vm-race" role="img" aria-label={`The ghost has typed ${ghostTyped} of ${pk.length} keys`}>
                            <i style={{ left: `${Math.min(100, (keysTyped.length / Math.max(1, par)) * 100)}%`, background: "var(--fg)" }} />
                            <i style={{ left: `${(ghostTyped / Math.max(1, pk.length)) * 100}%`, background: "var(--vc)" }} />
                        </span>
                        ghost {ghostTyped >= pk.length ? `done in ${(g / 1000).toFixed(1)} s` : pk.slice(0, ghostTyped).slice(-3).join(" ") || "thinking"}
                    </span>}
                    {!test && <span><b>{clock ? mmss(clock.spent + now) : mmss(now)}</b> / {clock ? mmss(clock.goal) : mmss(goal)}</span>}
                    <span>{line}:{col}</span>
                    <span>{test ? "F5 restart · F6 skip (the clock runs on)" : "F5 restart · F6 skip · F7 ghost"}</span>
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

/** Over the editor when the repeat limit stops a key (mockup Habits): what was pressed, and the shorter ways. */
function StoppedSheet({ k, par, ghost }: { k: string; par: string; ghost: boolean }) {
    return (
        <div className="vm-sheet stopped" role="status" aria-label="A key was stopped" data-testid="vim-stopped">
            <div className="vm-acts" style={{ gap: "12px 22px" }}>
                <b style={{ color: "var(--bad)", fontSize: 16 }}>The 4th {k} did nothing.</b>
                <span className="vm-keys" aria-label={`You pressed ${k} four times`}>
                    <Kc k={k} /><Kc k={k} /><Kc k={k} /><Kc k={k} cls="waste" />
                </span>
                <span className="vm-keys" aria-label="Faster">
                    <Kc k={`4${k}`} cls="good" />
                    <span className="vm-dim">or par:</span>
                    {parTokens(par).map((t, i) => <Kc key={i} k={t.keys} cls={t.text ? "" : "good"} />)}
                </span>
                <span className="vm-sp" />
                <span className="vm-dim vm-mono" style={{ fontSize: 12 }}>keep typing: this goes on your next key{ghost ? " · F7 watch the ghost" : ""}</span>
            </div>
        </div>
    );
}

/** A slow pattern and its one-command form: "`$` `a` is `A`". */
export function HintLine({ hints }: { hints: Hint[] }) {
    return (
        <span style={{ display: "inline-flex", flexWrap: "wrap", gap: "4px 18px", alignItems: "center" }} data-testid="vim-hint">
            {hints.map((h) => (
                <span key={h.better} style={{ display: "inline-flex", gap: 4, alignItems: "center" }}>
                    {h.slow.map((k, i) => <Kc key={i} k={k} />)} is <Kc k={h.better} cls="good" />
                </span>
            ))}
        </span>
    );
}

/** Slow habits in a few words: "2 keys stopped", "3 slow keys let through". */
export function habitsLine(stopped: { passed: boolean }[]): string {
    const n = (k: number, one: string, many: string) => `${k} ${k === 1 ? one : many}`;
    const passed = stopped.filter((x) => x.passed).length;
    const blocked = stopped.length - passed;
    return [blocked && `${n(blocked, "key", "keys")} stopped`, passed && `${n(passed, "slow key", "slow keys")} let through`].filter(Boolean).join(" · ");
}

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
