// A lesson or practice level in focus mode (mockups Lesson, RepOverPar, Result): no app header; a slim bar with the way back,
// the title, a dot a rep and the icon buttons; the goal; the editor; the keyboard guide in the reps that show the keys. After
// each rep a sheet slides up with your keys against par and where the time went; after the last, the result.
import { Link } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, type VimLessonView, type VimRep } from "../../api";
import { compress, parCount, parTokens } from "../../vim/par";
import { ghostMs, goalMs, nextStar, stars as starsFor, timeSplit, type Tally } from "../../vim/score";
import { DrillPane, Goal, GuideLine, HintLine, bufferName, habitsLine, type Outcome, type PaneHandle } from "./DrillPane";
import { Icon, Kc, SettingsPopover, StarRow, mmss, useDrillSettings } from "./shared";

export function VimDrill({ track, lesson }: { track: string; lesson: string }) {
    const id = `${track}/${lesson}`;
    const q = useQuery({ queryKey: ["vim-lesson", id], queryFn: () => api.vimLesson(id), staleTime: Infinity, refetchOnMount: "always" });
    const [run, setRun] = useState(0);
    // the drill starts with the saved settings (good habits, line numbers), never the defaults while they load
    const { ready } = useDrillSettings();
    if (q.isError)
        return (
            <div className="vm-drill vm-page scroll">
                <header className="vm-dbar"><Link className="vm-back" to="/vim"><Icon name="back" size={22} /><span>Vim</span></Link></header>
                <main className="vm-res"><section className="vm-empty" role="alert"><h2>This lesson is not here</h2><p>There is no published Vim lesson {id}. <Link to="/vim">See every track</Link></p></section></main>
            </div>
        );
    if (!q.data || !ready) return <div className="vm-drill vm-page scroll" aria-busy="true"><div className="vm-skel" style={{ padding: 24 }}><i /><i /></div></div>;
    if (q.data.state === "locked")
        return (
            <div className="vm-drill vm-page scroll">
                <header className="vm-dbar"><Link className="vm-back" to="/vim/$track" params={{ track: q.data.track.id }} search={{ s: q.data.section.id }}><Icon name="back" size={22} /><span>{q.data.lesson.n}. {q.data.lesson.title}</span></Link></header>
                <main className="vm-res">
                    <section className="vm-empty" role="alert" data-testid="vim-locked">
                        <h2><Icon name="lock" size={18} /> Not open yet</h2>
                        <p>This {q.data.track.kind === "practice" ? "level" : "lesson"} opens {q.data.why ? q.data.why.replace(/^opens /, "") : "after the one before it"}.</p>
                        <Link className="vm-btn sec" to="/vim/$track" params={{ track: q.data.track.id }} search={{ s: q.data.section.id }}>Back to {q.data.track.title}</Link>
                    </section>
                </main>
            </div>
        );
    return <Run key={`${id}:${run}`} view={q.data} again={() => setRun((n) => n + 1)} />;
}

type RepResult = Outcome & { nv?: boolean };

const WASTE = new Set(["h", "j", "k", "l", "w", "b", "e", "x"]);

