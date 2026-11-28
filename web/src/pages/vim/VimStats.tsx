// Vim stats (mockup Stats, the simple version): the day streak, edits a minute and the pause before the first key over time,
// every lesson's stars, and every key met with how it stands.
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { Header } from "../../components/Header";
import { api, type VimStats as Stats } from "../../api";
import { StarRow } from "./shared";

const DAY = 86_400_000;
const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

export function VimStats() {
    const q = useQuery({ queryKey: ["vim-stats"], queryFn: api.vimStats, refetchOnMount: "always" });
    const s = q.data;
    return (
        <>
            <Header area="vim" />
            <main className="page vm-page vm-stats">
                {q.isError && <p className="vm-note" role="alert">The stats could not be loaded. <button type="button" className="cb-link" onClick={() => void q.refetch()}>Try again</button></p>}
                {!s && !q.isError && <div className="vm-skel" aria-label="Loading"><i /><i /><i /></div>}
                {s && <Body s={s} />}
            </main>
        </>
    );
}

function Body({ s }: { s: Stats }) {
    const last = s.days.slice(-30);
    const epm = last.filter((d) => d.epm !== null);
    const pause = last.filter((d) => d.pause_ms !== null);
    const recentEpm = epm.at(-1)?.epm ?? null;
    const recentPause = pause.at(-1)?.pause_ms ?? null;
    const atPar = s.totals.reps ? Math.round((100 * s.totals.at_par) / s.totals.reps) : null;
    return (
        <>
            <div style={{ display: "flex", flexWrap: "wrap", alignItems: "flex-end", justifyContent: "space-between", gap: 16 }}>
                <h1>
                    {s.streak.current} {s.streak.current === 1 ? "day" : "days"} in a row.{" "}
                    {recentEpm !== null && <span className="vm-rgb">{recentEpm} edits a minute.</span>}
                </h1>
                <span className="vm-mono vm-dim" style={{ fontSize: 12.5 }}>{s.days.length ? `since ${s.days[0]!.day}` : "no reps yet"}</span>
            </div>
            <dl className="vm-tiles">
                <div><dt>Day streak</dt><dd>{s.streak.current} <small>best {s.streak.longest}</small></dd><span className="up">a day counts with one rep done</span></div>
                <div><dt>Edits a minute</dt><dd>{recentEpm ?? "–"}</dd><span className="up">reps done a minute, on the last day played</span></div>
                <div><dt>Pause before a key</dt><dd>{recentPause === null ? "–" : (recentPause / 1000).toFixed(1)}<small>s</small></dd><span className="up">from the rep showing to the first key</span></div>
                <div><dt>At par</dt><dd>{atPar ?? "–"}<small>%</small></dd><span className="up">{s.totals.at_par} of {s.totals.reps} reps</span></div>
                <div><dt>Practised</dt><dd>{(s.totals.ms / 3_600_000).toFixed(1)}<small>h</small></dd><span className="up">{s.totals.reps.toLocaleString()} reps</span></div>
            </dl>
            <div className="vm-grid2">
                <section className="vm-panel">
                    <h2>Every day <small>the last 12 weeks</small></h2>
                    <Calendar s={s} />
                    <p>Short and daily beats long and weekly: ten minutes most days does more than an hour on Sunday.</p>
                </section>
                <section className="vm-panel">
                    <h2>Speed <small>edits a minute, day by day</small></h2>
                    <Chart points={epm.map((d) => ({ x: d.day, y: d.epm! }))} unit="" label="Edits a minute" />
                </section>
                <section className="vm-panel">
                    <h2>Pause before the first key <small>seconds, day by day</small></h2>
                    <Chart points={pause.map((d) => ({ x: d.day, y: d.pause_ms! / 1000 }))} unit=" s" label="Pause before the first key" />
                    <p>The pause falls the most as keys become automatic: less deciding, more doing.</p>
                </section>
                <section className="vm-panel">
                    <h2>Keys <small>slowest first · the review stage of each key missed at par</small></h2>
                    <Keys s={s} />
                </section>
            </div>
            <section className="vm-panel">
                <h2>Lessons <small>best stars</small></h2>
                <div className="vm-lstars">
                    {s.lessons.map((l) => (
                        <Link key={l.id} to="/vim/$track/$lesson" params={{ track: l.track, lesson: l.n }}>
                            <span>{l.n}. {l.title}</span>
                            {l.best?.completed ? (l.stars_on ? <StarRow n={l.best.stars ?? 0} /> : <span className="vm-dim">done</span>) : <span className="vm-dim">–</span>}
                        </Link>
                    ))}
                </div>
            </section>
        </>
    );
}

