// A Vim track. A teaching track shows one section at a time (mockup Section): its lessons as tiles with their kind, keys,
// stars or lock, and the section test. A practice track is a map of levels (mockup Jungle), each a grid of its exercises.
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { Header } from "../../components/Header";
import type { VimLessonRow, VimSectionRow, VimTrackRow } from "../../api";
import { Icon, Kc, StarRow, useVim } from "./shared";
import { colourOf } from "./VimHome";

const KINDS: [string, string][] = [["learn", "Learn"], ["practice", "Practice"], ["golf", "Golf"], ["test", "Test"], ["tip", "Tip"]];
const kindLabel = (k: string) => KINDS.find(([id]) => id === k)?.[1] ?? k;

export function VimTrack({ track, section }: { track: string; section?: string }) {
    const q = useVim();
    const t = q.data?.tracks.find((x) => x.id === track);
    return (
        <>
            <Header area="vim" />
            {q.data && !t && (
                <main className="page vm-page vm-home">
                    <section className="vm-empty" role="alert">
                        <h2>There is no published Vim track called {track}</h2>
                        <p><Link to="/vim">See every track</Link></p>
                    </section>
                </main>
            )}
            {!q.data && <main className="page vm-page vm-home"><div className="vm-skel" aria-label="Loading"><i /><i /><i /></div></main>}
            {t && t.kind === "practice" && <Jungle t={t} />}
            {t && t.kind !== "practice" && <Sections t={t} picked={section} />}
        </>
    );
}

function sectionStars(s: VimSectionRow) {
    return s.lessons.reduce((n, l) => n + (l.best?.stars ?? 0), 0);
}

function Sections({ t, picked }: { t: VimTrackRow; picked?: string }) {
    const nav = useNavigate();
    const [kind, setKind] = useState("all");
    const open = t.sections.find((s) => s.lessons.some((l) => l.state === "open" && l.kind !== "test"));
    const sec = t.sections.find((s) => s.id === picked) ?? open ?? t.sections[0]!;
    const n = t.sections.indexOf(sec) + 1;
    const label = (s: VimSectionRow, i: number) => (/^\d+$/.test(s.id) ? s.id.padStart(2, "0") : String(i + 1).padStart(2, "0"));
    const next = sec.lessons.find((l) => l.state === "open" && l.kind !== "test");
    const test = sec.lessons.find((l) => l.kind === "test");
    const shown = sec.lessons.filter((l) => kind === "all" || l.kind === kind);
    const done = sec.lessons.filter((l) => l.state === "done").length;
    const starsOn = sec.lessons.filter((l) => l.stars_on).length;
    return (
        <div className="vm-page vm-read" style={{ "--c": colourOf(t) } as React.CSSProperties}>
            <aside className="vm-lnav" aria-label="Sections">
                <nav className="vm-navbox" aria-label={`${t.title} sections`}>
                    <h2>{t.title} <small>{t.lessons} lessons</small></h2>
                    <p>{t.summary}</p>
                    <ol>
                        {t.sections.map((s, i) => {
                            const d = s.lessons.filter((l) => l.state === "done").length;
                            return (
                                <li key={s.id} className={s === sec ? "on" : ""}>
                                    <Link to="/vim/$track" params={{ track: t.id }} search={{ s: s.id }} aria-current={s === sec ? "page" : undefined}>
                                        <span>{label(s, i)}  {s.title}</span>
                                        <small>{d === s.lessons.length ? `${d} · done` : d ? `${d} of ${s.lessons.length}` : s.lessons.length}</small>
                                    </Link>
                                </li>
                            );
                        })}
                    </ol>
                </nav>
            </aside>
            <main className="vm-main">
                <section className="vm-hero">
                    <div className="vm-dotline"><span className="vm-badge">Section {label(sec, n - 1)}</span><span>{sec.lessons.length} lessons</span><span>{done} done</span><span>{sectionStars(sec)} of {starsOn * 5} stars</span></div>
                    <h1><span className="vm-rgb">{sec.title}.</span></h1>
                    {sec.summary && <p>{sec.summary}</p>}
                    <div className="vm-acts">
                        {next && <Link className="vm-btn" to="/vim/$track/$lesson" params={{ track: t.id, lesson: next.n }}>Continue: lesson {next.n}</Link>}
                        {test && test.state !== "locked" && <Link className="vm-btn sec" to="/vim/$track/$lesson" params={{ track: t.id, lesson: test.n }}>Take the section test</Link>}
                        {!next && done === sec.lessons.length && t.sections[n] && <button type="button" className="vm-btn sec" onClick={() => void nav({ to: "/vim/$track", params: { track: t.id }, search: { s: t.sections[n]!.id } })}>Next section</button>}
                    </div>
                </section>
                <div style={{ display: "flex", flexWrap: "wrap", gap: 10, alignItems: "center", justifyContent: "space-between" }}>
                    <div className="vm-chips" role="group" aria-label="Kind">
                        <button type="button" className={kind === "all" ? "on" : ""} aria-pressed={kind === "all"} onClick={() => setKind("all")}>All <small>{sec.lessons.length}</small></button>
                        {KINDS.filter(([k]) => sec.lessons.some((l) => l.kind === k)).map(([k, label]) => (
                            <button key={k} type="button" className={`k-${k}${kind === k ? " on" : ""}`} aria-pressed={kind === k} onClick={() => setKind(k)}>
                                <i />{label} <small>{sec.lessons.filter((l) => l.kind === k).length}</small>
                            </button>
                        ))}
                    </div>
                    <span className="vm-mono vm-dim" style={{ fontSize: 12 }}>1 star opens the next lesson</span>
                </div>
                <div className="vm-ltiles">{shown.map((l) => <LessonTile key={l.id} t={t} l={l} next={l === next} />)}</div>
                {test && (
                    <section className="vm-skip">
                        <div>
                            <b>Section test: skip ahead</b>
                            <p>{test.reps} reps across the whole section, no keys shown. 3 stars or more marks every lesson here as done and opens the next section.</p>
                        </div>
                        {test.state === "locked" ? <span className="vm-dim">{test.why}</span> : <Link className="vm-btn sec" to="/vim/$track/$lesson" params={{ track: t.id, lesson: test.n }}>Take the test</Link>}
                    </section>
                )}
            </main>
        </div>
    );
}

