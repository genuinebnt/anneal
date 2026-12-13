// Speed tests (mockup docs/mockups/vim-speed-tests.html): choose 1, 3 or 5 minutes, edit reps never played against the clock,
// and read the result in edits a minute. The clock starts with the first key; a rep still open at the end does not count. A
// test ended early is not recorded, though its reps still count towards the key stats and review.
import { Link } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { Header } from "../../components/Header";
import { api, type VimPracticeRep, type VimRepResult, type VimSpeed as SpeedData, type VimSpeedTest } from "../../api";
import { parRepeats } from "../../vim/habits";
import { parKeys, parTokens } from "../../vim/par";
import { best, chips, firstRep, furthestOver, perMinute } from "../../vim/speed";
import { DrillPane, Goal, bufferName, type Outcome, type PaneHandle } from "./DrillPane";
import { Icon, Kc, mmss, useDrillSettings } from "./shared";

const LENGTHS = [1, 3, 5] as const;
const WORDS: Record<number, string> = { 1: "one", 3: "three", 5: "five" };
/** How long after the result shows before Enter can start another: the last Vim command may end in Enter. */
const ARM_MS = 800;

type Played = { rep: VimPracticeRep; o: Outcome };
/** A rep's result on its way to the server. */
type Sending = { body: VimRepResult; sent: boolean; done: Promise<void> };
type Ended = { runKey: string; minutes: number; full: boolean; elapsed: number; played: Played[]; sending: Sending[]; before: VimSpeedTest[] };

export function VimSpeed() {
    const q = useQuery({ queryKey: ["vim-speed"], queryFn: api.vimSpeed, staleTime: Infinity, refetchOnMount: "always" });
    const { ready } = useDrillSettings();
    const [minutes, setMinutes] = useState<number>(3);
    const [running, setRunning] = useState<{ runKey: string; data: SpeedData } | null>(null);
    const [ended, setEnded] = useState<Ended | null>(null);
    const start = () => {
        if (q.isFetching) return;
        // nothing left to test on: the start page says so
        if (!q.data?.reps.length) return back();
        setEnded(null);
        setRunning({ runKey: `speed-${crypto.randomUUID()}`, data: q.data });
    };
    const back = () => {
        setRunning(null);
        setEnded(null);
        void q.refetch();
    };
    if (running && !ended) return <Running key={running.runKey} runKey={running.runKey} data={running.data} minutes={minutes} onEnd={setEnded} onLeave={back} />;
    return (
        <>
            <Header area="vim" />
            <main className="page vm-page vm-stats vm-speed">
                {ended ? (
                    <Result key={ended.runKey} e={ended} again={start} back={back} loading={q.isFetching} />
                ) : q.isError ? (
                    <p className="vm-note" role="alert">Speed tests could not be loaded. <button type="button" className="cb-link" onClick={() => void q.refetch()}>Try again</button></p>
                ) : !q.data || !ready ? (
                    <div className="vm-skel" aria-label="Loading"><i /><i /><i /></div>
                ) : (
                    <Start data={q.data} minutes={minutes} setMinutes={setMinutes} start={start} loading={q.isFetching} />
                )}
            </main>
        </>
    );
}

const dateOf = (day: string) => new Date(`${day}T00:00`);
const shortDate = (day: string) => dateOf(day).toLocaleDateString(undefined, { day: "numeric", month: "short" });
function ago(day: string): string {
    const days = Math.round((new Date().setHours(0, 0, 0, 0) - dateOf(day).getTime()) / 86_400_000);
    return days <= 0 ? "today" : days === 1 ? "yesterday" : `${days} days ago`;
}
const rate = (t: VimSpeedTest) => perMinute(t.edits, t.minutes).toFixed(1);
const percent = (n: number, of: number) => (of ? Math.round((100 * n) / of) : 0);

