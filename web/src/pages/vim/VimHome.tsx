// The Vim tutor's front page (mockup Main): the totals, what to continue, today's short list, and the published tracks.
import { Link } from "@tanstack/react-router";
import { Header } from "../../components/Header";
import type { VimLessonRow, VimTrackRow } from "../../api";
import { useVim } from "./shared";
import { perMinute } from "../../vim/speed";

const TRACK_COLOUR: Record<string, string> = { teaches: "var(--fn)", practice: "var(--grn)", tips: "var(--warn)", coding: "var(--acc)", test: "var(--warn)" };
const GROUPS: { kind: string; title: string; note: string }[] = [
    { kind: "teaches", title: "Learn the keys", note: "short tracks that teach, a few keys a lesson" },
    { kind: "practice", title: "Build muscle memory", note: "long tracks of short exercises: the same keys, again and again, faster each level" },
    { kind: "coding", title: "Coding tracks", note: "build or change a real program one edit at a time" },
    { kind: "tips", title: "Tips and tricks", note: "the shortcuts few people know" },
];

export const colourOf = (t: { kind: string }) => TRACK_COLOUR[t.kind] ?? "var(--fn)";
const lessonsOf = (t: VimTrackRow) => t.sections.flatMap((s) => s.lessons);

/** Three keys of a track for its card: its first lessons' keys. */
function art(t: VimTrackRow): string[] {
    const keys = lessonsOf(t).flatMap((l) => l.new_keys);
    const rows = [keys.slice(0, 4), keys.slice(4, 8), keys.slice(8, 11)].filter((r) => r.length).map((r) => r.join("  "));
    return rows.length ? rows : [t.kind];
}

function TrackCard({ t }: { t: VimTrackRow }) {
    const practice = t.kind === "practice";
    const total = t.lessons;
    return (
        <Link className="vm-trk" to="/vim/$track" params={{ track: t.id }} style={{ "--c": colourOf(t) } as React.CSSProperties}>
            <span className="vm-trk-art" aria-hidden="true">{art(t).map((a) => <code key={a}>{a}</code>)}</span>
            <span className="vm-trk-b">
                <span className="vm-dotline"><b>{practice ? "Practice" : t.kind === "teaches" ? "Teaches" : t.kind === "tips" ? "Tips" : t.kind}</b><span>{practice ? `${t.exercises} exercises · ${total} levels` : `${total} lessons · ${t.sections.length} sections`}</span>{!t.published && <span>not published</span>}</span>
                <span className="vm-trk-t">{t.title}</span>
                <span className="vm-trk-d">{t.summary}</span>
                <span className="vm-trk-f"><span><b>{t.done}</b> of {total} done</span>{t.stars > 0 && <span className="s">★ {t.stars}</span>}</span>
                <span className="vm-bar"><i style={{ width: `${total ? Math.round((100 * t.done) / total) : 0}%` }} /></span>
            </span>
        </Link>
    );
}