function best(l: VimLessonRow) {
    const b = l.best;
    if (!b?.completed) return "";
    return [b.keys !== null && `best ${b.keys} keys`, b.par !== null && `par ${b.par}`, b.ms !== null && `${Math.floor(b.ms / 60000)}:${String(Math.round((b.ms % 60000) / 1000)).padStart(2, "0")}`].filter(Boolean).join(" · ");
}

function LessonTile({ t, l, next }: { t: VimTrackRow; l: VimLessonRow; next: boolean }) {
    const body = (
        <>
            <span className="vm-lt-h"><span className="vm-mono vm-dim" style={{ fontSize: 12 }}>{l.n.padStart(2, "0")}</span><span className="vm-kind">{kindLabel(l.kind)}</span></span>
            <span className="vm-lt-t">{l.title}</span>
            <span className="vm-keys">{l.new_keys.length ? l.new_keys.map((k) => <Kc key={k} k={k} />) : <span className="vm-kc">{l.kind === "test" ? "all of the section" : "mixed"}</span>}</span>
            {l.state === "done" && (
                <span style={{ display: "grid", gap: 6 }}>
                    {l.stars_on ? <StarRow n={l.best?.stars ?? 0} /> : <span className="vm-lt-best">done</span>}
                    <span className="vm-lt-best">{l.why ?? best(l)}</span>
                </span>
            )}
            {l.state === "open" && <span className={`vm-btn small${next ? "" : " sec"}`}>{l.best ? "Try again" : "Start"} · {l.reps} reps</span>}
            {l.state === "locked" && <span className="vm-lt-why"><Icon name="lock" size={13} />{l.why ?? "locked"}</span>}
            {l.browser_reps < l.reps && <span className="vm-lt-best">{l.reps - l.browser_reps} in your own Neovim</span>}
        </>
    );
    const cls = `vm-ltile k-${l.kind}${next ? " next" : ""}${l.state === "locked" ? " locked" : ""}`;
    if (l.state === "locked") return <div className={cls} aria-disabled="true">{body}</div>;
    return <Link className={cls} to="/vim/$track/$lesson" params={{ track: t.id, lesson: l.n }}>{body}</Link>;
}

const PHASES: [string, string, string][] = [
    ["blocked", "New keys, one at a time", "the same key over and over, blocked"],
    ["serial", "In a row", "the section's keys in turn, the same order each time"],
    ["mixed", "Mixed with older keys", "shuffled with everything before; scores dip here, and that is the learning"],
    ["ghost", "Against the ghost", "par first, then time; the ghost speeds up over the track"],
];

