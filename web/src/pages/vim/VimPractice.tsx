// Infinite practice (mockup Practice): rep after rep from every lesson passed and every practice level open, most of them on
// the key that is slowest now, keys due for review first. Endless, or a two-minute sprint; F9 stops and shows the session.
import { Link } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type VimPractice as PracticeData, type VimPracticeRep } from "../../api";
import { pick, updated, weakest, type KeyStat } from "../../vim/pick";
import { DrillPane, Goal, HintLine, bufferName, type Outcome, type PaneHandle } from "./DrillPane";
import { Icon, SettingsPopover, mmss, useDrillSettings } from "./shared";

const SPRINT_MS = 120_000;

export function VimPractice({ review = false, keys }: { review?: boolean; keys?: string[] }) {
    // `review` (the tracks page's Today list): reps on keys due for review only, until none is due
    // `keys` (a speed test's "Practise these keys"): those keys first, as if they were due
    const q = useQuery({ queryKey: ["vim-practice"], queryFn: api.vimPractice, staleTime: Infinity, refetchOnMount: "always" });
    // the drill starts with the saved settings, never the defaults while they load
    const { ready } = useDrillSettings();
    if (q.isError)
        return (
            <Shell>
                <section className="vm-empty" role="alert" style={{ margin: 20 }}><h2>Practice could not be loaded</h2><p><button type="button" className="vm-btn sec" onClick={() => void q.refetch()}>Try again</button></p></section>
            </Shell>
        );
    if (!q.data || !ready) return <Shell><div className="vm-skel" style={{ padding: 24 }}><i /><i /></div></Shell>;
    if (!q.data.reps.length)
        return (
            <Shell>
                <section className="vm-empty" style={{ margin: 20 }}>
                    <h2>Nothing to practise yet</h2>
                    <p>Infinite practice draws its reps from the lessons you have passed. Pass a first lesson and its reps come here.</p>
                    <Link className="vm-btn" to="/vim">Choose a lesson</Link>
                </section>
            </Shell>
        );
    return <Session data={q.data} review={review} keys={keys} />;
}

function Shell({ children }: { children: React.ReactNode }) {
    return (
        <div className="vm-drill vm-page scroll" style={{ "--vc": "var(--mac)" } as React.CSSProperties}>
            <header className="vm-dbar"><Link className="vm-back" to="/vim"><Icon name="back" size={22} /><span>Infinite practice</span></Link></header>
            {children}
        </div>
    );
}

type Done = { id: string; ms: number; keys: number; par: number; ok: boolean; hints: Outcome["hints"] };