function Start({ data, minutes, setMinutes, start, loading }: { data: SpeedData; minutes: number; setMinutes: (m: number) => void; start: () => void; loading: boolean }) {
    const go = useRef<HTMLButtonElement>(null);
    useEffect(() => {
        go.current?.focus({ preventScroll: true });
    }, [minutes]);
    const last = data.tests.at(-1);
    const expected = last && last.edits > 0 ? Math.round((last.edits / last.minutes) * minutes) : null;
    const ofLength = data.tests.filter((t) => t.minutes === minutes).slice(-6);
    return (
        <>
            <div>
                <h1>One number: edits a minute.</h1>
                <p className="vm-speed-lead">Like a typing test. Reps you have never played, using only keys from lessons you have passed. No guide, no ghost keys, good habits strict. A rep still open when the time runs out does not count.</p>
            </div>
            <div className="vm-picks" role="radiogroup" aria-label="Length of the test">
                {LENGTHS.map((m) => {
                    const b = best(data.tests, m);
                    return (
                        <button key={m} type="button" role="radio" aria-checked={m === minutes} className={`vm-pick${m === minutes ? " on" : ""}`} onClick={() => setMinutes(m)}>
                            <b>{m} min</b>
                            <span>{b ? `best ${rate(b)} · ${ago(b.day)}` : "not taken yet"}</span>
                        </button>
                    );
                })}
            </div>
            {data.available === 0 ? (
                <section className="vm-empty" style={{ marginTop: 0 }}>
                    <h2>No new reps to test you on</h2>
                    <p>A test uses reps you have never played, with keys you have learned. Pass another lesson or open another practice level and there are more.</p>
                    <Link className="vm-btn" to="/vim">Choose a lesson</Link>
                </section>
            ) : (
                <div className="vm-acts" style={{ gap: "10px 18px" }}>
                    <button ref={go} type="button" className="vm-btn" onClick={start} disabled={loading}>Start {minutes}:00 <kbd>Enter</kbd></button>
                    <span className="vm-mono vm-dim" style={{ fontSize: 12.5 }}>
                        the clock starts with your first key{expected ? ` · about ${expected} reps` : ""}{data.available < minutes * 15 ? ` · only ${data.available} new reps left` : ""}
                    </span>
                </div>
            )}
            <div className="vm-grid2">
                <section className="vm-panel">
                    <h2>{minutes} minute tests <small>edits a minute</small></h2>
                    {ofLength.length ? <Trend tests={ofLength} /> : <p className="vm-dim">No {WORDS[minutes]} minute test yet.</p>}
                </section>
                <section className="vm-panel vm-tblx">
                    <h2>Recent tests</h2>
                    {data.tests.length ? (
                        <table className="vm-tbl">
                            <thead><tr><th>When</th><th>Length</th><th>Edits a minute</th><th>At par</th><th>Keys over</th></tr></thead>
                            <tbody>
                                {data.tests.slice(-5).reverse().map((t) => (
                                    <tr key={t.at}>
                                        <td className="m">{shortDate(t.day)}</td>
                                        <td className="m">{t.minutes} min</td>
                                        <td className="m">{rate(t)}</td>
                                        <td className="m">{percent(t.at_par, t.edits)}%</td>
                                        <td className="m">+{t.keys_over}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    ) : (
                        <p className="vm-dim">Your tests are listed here.</p>
                    )}
                </section>
            </div>
        </>
    );
}

/** Edits a minute over the last tests of one length, the latest marked. */
function Trend({ tests }: { tests: VimSpeedTest[] }) {
    const ys = tests.map((t) => perMinute(t.edits, t.minutes));
    const max = Math.max(...ys) * 1.15 || 1;
    const x = (i: number) => (ys.length === 1 ? 220 : 40 + (i * 380) / (ys.length - 1));
    const y = (v: number) => 130 - (v / max) * 110;
    const at = ys.length - 1;
    return (
        <svg className="vm-chart" viewBox="0 0 440 150" role="img" aria-label={`Edits a minute over ${ys.length} ${ys.length === 1 ? "test" : "tests"}: from ${ys[0]!.toFixed(1)} to ${ys[at]!.toFixed(1)}`}>
            <line x1="30" y1="130" x2="430" y2="130" stroke="var(--line2)" />
            <polyline fill="none" stroke="var(--vc)" strokeWidth="2.5" points={ys.map((v, i) => `${x(i)},${y(v)}`).join(" ")} />
            <circle cx={x(at)} cy={y(ys[at]!)} r="4.5" fill="var(--vc)" />
            <text x={x(at)} y={y(ys[at]!) - 10} textAnchor="end" fontSize="13" fontWeight="700" fill="var(--fg)">{ys[at]!.toFixed(1)}</text>
            {ys.length > 1 && <text x="40" y="146" fontSize="11" fill="var(--dim)">{ys.length} tests ago</text>}
            <text x={x(at)} y="146" textAnchor="end" fontSize="11" fill="var(--dim)">last</text>
        </svg>
    );
}

/** The test itself, in focus mode: the clock, the goal and the editor. */
function Running({ runKey, data, minutes, onEnd, onLeave }: { runKey: string; data: SpeedData; minutes: number; onEnd: (e: Ended) => void; onLeave: () => void }) {
    const { vim, editor, size } = useDrillSettings();
    const total = minutes * 60_000;
    const [i, setI] = useState(0);
    const [began, setBegan] = useState<number | null>(null);
    const [, setTick] = useState(0);
    const pane = useRef<PaneHandle>(null);
    const played = useRef<Played[]>([]);
    const sending = useRef<Sending[]>([]);
    const startedAt = useRef<number | null>(null);
    const over = useRef(false);
    const rep = data.reps[i]!;
    // focus mode starts at the top, wherever the page before it was scrolled to
    useEffect(() => {
        scrollTo(0, 0);
    }, []);

    const begin = () => {
        if (startedAt.current !== null) return;
        startedAt.current = performance.now();
        setBegan(startedAt.current);
    };
    const elapsed = () => (startedAt.current === null ? 0 : performance.now() - startedAt.current);
    const finish = useCallback(
        (full: boolean) => {
            if (over.current) return;
            over.current = true;
            onEnd({ runKey, minutes, full, elapsed: full ? total : elapsed(), played: played.current, sending: sending.current, before: data.tests });
        },
        [onEnd, runKey, minutes, total, data.tests],
    );

    const record = (o: Outcome) => {
        const times = i === 0 && !o.skipped ? firstRep(o.ms, o.firstKeyMs) : { ms: o.ms, firstKeyMs: o.firstKeyMs };
        const body: VimRepResult = { rep_id: rep.id, run_key: runKey, source: "practice", done: o.done, skipped: o.skipped, keys: o.keys, effort: o.effort, ms: times.ms, first_key_ms: times.firstKeyMs, stopped: o.stopped.length, typed: o.typed.map((k) => k.key) };
        const s: Sending = { body, sent: false, done: Promise.resolve() };
        s.done = api.vimRep(body).then(
            () => void (s.sent = true),
            () => undefined,
        );
        sending.current.push(s);
        played.current.push({ rep, o: { ...o, ...times } });
        // no rep left to show: the test ends here, short of its time
        if (i + 1 >= data.reps.length) finish(false);
        else setI(i + 1);
    };
    const onDone = (o: Outcome) => {
        if (over.current) return;
        // finished after the time ran out (a hidden tab's timers are late): it does not count
        if (startedAt.current !== null && elapsed() > total) finish(true);
        else record(o);
    };

    useEffect(() => {
        if (began === null) return;
        const end = setTimeout(() => finish(true), Math.max(0, began + total - performance.now()));
        const tick = setInterval(() => setTick((n) => n + 1), 200);
        return () => {
            clearTimeout(end);
            clearInterval(tick);
        };
    }, [began, total, finish]);

    useEffect(() => {
        const key = (e: KeyboardEvent) => {
            if (!["F5", "F6", "F7", "F9"].includes(e.key)) return;
            e.preventDefault();
            e.stopPropagation();
            if (e.key === "F9") finish(false);
            else if (e.key === "F5") pane.current?.restart();
            else if (e.key === "F6") {
                begin();
                record({ ...pane.current!.snapshot(), skipped: true });
            }
        };
        addEventListener("keydown", key, true);
        return () => removeEventListener("keydown", key, true);
    });

    const left = Math.max(0, total - elapsed());
    const edits = played.current.filter((p) => !p.o.skipped).length;
    return (
        <div className="vm-drill vm-page" style={{ "--vc": "var(--vio)" } as React.CSSProperties}>
            <header className="vm-dbar">
                <button type="button" className="vm-back" onClick={onLeave} aria-label="Leave the test">
                    <Icon name="back" size={22} />
                    <span><span className="vm-wide">Speed test · </span>{minutes} min</span>
                </button>
                <span className="vm-sp" />
                <span className="vm-clock" role="timer" data-testid="vim-clock">{mmss(Math.ceil(left / 1000) * 1000)}</span>
                <span className="vm-mono vm-dim" data-testid="vim-edits" style={{ whiteSpace: "nowrap" }}><b style={{ color: "var(--fg)" }}>{edits}</b> {edits === 1 ? "edit" : "edits"}</span>
                <span className="vm-sp" />
                <button type="button" className="vm-stopbtn" onClick={() => finish(false)}>End <kbd>F9</kbd></button>
            </header>
            <div className="vm-drain" aria-hidden="true"><i style={{ width: `${(left / total) * 100}%` }} /></div>
            <section className="vm-goal" aria-label="Goal">
                <span className="vm-eb">Rep {i + 1}</span>
                <p><Goal text={rep.goal} /></p>
            </section>
            <DrillPane ref={pane} test onKey={begin} habits="strict" countsLearned={data.counts_learned} rep={rep} ghost={{ pause: rep.lesson.ghost_pause, key: rep.lesson.ghost_per_key }} settings={vim} size={size} lineHeight={editor.line_height} guide={false} file={bufferName(rep)} onDone={onDone} />
        </div>
    );
}

/** Saves the test: the reps that did not arrive are sent again, then the test is recorded. */
async function save(e: Ended) {
    await Promise.all(e.sending.map((s) => s.done));
    for (const s of e.sending.filter((s) => !s.sent)) {
        await api.vimRep(s.body);
        s.sent = true;
    }
    if (e.full && e.sending.length) await api.vimSpeedDone({ run_key: e.runKey, minutes: e.minutes });
}

function Result({ e, again, back, loading }: { e: Ended; again: () => void; back: () => void; loading: boolean }) {
    const qc = useQueryClient();
    const [state, setState] = useState<"saving" | "saved" | "failed">("saving");
    const once = useRef(false);
    const go = useRef<HTMLButtonElement>(null);
    useEffect(() => {
        scrollTo(0, 0);
    }, []);
    const run = useCallback(() => {
        setState("saving");
        save(e).then(
            () => {
                setState("saved");
                // the next test draws from what is left, and the stats have moved
                for (const key of ["vim-speed", "vim", "vim-stats", "vim-practice"]) void qc.invalidateQueries({ queryKey: [key] });
            },
            () => setState("failed"),
        );
    }, [e, qc]);
    useEffect(() => {
        if (once.current) return;
        once.current = true;
        run();
    }, [run]);
    useEffect(() => {
        const id = setTimeout(() => go.current?.focus({ preventScroll: true }), ARM_MS);
        return () => clearTimeout(id);
    }, [state]);

    const done = e.played.filter((p) => !p.o.skipped);
    const skipped = e.played.length - done.length;
    const atPar = done.filter((p) => p.o.keys <= p.o.par).length;
    const keysOver = done.reduce((n, p) => n + Math.max(0, p.o.keys - p.o.par), 0);
    const pauses = done.flatMap((p) => (p.o.firstKeyMs === null ? [] : [p.o.firstKeyMs]));
    const pause = pauses.length ? pauses.reduce((a, b) => a + b, 0) / pauses.length : null;
    const prior = best(e.before, e.minutes);
    const now = perMinute(done.length, e.minutes);
    const diff = prior ? Math.round((now - perMinute(prior.edits, prior.minutes)) * 10) / 10 : null;
    const worst = furthestOver(done.map((p) => ({ ...p, keys: p.o.keys, par: p.o.par })));
    const keys = [...new Set(worst.flatMap((p) => p.rep.keys))];
    const length = `${WORDS[e.minutes]} minute test`;
    return (
        <>
            <div>
                <h1>{e.full ? `${now.toFixed(1)} edits a minute.` : `${done.length} ${done.length === 1 ? "edit" : "edits"} in ${mmss(e.elapsed)}.`}</h1>
                <p className="vm-speed-lead">
                    {!e.full ? (
                        "Ended early, so it is not recorded as a test. The reps you did still count towards your key stats and review."
                    ) : (
                        <>
                            {diff === null ? `Your first ${length}. ` : diff > 0 ? <span className="vm-up">{diff.toFixed(1)} faster than your best {length}. </span> : diff === 0 ? `Level with your best ${length}. ` : `${(-diff).toFixed(1)} under your best ${length}. `}
                            {done.length} {done.length === 1 ? "edit" : "edits"}, {atPar} of them at par.
                        </>
                    )}
                </p>
                {state === "failed" && (
                    <p className="vm-note" role="alert">This test could not be saved. <button type="button" className="cb-link" onClick={run}>Try again</button></p>
                )}
            </div>
            <dl className="vm-tiles" aria-label="This test">
                {e.full && <div><dt>Edits a minute</dt><dd>{now.toFixed(1)}{prior && <small> best was {rate(prior)}</small>}</dd></div>}
                <div><dt>At par</dt><dd>{percent(atPar, done.length)}<small>%</small></dd></div>
                <div><dt>Keys over par</dt><dd>+{keysOver}</dd></div>
                <div><dt>Pause before a key</dt><dd>{pause === null ? "–" : (pause / 1000).toFixed(1)}<small>s</small></dd></div>
                <div><dt>Skipped</dt><dd>{skipped}</dd></div>
            </dl>
            {done.length > 0 && (
                <section className="vm-panel vm-tblx">
                    <h2>Where the keys went <small>the reps furthest over par</small></h2>
                    {worst.length ? (
                        <table className="vm-tbl">
                            <thead><tr><th>Goal</th><th>Your keys</th><th>Par</th></tr></thead>
                            <tbody>
                                {worst.map(({ rep, o }) => (
                                    <tr key={rep.id}>
                                        <td><Goal text={rep.goal} /></td>
                                        <td><span className="vm-keys">{chips(o.typed, o.hints.map((h) => h.slow), parRepeats(parKeys(rep.par))).map((c, i) => <Kc key={i} k={c.key} n={c.n} cls={c.waste ? "waste" : ""} />)}</span></td>
                                        <td><span className="vm-keys">{parTokens(rep.par).map((t, i) => <Kc key={i} k={t.keys} cls={t.text ? "" : "good"} />)}</span></td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    ) : (
                        <p>Every edit at par.</p>
                    )}
                </section>
            )}
            <div className="vm-acts">
                <button ref={go} type="button" className="vm-btn" onClick={again} disabled={state === "saving" || loading}>Test again <kbd>Enter</kbd></button>
                {keys.length > 0 && <Link className="vm-btn sec" to="/vim/practice" search={{ keys }}>Practise these keys</Link>}
                <button type="button" className="vm-btn sec" onClick={back}>Back to Speed tests</button>
            </div>
        </>
    );
}