function Jungle({ t }: { t: VimTrackRow }) {
    const levels = t.sections.flatMap((s) => s.lessons);
    const next = levels.find((l) => l.state === "open");
    const played = levels.filter((l) => l.rep_stars.some((s) => s !== null));
    const weakest = played.sort((a, b) => avg(a) - avg(b))[0];
    const fives = levels.reduce((n, l) => n + l.rep_stars.filter((s) => s === 5).length, 0);
    const exDone = levels.reduce((n, l) => n + l.rep_stars.filter((s) => s !== null).length, 0);
    const paces = [...new Set(levels.map((l) => l.ghost_key))].sort((a, b) => b - a);
    return (
        <main className="page vm-page vm-jungle" style={{ "--c": colourOf(t) } as React.CSSProperties}>
            <section className="vm-hero vm-jhero">
                <div>
                    <div className="vm-dotline"><span className="vm-badge">Practice track</span><span>{t.exercises} exercises</span><span>{levels.length} levels</span><span>no teaching</span></div>
                    <h1><span className="vm-rgb">{t.title}.</span></h1>
                    <p>{t.summary}</p>
                    <div className="vm-acts">
                        {next && <Link className="vm-btn" to="/vim/$track/$lesson" params={{ track: t.id, lesson: next.n }}>Play level {next.n}</Link>}
                        {weakest && <Link className="vm-btn sec" to="/vim/$track/$lesson" params={{ track: t.id, lesson: weakest.n }}>Replay the weakest level</Link>}
                    </div>
                </div>
                <dl className="vm-tiles">
                    <div><dt>Done</dt><dd>{exDone}<small>/{t.exercises}</small></dd></div>
                    <div><dt>Stars</dt><dd>{t.stars}</dd></div>
                    <div><dt>5 stars</dt><dd>{fives}</dd></div>
                    <div><dt>Ghost pace</dt><dd>{paces.length > 1 ? `${paces[0]}–${paces[paces.length - 1]}` : paces[0] ?? 0.2}<small>s/key</small></dd></div>
                </dl>
            </section>
            <section className="vm-phases" aria-label="How a section's levels go">
                {PHASES.map(([id, title, what], i) => <div key={id} className="vm-phase"><b>{i + 1} · {title}</b>{what}</div>)}
            </section>
            <div className="vm-legend" aria-hidden="true">
                <span><i className="vm-ex s5" />5 stars</span>
                <span><i className="vm-ex s3" />3 stars</span>
                <span><i className="vm-ex s1" />1 star</span>
                <span><i className="vm-ex now" />next</span>
                <span><i className="vm-ex" />open</span>
                <span><i className="vm-ex lock" />opens with a lesson</span>
            </div>
            {t.sections.map((s) => (
                <div key={s.id}>
                    <h2 className="vm-secth">{s.title} <small>{s.lessons.every((l) => l.state === "done") ? "done" : s.lessons.every((l) => l.state === "locked") ? s.lessons[0]?.why ?? "" : `${s.lessons.filter((l) => l.state === "done").length} of ${s.lessons.length} levels`}</small></h2>
                    <div className="vm-levels">{s.lessons.map((l) => <Level key={l.id} t={t} l={l} cur={l === next} />)}</div>
                </div>
            ))}
        </main>
    );
}

const avg = (l: VimLessonRow) => {
    const s = l.rep_stars.filter((x): x is number => x !== null);
    return s.length ? s.reduce((a, b) => a + b, 0) / s.length : 5;
};

function Level({ t, l, cur }: { t: VimTrackRow; l: VimLessonRow; cur: boolean }) {
    const total = l.rep_stars.reduce<number>((n, s) => n + (s ?? 0), 0);
    const playedAny = l.rep_stars.some((s) => s !== null);
    const firstOpen = l.rep_stars.findIndex((s) => s === null);
    const label = l.state === "locked" ? "Locked" : playedAny ? `${total} of ${l.reps * 5} stars` : "Not started";
    const body = (
        <>
            <span className="vm-lvl-h"><b>Level {l.n}</b><small>{playedAny ? `★ ${total}/${l.reps * 5}` : cur ? "next" : l.state === "locked" ? "" : "open"}</small></span>
            <span className="vm-lvl-t">{l.title}{l.phase ? ` · ${l.phase}` : ""}</span>
            <span className="vm-grid16" role="img" aria-label={label}>
                {l.rep_stars.map((s, i) => <i key={i} className={`vm-ex${l.state === "locked" ? " lock" : s !== null ? ` s${s}` : cur && i === firstOpen ? " now" : ""}`} />)}
            </span>
            {l.state === "locked" && <span className="vm-lt-why"><Icon name="lock" size={13} />{l.why}</span>}
        </>
    );
    const cls = `vm-lvl${cur ? " cur" : ""}${l.state === "locked" ? " locked" : ""}`;
    if (l.state === "locked") return <div className={cls} aria-disabled="true">{body}</div>;
    return <Link className={cls} to="/vim/$track/$lesson" params={{ track: t.id, lesson: l.n }}>{body}</Link>;
}