function Calendar({ s }: { s: Stats }) {
    const reps = new Map(s.days.map((d) => [d.day, d.reps]));
    const today = new Date();
    const start = new Date(today.getTime() - (7 * 12 - 1 + ((today.getDay() + 6) % 7)) * DAY);
    start.setDate(start.getDate() - ((start.getDay() + 6) % 7));
    const cells: { day: string; n: number }[] = [];
    for (let d = new Date(start); d <= today; d = new Date(d.getTime() + DAY)) cells.push({ day: iso(d), n: reps.get(iso(d)) ?? 0 });
    const played = cells.filter((c) => c.n > 0).length;
    return (
        <div className="vm-cal" role="img" aria-label={`Practice calendar for the last 12 weeks: ${played} days with reps`}>
            {cells.map((c) => <i key={c.day} className={c.n >= 60 ? "m3" : c.n >= 20 ? "m2" : c.n > 0 ? "m1" : ""} title={`${c.day}: ${c.n} reps`} />)}
        </div>
    );
}

/** A small line chart of one value a day. */
function Chart({ points, unit, label }: { points: { x: string; y: number }[]; unit: string; label: string }) {
    if (points.length === 0) return <p className="vm-dim">No reps yet.</p>;
    const W = 520;
    const H = 170;
    const max = Math.max(...points.map((p) => p.y)) * 1.15 || 1;
    const x = (i: number) => 40 + (points.length === 1 ? (W - 50) / 2 : (i * (W - 50)) / (points.length - 1));
    const y = (v: number) => H - 20 - (v / max) * (H - 40);
    const lastP = points[points.length - 1]!;
    return (
        <svg className="vm-chart" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`${label}: from ${points[0]!.y.toFixed(1)}${unit} to ${lastP.y.toFixed(1)}${unit} over ${points.length} days`}>
            <line x1="40" y1={H - 20} x2={W - 10} y2={H - 20} stroke="var(--line2)" />
            <text x="32" y={H - 16} textAnchor="end" fontFamily="var(--mono)" fontSize="11" fill="var(--dim)">0</text>
            <text x="32" y={y(max / 1.15) + 4} textAnchor="end" fontFamily="var(--mono)" fontSize="11" fill="var(--dim)">{(max / 1.15).toFixed(1)}</text>
            <polyline fill="none" stroke="var(--fn)" strokeWidth="2.5" strokeLinejoin="round" points={points.map((p, i) => `${x(i)},${y(p.y)}`).join(" ")} />
            <circle cx={x(points.length - 1)} cy={y(lastP.y)} r="4.5" fill="var(--fn)" />
            <text x={x(points.length - 1) - 8} y={y(lastP.y) - 10} textAnchor="end" fontFamily="var(--mono)" fontSize="12" fontWeight="700" fill="var(--fg)">{lastP.y.toFixed(1)}{unit}</text>
            <text x="40" y={H - 2} fontFamily="var(--mono)" fontSize="11" fill="var(--dim)">{points[0]!.x}</text>
            <text x={W - 10} y={H - 2} textAnchor="end" fontFamily="var(--mono)" fontSize="11" fill="var(--dim)">{lastP.x}</text>
        </svg>
    );
}

const STAGE = ["due tomorrow", "back in 3 days", "back in 7 days", "back in 21 days", "learned"];

function Keys({ s }: { s: Stats }) {
    if (!s.keys.length) return <p className="vm-dim">Keys show here after the first reps.</p>;
    const keys = [...s.keys].sort((a, b) => b.ema_ms - a.ema_ms);
    const level = (k: Stats["keys"][number]) => (k.stage === null ? "l3" : k.stage >= 4 ? "l4" : "l1");
    return (
        <div className="vm-ks">
            <div className="vm-legend"><span><span className="vm-kc l1">x</span>in review</span><span><span className="vm-kc l3">x</span>never missed</span><span><span className="vm-kc l4">x</span>learned after review</span></div>
            <div className="vm-ks-row">
                {keys.map((k) => (
                    <span key={k.key} className={`vm-kc ${level(k)}`} title={`${k.key}: ${(k.ema_ms / 1000).toFixed(1)} s a rep over ${k.samples} reps${k.stage !== null ? `; ${STAGE[k.stage]}` : ""}`}>
                        {k.key}<small>{(k.ema_ms / 1000).toFixed(1)} s</small>
                    </span>
                ))}
            </div>
        </div>
    );
}