export function VimHome() {
    const q = useVim();
    const data = q.data;
    const tracks = data?.tracks ?? [];
    const teach = tracks.find((t) => t.kind !== "practice" && t.next);
    const practice = tracks.find((t) => t.kind === "practice" && t.next);
    const levelOf = (t: VimTrackRow | undefined): VimLessonRow | undefined => t && lessonsOf(t).find((l) => l.id === t.next?.id);
    const stars = tracks.reduce((n, t) => n + t.stars, 0);
    const lessons = tracks.reduce((n, t) => n + t.lessons, 0);
    const done = tracks.reduce((n, t) => n + t.done, 0);
    const due = data?.today.due_keys ?? 0;
    const groups = GROUPS.map((g) => ({ ...g, tracks: tracks.filter((t) => t.kind === g.kind) })).concat([{ kind: "", title: "More", note: "", tracks: tracks.filter((t) => !GROUPS.some((g) => g.kind === t.kind)) }]).filter((g) => g.tracks.length);
    return (
        <>
            <Header area="vim" />
            <main className="page vm-page vm-home">
                <section className="vm-intro">
                    <div>
                        <h1>Learn Vim by hand, <em className="vm-rgb">then by heart.</em></h1>
                        <p>Built for one thing: editing as fast as you think. A short track teaches the keys; long tracks of small exercises repeat them until your hands know them. Every exercise is scored on keys against par and on time against a ghost.</p>
                    </div>
                    {data && (
                        <dl className="vm-tiles">
                            <div><dt>Lessons</dt><dd>{done}<small>/{lessons}</small></dd></div>
                            <div><dt>Stars</dt><dd>{stars}</dd></div>
                            <div><dt>Reps a minute</dt><dd>{data.totals.rpm ?? "–"}</dd></div>
                            <div><dt>Pause before a key</dt><dd>{data.totals.pause_ms === null ? "–" : (data.totals.pause_ms / 1000).toFixed(1)}<small>s</small></dd></div>
                        </dl>
                    )}
                </section>
                {q.isError && <p className="vm-note" role="alert">The Vim tracks could not be loaded. <button type="button" className="cb-link" onClick={() => void q.refetch()}>Try again</button></p>}
                {!data && !q.isError && <div className="vm-skel" aria-label="Loading"><i /><i /><i /></div>}
                {data && tracks.length === 0 && (
                    <section className="vm-empty">
                        <h2>No Vim track is published yet</h2>
                        <p>Tracks appear here once their lessons are checked and marked <code>published = true</code> in their <code>_track.toml</code>.</p>
                    </section>
                )}
                {data && tracks.length > 0 && (
                    <section className="vm-feature" aria-label="Continue">
                        {teach?.next ? (
                            <Link className="vm-lead" to="/vim/$track/$lesson" params={{ track: teach.id, lesson: teach.next.n }}>
                                <span className="vm-dotline"><b>Continue</b><span>{teach.title}</span><span>lesson {teach.next.n} of {teach.lessons}</span></span>
                                <span className="vm-art" aria-hidden="true">
                                    <code>{teach.next.new_keys.join("  ") || "all keys so far"}</code>
                                    <code>{levelOf(teach)?.reps ?? 0} short reps</code>
                                    <code>★ finish · ★★★ near par · ★★★★★ beat the ghost</code>
                                </span>
                                <span>
                                    <span className="vm-lead-t">{teach.next.title}</span>
                                    <span className="vm-lead-d">The next lesson in {teach.title}. One star opens the one after it.</span>
                                    <span className="vm-btn">Start lesson {teach.next.n}</span>
                                </span>
                            </Link>
                        ) : (
                            <Link className="vm-lead" to="/vim/practice" style={{ "--c": "var(--mac)" } as React.CSSProperties}>
                                <span className="vm-dotline"><b>Practice</b><span>every lesson is passed</span></span>
                                <span className="vm-art" aria-hidden="true"><code>weakest keys first</code></span>
                                <span><span className="vm-lead-t">Infinite practice</span><span className="vm-btn">Practise</span></span>
                            </Link>
                        )}
                        <div className="vm-minis">
                            {practice?.next && (
                                <Link className="vm-mini" to="/vim/$track/$lesson" params={{ track: practice.id, lesson: practice.next.n }} style={{ "--c": "var(--grn)" } as React.CSSProperties}>
                                    <span><span className="vm-mini-m"><b>{practice.title}</b> · level {practice.next.n} of {practice.lessons}</span><span className="vm-mini-t">{practice.next.title}</span><span className="vm-mini-d">Short exercises, no teaching: your hands do the remembering.</span></span>
                                    <span className="vm-thumb" aria-hidden="true"><code>{levelOf(practice)?.reps ?? 0} exercises</code></span>
                                </Link>
                            )}
                            <Link className="vm-mini" to="/vim/practice" style={{ "--c": "var(--mac)" } as React.CSSProperties}>
                                <span><span className="vm-mini-m"><b>Infinite practice</b> · Endless or a 2:00 sprint</span><span className="vm-mini-t">{due > 0 ? `${due} ${due === 1 ? "key" : "keys"} due for review` : "Your slowest keys first"}</span><span className="vm-mini-d">Reps from every lesson you have passed, most of them on the key that is slowest right now.</span></span>
                                <span className="vm-thumb" aria-hidden="true"><code>weakest key{"\n"}in most reps</code></span>
                            </Link>
                            <Link className="vm-mini" to="/vim/speed" style={{ "--c": "var(--vio)" } as React.CSSProperties}>
                                <span><span className="vm-mini-m"><b>Speed test</b> · 1, 3 or 5 minutes</span><span className="vm-mini-t">{data.speed ? `Your best: ${perMinute(data.speed.edits, data.speed.minutes)} edits a minute` : "Edits a minute, against the clock"}</span><span className="vm-mini-d">Like a typing test, on reps you have never played, with the keys you have learned.</span></span>
                                <span className="vm-thumb" aria-hidden="true"><code>1  3  5 min</code></span>
                            </Link>
                            <Link className="vm-mini" to="/vim/stats" style={{ "--c": "var(--warn)" } as React.CSSProperties}>
                                <span><span className="vm-mini-m"><b>Stats</b> · day by day</span><span className="vm-mini-t">{data.totals.rpm ? `${data.totals.rpm} reps a minute` : "No reps yet"}</span><span className="vm-mini-d">Reps a minute, the pause before the first key, the streak and every lesson's stars.</span></span>
                                <span className="vm-thumb" aria-hidden="true"><code>{data.totals.reps} reps</code></span>
                            </Link>
                        </div>
                    </section>
                )}
                {data && tracks.length > 0 && (
                    <section aria-label="Today" style={{ marginTop: 40 }}>
                        <h2 className="vm-secth" style={{ margin: "0 0 4px" }}>Today <small>short and daily beats long and weekly</small></h2>
                        <div className="vm-today">
                            <Link to="/vim/practice" search={{ review: true }} className={`vm-step${due ? " due" : " done"}`}>
                                <i>{due ? due : "✓"}</i>
                                <span><b>{due ? "Review the keys due" : "No keys due for review"}</b><small>{due ? "missed at par 1, 3, 7 or 21 days ago" : "a key missed at par comes back after 1, 3, 7 and 21 days"}</small></span>
                            </Link>
                            {teach?.next && (
                                <Link to="/vim/$track/$lesson" params={{ track: teach.id, lesson: teach.next.n }} className="vm-step">
                                    <i>{2}</i><span><b>One new lesson</b><small>{teach.title} {teach.next.n} · {teach.next.title}</small></span>
                                </Link>
                            )}
                            {practice?.next && (
                                <Link to="/vim/$track/$lesson" params={{ track: practice.id, lesson: practice.next.n }} className="vm-step">
                                    <i>{teach?.next ? 3 : 2}</i><span><b>One practice level</b><small>{practice.title} level {practice.next.n}</small></span>
                                </Link>
                            )}
                            <Link to="/vim/practice" className="vm-step">
                                <i>{2 + (teach?.next ? 1 : 0) + (practice?.next ? 1 : 0)}</i><span><b>A 2-minute sprint</b><small>infinite practice, weakest keys first</small></span>
                            </Link>
                        </div>
                    </section>
                )}
                {groups.map((g) => (
                    <section key={g.title} aria-label={g.title}>
                        <h2 className="vm-secth">{g.title} {g.note && <small>{g.note}</small>}</h2>
                        <div className="vm-tracks">{g.tracks.map((t) => <TrackCard key={t.id} t={t} />)}</div>
                    </section>
                ))}
            </main>
        </>
    );
}