function Run({ view, again }: { view: VimLessonView; again: () => void }) {
    const { lesson, track, section } = view;
    const qc = useQueryClient();
    const { vim, editor, size } = useDrillSettings();
    const [i, setI] = useState(0);
    const [phase, setPhase] = useState<"rep" | "sheet" | "result">("rep");
    const [results, setResults] = useState<(RepResult | undefined)[]>([]);
    const [guideOn, setGuideOn] = useState<boolean | null>(null);
    const [open, setOpen] = useState(false);
    const [watching, setWatching] = useState(false);
    const [info, setInfo] = useState(false);
    const [finish, setFinish] = useState<{ stars: number | null; nextOpen: boolean } | null>(null);
    const runKey = useRef(globalThis.crypto?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`);
    const pane = useRef<PaneHandle>(null);
    const gear = useRef<HTMLButtonElement>(null);
    const rep = lesson.reps[i]!;
    const ghost = { pause: lesson.ghost_pause, key: lesson.ghost_per_key };
    const guided = i < lesson.guided && lesson.kind !== "test";
    const guide = guideOn ?? (vim.keyboard === "always" || (vim.keyboard === "learning" && guided));
    const spent = results.reduce((n, r) => n + (r && !r.nv ? r.ms : 0), 0);
    // the lesson's ghost and goal count the reps that score, the same reps as its keys and time (and as the server's)
    const scoredReps = lesson.reps.filter((r) => r.verify && r.stars);
    const lessonGhost = scoredReps.reduce((n, r) => n + ghostOf(r, ghost), 0);
    const lessonGoal = goalMs(lessonGhost, true);
    const habits = track.kind === "practice" ? vim.habits_practice : vim.habits_lessons;
    const focusEditor = () => setTimeout(() => pane.current?.focus(), 0);

    // the reps sent and not yet stored: the run waits for them, or the server would count a rep as missing
    const sending = useRef<Promise<unknown>[]>([]);
    const post = useCallback(
        (r: VimRep, o: Outcome) => {
            const sent = api.vimRep({
                rep_id: r.id,
                run_key: runKey.current,
                source: "lesson",
                done: o.done,
                skipped: o.skipped,
                keys: o.keys,
                effort: o.effort,
                ms: o.ms,
                first_key_ms: o.firstKeyMs,
                stopped: o.stopped.length,
                typed: o.typed.map((k) => k.key),
            }).catch(() => undefined);
            sending.current.push(sent);
        },
        [],
    );

    const record = (o: RepResult) => setResults((all) => Object.assign([...all], { [i]: o }));

    // back to the rep: a fresh editor from the start text, so the rep can be done again
    const retry = useCallback(() => {
        setPhase("rep");
        pane.current?.restart();
    }, []);

    // the ghost plays the rep; mid-rep the rep then starts again for you, after it the sheet comes back
    const watch = () => pane.current?.watch(phase === "rep" ? () => pane.current?.restart() : undefined);

    const advance = useCallback(() => {
        if (i + 1 < lesson.reps.length) {
            setI(i + 1);
            setPhase("rep");
            return;
        }
        setPhase("result");
    }, [i, lesson.reps.length]);

    // the run, once the result shows
    useEffect(() => {
        if (phase !== "result" || finish) return;
        // shown at once, then as the server works it out from the reps it stored
        const completed = lesson.reps.filter((r) => r.verify).every((r) => results[lesson.reps.indexOf(r)]?.done && !results[lesson.reps.indexOf(r)]?.skipped);
        const tally = totals(scoredReps.map((r) => results[lesson.reps.indexOf(r)]), completed, lessonGoal, lessonGhost);
        setFinish({ stars: lesson.stars_on && scoredReps.length ? starsFor(tally) : null, nextOpen: false });
        void Promise.all(sending.current)
            .then(() => api.vimRun({ run_key: runKey.current, lesson_id: lesson.id }))
            .then((res) => {
                setFinish({ stars: res.stars, nextOpen: res.next?.state !== "locked" && !!res.next });
                void qc.invalidateQueries({ queryKey: ["vim"] });
                void qc.invalidateQueries({ queryKey: ["vim-lesson"] });
            })
            .catch(() => undefined);
    }, [phase, finish, lesson, results, lessonGoal, lessonGhost, scoredReps, qc]);

    // F5 restart, F6 skip, F7 watch the ghost, Enter next: before the editor sees them
    useEffect(() => {
        const key = (e: KeyboardEvent) => {
            // the browser never reloads, searches or turns on caret browsing here, even with the settings open
            if (e.key === "F5" || e.key === "F6" || e.key === "F7") e.preventDefault();
            if (open) return;
            if (e.key === "F7" && phase !== "result" && rep.verify) {
                e.stopPropagation();
                watch();
            } else if (e.key === "Escape" && watching) {
                e.preventDefault();
                e.stopPropagation();
                if (phase === "rep") pane.current?.restart();
                else pane.current?.stopWatching();
            } else if (e.key === "F5") {
                e.stopPropagation();
                if (phase === "rep") pane.current?.restart();
                if (phase === "sheet") retry();
            } else if (e.key === "F6" && phase === "rep") {
                e.preventDefault();
                e.stopPropagation();
                if (!rep.verify) return advance();
                const o = { ...pane.current!.snapshot(), skipped: true };
                post(rep, o);
                record(o);
                advance();
            } else if (e.key === "Enter" && (phase === "sheet" || (phase === "rep" && !rep.verify))) {
                e.preventDefault();
                e.stopPropagation();
                if (!rep.verify) record({ ...EMPTY, nv: true });
                advance();
            }
        };
        addEventListener("keydown", key, true);
        return () => removeEventListener("keydown", key, true);
    });

    const onDone = (o: Outcome) => {
        post(rep, o);
        record(o);
        setPhase("sheet");
    };

    const back = { to: "/vim/$track" as const, params: { track: track.id }, search: { s: section.id } };
    const dotClass = (k: number) => {
        const r = results[k];
        if (k === i && phase !== "result") return phase === "sheet" && r ? (r.keys > r.par ? "over" : "ok") : "cur";
        if (!r) return lesson.reps[k]!.verify ? "" : "nv";
        if (r.nv) return "nv";
        if (r.skipped) return "skip";
        return r.keys > r.par ? "over" : "ok";
    };
    const done = results.filter((r) => r?.done).length;
    return (
        <div className={`vm-drill vm-page${phase === "result" ? " scroll" : ""}`}>
            <header className="vm-dbar">
                <Link className="vm-back" {...back} aria-label={`Back to ${track.title}, ${section.title}`}>
                    <Icon name="back" size={22} />
                    <span>{lesson.n}. {lesson.title}</span>
                    <small>{track.title} · {section.title}{phase === "result" ? " · done" : ""}</small>
                </Link>
                <span className="vm-sp" />
                {phase !== "result" && (
                    <span className="vm-dots" role="img" aria-label={`Rep ${i + 1} of ${lesson.reps.length}; ${done} done`}>
                        {lesson.reps.map((_, k) => <i key={k} className={dotClass(k)} />)}
                    </span>
                )}
                <span className="vm-sp" />
                {phase !== "result" && (
                    <>
                        <button type="button" className={`vm-ib${info ? " on" : ""}`} aria-label="About this lesson" aria-pressed={info} onMouseDown={(e) => e.preventDefault()} onClick={() => { setInfo(!info); focusEditor(); }}><Icon name="info" /></button>
                        <button type="button" className="vm-ib" aria-label="Restart this rep (F5)" title="Restart this rep (F5)" onMouseDown={(e) => e.preventDefault()} onClick={() => (phase === "sheet" ? retry() : pane.current?.restart())}><Icon name="restart" /></button>
                        <button type="button" className={`vm-ib${guide ? " on" : ""}`} aria-label="Keyboard guide" aria-pressed={guide} onMouseDown={(e) => e.preventDefault()} onClick={() => { setGuideOn(!guide); focusEditor(); }}><Icon name="keyboard" /></button>
                    </>
                )}
                <button type="button" ref={gear} className={`vm-ib${open ? " open" : ""}`} aria-label="Settings and good habits" aria-expanded={open} onClick={() => setOpen(!open)}><Icon name="gear" /></button>
                {open && <SettingsPopover onClose={() => { setOpen(false); focusEditor(); }} anchor={gear} />}
            </header>
            {phase === "result" ? (
                <Result view={view} results={results} finish={finish} goal={lessonGoal} ghost={lessonGhost} again={again} />
            ) : (
                <>
                    <section className="vm-goal" aria-label="Goal">
                        <span className={`vm-eb${phase === "sheet" && results[i] && results[i]!.keys > results[i]!.par ? " over" : ""}`}>
                            Rep {i + 1}{phase === "sheet" ? ` · done · ${results[i]!.keys > results[i]!.par ? "over par" : "at par"}` : guided ? " · guided" : ""}{!rep.verify ? " · in your own Neovim" : ""}
                        </span>
                        <p><Goal text={rep.goal} /></p>
                        {watching && <span className="vm-dim">watching the ghost · Esc stops</span>}
                        {guide && rep.verify && phase === "rep" && <GuideLine par={rep.par} />}
                        {guided && i === lesson.guided - 1 && phase === "rep" && <span className="vm-dim">the keys hide from the next rep</span>}
                    </section>
                    {info && (
                        <section className="vm-goal" aria-label="About this lesson" style={{ display: "grid" }}>
                            <p style={{ fontSize: 15, fontWeight: 400, color: "var(--mut)", maxWidth: "80ch" }}><Goal text={lesson.why} /></p>
                            {lesson.config_note && <p className="vm-dim" style={{ fontSize: 13, fontWeight: 400 }}><Goal text={lesson.config_note} /></p>}
                        </section>
                    )}
                    {rep.verify ? (
                        <DrillPane ref={pane} rep={rep} ghost={ghost} settings={vim} size={size} lineHeight={editor.line_height} guide={guide && phase === "rep"} onWatch={setWatching} habits={habits} countsLearned={view.counts_learned} file={bufferName(rep)} onDone={onDone} clock={{ spent, goal: lessonGoal }}>
                            {phase === "sheet" && !watching && results[i] && <Sheet rep={rep} o={results[i]!} n={i + 1} starsOn={lesson.stars_on && rep.stars} onNext={advance} onRetry={retry} onWatch={watch} last={i + 1 === lesson.reps.length} />}
                        </DrillPane>
                    ) : (
                        <NeovimCard rep={rep} onNext={() => { record({ ...EMPTY, nv: true }); advance(); }} />
                    )}
                </>
            )}
        </div>
    );
}

const EMPTY: Outcome = { done: false, skipped: false, keys: 0, par: 0, effort: 0, parEffort: 0, ms: 0, firstKeyMs: null, ghostMs: 0, goalMs: 0, typed: [], stopped: [], hints: [], stars: 0 };

const ghostOf = (r: VimRep, g: { pause: number; key: number }) => ghostMs(parCount(r.par), g.pause, g.key);

function totals(os: (Outcome | undefined)[], done: boolean, goal: number, ghost: number): Tally {
    return { done, keys: os.reduce((n, o) => n + (o?.keys ?? 0), 0), par: os.reduce((n, o) => n + (o?.par ?? 0), 0), ms: os.reduce((n, o) => n + (o?.ms ?? 0), 0), goal, ghost };
}

/** A rep with no check the drill could run, done in your own Neovim. */
function NeovimCard({ rep, onNext }: { rep: VimRep; onNext: () => void }) {
    return (
        <section className="vm-win" aria-label="A rep for your own Neovim">
            <div className="vm-bl"><span className="on">in your own Neovim</span></div>
            <div className="vm-nv">
                <h2>Do this one in your own Neovim</h2>
                <p>It has nothing the drill can check, so it is not scored here. Start from this file with the cursor on line {rep.cursor[0]}, column {rep.cursor[1]}:</p>
                <pre>{rep.start}</pre>
                <p>The keys:</p>
                <span className="vm-keys">{parTokens(rep.par).map((t, k) => <Kc key={k} k={t.keys} cls={t.text ? "" : "new"} />)}</span>
                <div className="vm-acts"><button type="button" className="vm-btn" onClick={onNext}>Done, next <kbd>Enter</kbd></button></div>
            </div>
        </section>
    );
}

function Sheet({ rep, o, n, starsOn, onNext, onRetry, onWatch, last }: { rep: VimRep; o: Outcome; n: number; starsOn: boolean; onNext: () => void; onRetry: () => void; onWatch: () => void; last: boolean }) {
    const over = o.keys > o.par;
    const yours = compress(o.typed.map((k) => (k.key === " " ? "<Space>" : k.key)));
    const split = timeSplitFrom(o);
    const total = Math.max(1, split.deciding + split.moving + split.typing);
    const first = useRef<HTMLButtonElement>(null);
    useEffect(() => {
        first.current?.focus({ preventScroll: true });
    }, []);
    return (
        <div className={`vm-sheet${over ? " over" : ""}`} role="region" aria-label="How this rep went" data-testid="vim-sheet">
            <div className="vm-acts" style={{ justifyContent: "space-between" }}>
                <b style={{ fontSize: 17 }}>{o.keys} keys and {(o.ms / 1000).toFixed(1)} s. Par is {o.par}; the ghost took {(o.ghostMs / 1000).toFixed(1)} s.</b>
                {starsOn && <StarRow n={o.stars} />}
            </div>
            <div className="vm-cmp">
                <div>
                    <h3>Your keys · {o.keys}</h3>
                    <div className="vm-keys">{yours.map((y, k) => <Kc key={k} k={y.key} n={y.n} cls={over && y.n >= 3 && WASTE.has(y.key) ? "waste" : ""} />)}</div>
                    <p>Effort {(o.effort / 10).toFixed(1)} against par's {(o.parEffort / 10).toFixed(1)}{o.stopped.length ? `; ${habitsLine(o.stopped)} (${[...new Set(o.stopped.map((x) => x.key))].join(" ")})` : ""}.</p>
                    {o.stopped.some((x) => x.passed && x.why !== "limit") && <p>Arrow keys, clicks and held keys move one step at a time; the keys on the right get there in fewer.</p>}
                    {o.stopped.some((x) => x.passed && x.why === "limit") && <p>A motion pressed four times in a second has a shorter form with a count, like <Kc k={`4${o.stopped.find((x) => x.why === "limit")!.key}`} />.</p>}
                    {o.hints.length > 0 && <p><HintLine hints={o.hints} /></p>}
                </div>
                <div>
                    <h3>{over ? "A shorter way" : "Par"} · {o.par}</h3>
                    <div className="vm-keys">{parTokens(rep.par).map((t, k) => <Kc key={k} k={t.keys} cls={over && !t.text ? "good" : ""} />)}</div>
                    <p>{over ? `${o.keys - o.par} keys over par. Par uses only keys taught so far.` : o.keys < o.par ? "Under par: fewer keys than the route the lesson had in mind." : "At par."}</p>
                </div>
            </div>
            <div className="vm-split" role="img" aria-label={`${(split.deciding / 1000).toFixed(1)} seconds deciding, ${(split.moving / 1000).toFixed(1)} seconds moving, ${(split.typing / 1000).toFixed(1)} seconds typing`}>
                <SplitPart share={split.deciding / total} bg="color-mix(in oklab, var(--fg) 13%, transparent)" label={`deciding ${(split.deciding / 1000).toFixed(1)} s`} />
                <SplitPart share={split.moving / total} bg="color-mix(in oklab, var(--warn) 30%, transparent)" label={`moving ${(split.moving / 1000).toFixed(1)} s`} />
                <SplitPart share={split.typing / total} bg="color-mix(in oklab, var(--vc) 30%, transparent)" label={`typing ${(split.typing / 1000).toFixed(1)} s`} />
            </div>
            <div className="vm-acts">
                <button type="button" ref={first} className="vm-btn" onClick={onNext}>{last ? "See the result" : "Next rep"} <kbd>Enter</kbd></button>
                <button type="button" className="vm-btn sec" onClick={onRetry}>Try rep {n} again <kbd>F5</kbd></button>
                <button type="button" className="vm-btn sec" onClick={onWatch}>Watch the ghost <kbd>F7</kbd></button>
            </div>
        </div>
    );
}

/** One part of the time bar: its label inside when it fits whole, else only in the tooltip (never cut off). */
function SplitPart({ share, bg, label }: { share: number; bg: string; label: string }) {
    const box = useRef<HTMLSpanElement>(null);
    const [fits, setFits] = useState(true);
    useLayoutEffect(() => {
        const el = box.current;
        const text = el?.firstElementChild as HTMLElement | null;
        if (!el || !text) return;
        const check = () => {
            const pad = parseFloat(getComputedStyle(el).paddingLeft) + parseFloat(getComputedStyle(el).paddingRight);
            setFits(text.offsetWidth + pad <= el.clientWidth + 0.5);
        };
        check();
        const watch = new ResizeObserver(check);
        watch.observe(el);
        return () => watch.disconnect();
    }, [label, share]);
    return (
        <span ref={box} title={label} data-fits={fits ? "" : undefined} style={{ width: `${100 * share}%`, background: bg }}>
            <b style={{ visibility: fits ? "visible" : "hidden" }}>{label}</b>
        </span>
    );
}

/** Where the time went, from the moment the rep was shown (the typed keys carry absolute times). */
function timeSplitFrom(o: Outcome) {
    const t0 = o.typed.length ? o.typed[0]!.t - (o.firstKeyMs ?? 0) : 0;
    return timeSplit(o.typed, t0, t0 + o.ms);
}

function Result({ view, results, finish, goal, ghost, again }: { view: VimLessonView; results: (RepResult | undefined)[]; finish: { stars: number | null; nextOpen: boolean } | null; goal: number; ghost: number; again: () => void }) {
    const { lesson, track, next } = view;
    const rows = lesson.reps.map((r, k) => ({ r, o: results[k] }));
    const scored = rows.filter((x) => x.r.verify && x.r.stars);
    const completed = rows.filter((x) => x.r.verify).every((x) => x.o?.done && !x.o.skipped);
    const t = totals(scored.map((x) => x.o), completed, goal, ghost);
    const stars = finish ? finish.stars : lesson.stars_on && scored.length ? starsFor(t) : null;
    const want = nextStar(t);
    const deciding = scored.reduce((n, x) => n + (x.o?.firstKeyMs ?? 0), 0);
    const doneReps = rows.filter((x) => x.o?.done).length;
    const epm = t.ms ? (doneReps * 60_000) / t.ms : 0;
    const ghostRpm = ghost ? (scored.length * 60_000) / ghost : 0;
    const steps: [string, string][] = [["★", "every rep done"], ["★★", "keys within 25% of par"], ["★★★", `within 5% of par · ${Math.floor(t.par * 1.05)} keys`], ["★★★★", `and under ${mmss(goal)}`], ["★★★★★", "and faster than the ghost"]];
    const back = { to: "/vim/$track" as const, params: { track: track.id }, search: { s: view.section.id } };
    return (
        <main className="vm-res" data-testid="vim-result">
            <section className="vm-res-hero">
                {stars !== null && <StarRow n={stars} big />}
                <h1>{lesson.title}, {completed ? "done" : "not finished"}.</h1>
                <p>
                    {!rows.some((x) => x.r.verify) ? <>Every rep of this lesson is for your own Neovim, so none is scored here.</> : completed ? <>Every rep done, with <b>{t.keys} keys</b> where {t.par} would do{want ? <>. The next star: <b>{want}</b>.</> : ", faster than the ghost."}</> : <>Some reps were skipped: finish every rep for a star.</>}
                    {rows.some((x) => x.r.verify) && rows.some((x) => !x.r.verify) && <> {rows.filter((x) => !x.r.verify).length} reps were for your own Neovim and are not scored.</>}
                </p>
                <div className="vm-acts">
                    {next && finish?.nextOpen && <Link className="vm-btn" to="/vim/$track/$lesson" params={{ track: track.id, lesson: next.n }}>Next: {track.kind === "practice" ? "level" : "lesson"} {next.n}, {next.title}</Link>}
                    <button type="button" className={`vm-btn${next && finish?.nextOpen ? " sec" : ""}`} onClick={again}>Retry {track.kind === "practice" ? "level" : "lesson"} {lesson.n}</button>
                    <Link className="vm-btn sec" {...back}>Back to {track.title}</Link>
                </div>
            </section>
            {lesson.stars_on && stars !== null && (
                <section className="vm-ladder" aria-label="How stars are earned">
                    {steps.map(([s, what], k) => <div key={s} className={stars !== null && k < stars ? "got" : stars === k ? "next" : ""}><b>{s}</b>{what}</div>)}
                </section>
            )}
            {scored.length > 0 && <dl className="vm-tiles">
                <div><dt>Keys</dt><dd>{t.keys} <small>par {t.par}</small></dd></div>
                <div><dt>Time</dt><dd>{mmss(t.ms)} <small>goal {mmss(goal)}</small></dd></div>
                <div><dt>Ghost</dt><dd>{mmss(ghost)}</dd></div>
                <div><dt>Deciding</dt><dd>{Math.round(deciding / 1000)}<small>s · {t.ms ? Math.round((100 * deciding) / t.ms) : 0}%</small></dd></div>
                <div><dt>Reps a minute</dt><dd>{epm.toFixed(1)} <small>ghost {ghostRpm.toFixed(1)}</small></dd></div>
            </dl>}
            <section className="vm-tblw">
                <table className="vm-tbl">
                    <thead><tr><th>Rep</th><th>Goal</th><th>Your keys</th><th>Par</th><th>Time</th><th>Ghost</th><th>Par route</th></tr></thead>
                    <tbody>
                        {rows.map(({ r, o }, k) => {
                            const over = !!o && o.done && o.keys > o.par;
                            return (
                                <tr key={r.id} className={over ? "over" : ""}>
                                    <td className="m">{k + 1}</td>
                                    <td><Goal text={r.goal} /></td>
                                    <td className="m k">{!r.verify ? "Neovim" : !o ? "–" : o.skipped ? "skipped" : `${o.keys}  ${compress(o.typed.map((x) => x.key)).slice(0, 8).map((y) => (y.n > 1 ? `${y.key}×${y.n}` : y.key)).join(" ")}`}</td>
                                    <td className="m">{r.verify && o ? o.par : ""}</td>
                                    <td className="m">{o && r.verify && !o.skipped ? mmss(o.ms) : ""}</td>
                                    <td className="m" style={{ color: "var(--dim)" }}>{o && r.verify ? mmss(o.ghostMs) : ""}</td>
                                    <td className="m better">{over || !r.verify ? r.par : ""}</td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </section>
        </main>
    );
}