function Session({ data, review, keys = [] }: { data: PracticeData; review: boolean; keys?: string[] }) {
    const qc = useQueryClient();
    const { vim, editor, size } = useDrillSettings();
    const [mode, setMode] = useState<"endless" | "sprint">("endless");
    const [stats, setStats] = useState<Record<string, KeyStat>>(() => Object.fromEntries(data.keys.map((k) => [k.key, { ema_ms: k.ema_ms, samples: k.samples }])));
    const [due, setDue] = useState<string[]>(() => [...new Set([...keys, ...data.due.map((d) => d.key)])]);
    const [recent, setRecent] = useState<string[]>([]);
    const poolFor = (d: string[]) => {
        const due = (review || keys.length > 0) && d.length ? data.reps.filter((r) => r.keys.some((k) => d.includes(k))) : [];
        return due.length ? due : data.reps;
    };
    const [cur, setCur] = useState(() => pick(poolFor(due), stats, due, []));
    const [done, setDone] = useState<Done[]>([]);
    const [flash, setFlash] = useState<Done | null>(null);
    const [summary, setSummary] = useState(false);
    const [sprintEnd, setSprintEnd] = useState<number | null>(null);
    const [now, setNow] = useState(() => Date.now());
    const [open, setOpen] = useState(false);
    const [watching, setWatching] = useState(false);
    const [turn, setTurn] = useState(0);
    const pane = useRef<PaneHandle>(null);
    const gear = useRef<HTMLButtonElement>(null);
    const rep = cur!.rep;

    // the rep that just ended, until the next one shows (read by the timer that moves on)
    const flashing = useRef<Done | null>(null);
    const nextRep = (s = stats, d = due, r = recent) => {
        flashing.current = null;
        setWatching(false);
        setFlash(null);
        setTurn((n) => n + 1);
        setCur(pick(poolFor(d), s, d, r));
    };

    const send = (o: Outcome, r: VimPracticeRep) =>
        void api
            .vimRep({ rep_id: r.id, run_key: null, source: "practice", done: o.done, skipped: o.skipped, keys: o.keys, effort: o.effort, ms: o.ms, first_key_ms: o.firstKeyMs, stopped: o.stopped.length, typed: o.typed.map((k) => k.key) })
            .catch(() => undefined);

    const onDone = (o: Outcome) => {
        send(o, rep);
        const ok = o.keys <= o.par;
        const s = { ...stats };
        // each key is timed by its share of the rep's keystrokes, as the server times it
        for (const [k, share] of rep.shares) s[k] = updated(s[k], o.ms * share, data.alpha);
        const d = ok ? due.filter((k) => !rep.keys.includes(k)) : [...new Set([...due, ...rep.keys])];
        const r = [...recent, rep.id];
        const entry = { id: rep.id, ms: o.ms, keys: o.keys, par: o.par, ok, hints: o.hints };
        setStats(s);
        setDue(d);
        setRecent(r);
        setDone((all) => [...all, entry]);
        setFlash(entry);
        flashing.current = entry;
        if (mode === "sprint" && sprintEnd === null) setSprintEnd(Date.now() + SPRINT_MS);
        setTimeout(() => flashing.current === entry && nextRep(s, d, r), ok ? 700 : 1400);
    };

    // the sprint's clock
    useEffect(() => {
        if (mode !== "sprint" || summary) return;
        const id = setInterval(() => setNow(Date.now()), 250);
        return () => clearInterval(id);
    }, [mode, summary]);
    useEffect(() => {
        if (sprintEnd !== null && now >= sprintEnd) setSummary(true);
    }, [now, sprintEnd]);

    useEffect(() => {
        const key = (e: KeyboardEvent) => {
            if (e.key === "F5" || e.key === "F6" || e.key === "F7") e.preventDefault();
            if (open) return;
            if (e.key === "F9" || (summary && e.key === "Escape")) {
                e.preventDefault();
                setSummary(!summary);
            } else if (summary) return;
            else if (e.key === "F7") {
                e.stopPropagation();
                // after a rep: hold the next one back until Enter; mid-rep: start it again once the ghost is done
                const after = flash ? undefined : () => pane.current?.restart();
                flashing.current = null;
                pane.current?.watch(after);
            } else if (e.key === "Escape" && watching) {
                e.preventDefault();
                e.stopPropagation();
                if (flash) pane.current?.stopWatching();
                else pane.current?.restart();
            } else if (e.key === "F5") {
                e.preventDefault();
                e.stopPropagation();
                pane.current?.restart();
            } else if (e.key === "F6") {
                e.preventDefault();
                e.stopPropagation();
                send({ ...pane.current!.snapshot(), skipped: true }, rep);
                const r = [...recent, rep.id];
                setRecent(r);
                nextRep(stats, [...new Set([...due, ...rep.keys])], r);
            } else if (e.key === "Enter" && flash) {
                e.preventDefault();
                e.stopPropagation();
                nextRep();
            }
        };
        addEventListener("keydown", key, true);
        return () => removeEventListener("keydown", key, true);
    });
    useEffect(() => () => void qc.invalidateQueries({ queryKey: ["vim"] }), [qc]);

    const pool = data.reps;
    const weak = useMemo(() => weakest(pool, stats).filter((k) => stats[k]?.samples).slice(0, 3), [pool, stats]);
    const atPar = done.filter((d) => d.ok).length;
    const msAll = done.reduce((n, d) => n + d.ms, 0);
    const epm = msAll ? (done.length * 60_000) / msAll : 0;
    let streak = 0;
    let best = 0;
    for (const d of done) {
        streak = d.ok ? streak + 1 : 0;
        best = Math.max(best, streak);
    }
    const left = sprintEnd === null ? SPRINT_MS : Math.max(0, sprintEnd - now);
    const maxMs = Math.max(1, ...done.map((d) => d.ms));
    const setModeTo = (m: "endless" | "sprint") => {
        setMode(m);
        setSprintEnd(null);
        setDone([]);
        setSummary(false);
    };
    const sheet = (
        <div className="vm-session" role="status" aria-label="This session" data-testid="vim-session">
            <span className="vm-stat"><h3>Reps</h3><span className="v">{done.length}</span></span>
            <span className="vm-stat"><h3>At par</h3><span className="v">{done.length ? Math.round((100 * atPar) / done.length) : 0}<small>%</small></span></span>
            <span className="vm-stat"><h3>Reps a minute</h3><span className="v">{epm.toFixed(1)}</span></span>
            <span className="vm-stat"><h3>At-par streak</h3><span className="v">{streak}<small>best {best}</small></span></span>
            <span className="vm-stat"><h3>Weakest now</h3><span className="vm-weak">{weak.length ? weak.map((k) => <span key={k} className="vm-wchip">{k}<small>{(stats[k]!.ema_ms / 1000).toFixed(1)} s</small></span>) : <span className="vm-dim">after a few reps</span>}</span></span>
            <span className="vm-stat"><h3>Time a rep</h3><span className="vm-spark" role="img" aria-label={`Rep times over the session; ${done.length - atPar} over par`}>{done.slice(-40).map((d, k) => <i key={k} className={d.ok ? "" : "over"} style={{ height: `${Math.max(8, (100 * d.ms) / maxMs)}%` }} />)}</span></span>
        </div>
    );
    return (
        <div className={`vm-drill vm-page${summary ? " scroll" : ""}`} style={{ "--vc": "var(--mac)" } as React.CSSProperties}>
            <header className="vm-dbar">
                <Link className="vm-back" to="/vim" aria-label="Back to the Vim tracks">
                    <Icon name="back" size={22} />
                    <span>Infinite practice</span>
                    <small>weakest keys first · {pool.length} reps to draw from</small>
                </Link>
                <span className="vm-sp" />
                <span className="vm-seg" role="group" aria-label="Mode">
                    <button type="button" className={mode === "endless" ? "on" : ""} aria-pressed={mode === "endless"} onClick={() => setModeTo("endless")}>Endless</button>
                    <button type="button" className={mode === "sprint" ? "on" : ""} aria-pressed={mode === "sprint"} onClick={() => setModeTo("sprint")}>Sprint {mmss(mode === "sprint" ? left : SPRINT_MS)}</button>
                </span>
                <span className="vm-sp" />
                <button type="button" className="vm-stopbtn" onClick={() => setSummary(!summary)}>{summary ? "Keep going" : "Stop and see the session"} <kbd>F9</kbd></button>
                <button type="button" ref={gear} className={`vm-ib${open ? " open" : ""}`} aria-label="Settings and good habits" aria-expanded={open} onClick={() => setOpen(!open)}><Icon name="gear" /></button>
                {open && <SettingsPopover onClose={() => { setOpen(false); setTimeout(() => pane.current?.focus(), 0); }} anchor={gear} />}
            </header>
            {summary ? (
                <main className="vm-res">
                    <section className="vm-res-hero">
                        <h1>{done.length} reps, {done.length ? Math.round((100 * atPar) / done.length) : 0}% at par.</h1>
                        <p>{mode === "sprint" ? "The sprint is over. " : ""}{weak.length ? <>Slowest now: <b>{weak.join(", ")}</b>. They come up most in the next session{due.length ? `, after the ${due.length} keys due for review` : ""}.</> : "Do a few reps to see your slowest keys."}</p>
                        <div className="vm-acts">
                            <button type="button" className="vm-btn" onClick={() => setModeTo(mode)}>{mode === "sprint" ? "Another sprint" : "Keep going"}</button>
                            <Link className="vm-btn sec" to="/vim/stats">See the stats</Link>
                        </div>
                    </section>
                    <section className="vm-panel">{sheet}</section>
                </main>
            ) : (
                <>
                    <section className="vm-goal" aria-label="Goal">
                        <span className={`vm-eb${due.some((k) => rep.keys.includes(k)) ? " over" : ""}`}>Rep {done.length + 1}{cur?.focus ? ` · focus ${cur.focus}` : ""}</span>
                        <p><Goal text={rep.goal} /></p>
                        {watching && <span className="vm-dim">watching the ghost · Esc stops</span>}
                        {flash && flash.hints.length > 0 && <HintLine hints={flash.hints} />}
                        {flash ? <span className={`vm-flash${flash.ok ? "" : " over"}`} data-testid="vim-flash">{flash.ok ? "at par" : `${flash.keys - flash.par} over par`} · {(flash.ms / 1000).toFixed(1)} s · Enter for the next</span> : <span className="vm-dim vm-mono" style={{ fontSize: 12.5 }}>{rep.lesson.track} · {rep.lesson.n} {rep.lesson.title}{cur?.focus ? keys.includes(cur.focus) && due.includes(cur.focus) ? ` · ${cur.focus}, from your speed test` : due.includes(cur.focus) ? ` · ${cur.focus} is due for review` : ` · ${cur.focus} is your slowest key right now` : ""}</span>}
                    </section>
                    <DrillPane key={turn} ref={pane} onWatch={setWatching} habits={vim.habits_practice} countsLearned={data.counts_learned} rep={rep} ghost={{ pause: rep.lesson.ghost_pause, key: rep.lesson.ghost_per_key }} settings={vim} size={size} lineHeight={editor.line_height} guide={vim.keyboard === "always"} file={bufferName(rep)} onDone={onDone} />
                    {sheet}
                </>
            )}
        </div>
    );
}
