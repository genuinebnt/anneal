// Everything beside the path: the tracks by job, which share the same challenges; the tracks with one subject each; the libraries, by source; and the contests, by name and year.
import { Link } from "@tanstack/react-router";
import { Mix, MixKey, trailOf } from "../../security/roles";
import { Byte, Intro, Page, Progress, StepLink, Waiting, Bar } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Right, TickMark } from "../../security/icons";
import { aimOf, capital, count, done, listed, nextIn, nextInRole, ofKind, libraries, type Group, type Model, type Role } from "../../security/model";
import { TrailContext } from "../../security/trail";
import { jumpTo } from "./shared";

export function SecurityTracks() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Tracks">{m ? <Tracks m={m} /> : <Waiting failed={failed} retry={retry} shape="tracks" title="Tracks" />}</Page>;
}

/** Contests by name, those begun first, and each newest first: `CSAW Quals 2023` is the year 2023 of CSAW Quals. */
function families(m: Model, contests: Group[]): [string, { year: string; g: Group }[]][] {
    const by = new Map<string, { year: string; g: Group }[]>();
    for (const g of contests) {
        const [, name = g.name, year = "", rest = ""] = g.name.match(/^(.*?) (\d{4})(.*)$/) ?? [];
        by.set(name, [...(by.get(name) ?? []), { year: (year + rest).trim() || "All", g }]);
    }
    const begun = (l: { g: Group }[]) => Number(l.some(({ g }) => done(m, g.steps)));
    const names = [...by].sort(([a, x], [b, y]) => begun(y) - begun(x) || a.localeCompare(b, "en", { sensitivity: "base" }));
    return names.map(([name, l]) => [name, l.sort((a, b) => (parseInt(b.year) || 0) - (parseInt(a.year) || 0))]);
}

function Tracks({ m }: { m: Model }) {
    const contests = ofKind(m, "contest");
    return (
        <div className="hx-top">
            <Intro title="Tracks" />
            <nav className="hx-parts" aria-label="On this page">
                {[["jobs", "Jobs", m.roles.length], ["subjects", "By subject", ofKind(m, "track").length], ["libraries", "Libraries", ofKind(m, "library").length], ["contests", "Contests", families(m, contests).length]].map(([id, name, n]) => <button key={id} type="button" className="hx-btn hx-quiet" onClick={() => jumpTo(String(id), 20)}>{name}<small>{n}</small></button>)}
            </nav>
            <h2 className="vh" id="jobs">Jobs</h2>
            <div className="hx-trk hx-rt-grid">{m.roles.map((r) => <RoleCard key={r.id} m={m} r={r} />)}</div>
            <h2 className="hx-h2" id="subjects">By subject<small>one at a time, beside the path</small></h2>
            <div className="hx-trk" style={{ marginTop: 0 }}>{ofKind(m, "track").map((g) => <Card key={g.id} m={m} g={g} />)}</div>
            <h2 className="hx-h2" id="libraries">Libraries<small>by source, counted in entries; one entry can hold several tasks</small></h2>
            {libraries(m).map(([name, groups]) => (
                <section key={name} className="hx-shf">
                    <h3>{name}</h3>
                    <div className="hx-lib">
                        {groups.map((g) => {
                            // counted as its own page counts it
                            const all = listed(m, g);
                            const full = done(m, all) === all.length;
                            return <Link key={g.id} className={full ? "ok" : undefined} to="/security/tracks/$id" params={{ id: g.id }}><span>{capital(g.name)}</span>{full ? <em><TickMark />Done</em> : <Bar value={done(m, all)} of={all.length} />}<small>{done(m, all)}/{all.length}</small></Link>;
                        })}
                    </div>
                </section>
            ))}
            <h2 className="hx-h2" id="contests">Contests<small>{count(contests.reduce((n, g) => n + g.steps.length, 0))} tasks, pick a year</small></h2>
            <div className="hx-fam">
                {families(m, contests).map(([name, l]) => (
                    <div key={name}>
                        <strong>{name}</strong>
                        <div>
                            {l.map(({ year, g }) => {
                                const n = done(m, g.steps);
                                return <Link key={g.id} to="/security/tracks/$id" params={{ id: g.id }} aria-label={`${g.name}, ${n} of ${g.steps.length} solved`}>{year}<small>{n > 0 && `${n}/`}{g.steps.length}</small></Link>;
                            })}
                        </div>
                    </div>
                ))}
            </div>
        </div>
    );
}

function RoleCard({ m, r }: { m: Model; r: Role }) {
    const next = nextInRole(m, r);
    const aim = aimOf(m, r);
    return (
        <article className="hx-pn hx-tk">
            <h2><Link to="/security/roles/$id" params={{ id: r.id }}>{r.name}</Link></h2>
            <p>{r.goal}</p>
            <Mix m={m} r={r} />
            <MixKey m={m} r={r} most={3} />
            <Progress m={m} steps={r.core} />
            {next ? (
                <TrailContext value={trailOf(r)}>
                    <StepLink id={next.id} within=".hx-tk" className="hx-nx"><span>{done(m, r.core) ? "Next" : "Start with"}</span><div><strong>{next.title}</strong>{aim && <small>on the way to {aim.title}</small>}</div><Right /></StepLink>
                </TrailContext>
            ) : <span className="hx-nx"><strong>All solved</strong></span>}
        </article>
    );
}

function Card({ m, g }: { m: Model; g: Group }) {
    const all = listed(m, g);
    const next = nextIn(m, g);
    const stages = m.routes[g.id]?.stages.length;
    return (
        <article className="hx-pn hx-tk">
            <h2><Link to="/security/tracks/$id" params={{ id: g.id }}>{g.name}</Link></h2>
            <p>{g.summary}</p>
            <div className="by" aria-hidden="true">{all.map((s) => <Byte key={s.id} m={m} s={s} />)}</div>
            <Progress m={m} steps={all} more={stages ? `, in ${stages} stages` : ""} />
            {next ? (
                <TrailContext value={{ to: `/security/tracks/${g.id}`, label: g.name, within: " in this track", ids: all.map((s) => s.id) }}>
                    <StepLink id={next.id} within=".hx-tk" className="hx-nx"><span>{done(m, all) ? "Next" : "Start with"}</span><strong>{next.title}</strong><Right /></StepLink>
                </TrailContext>
            ) : <span className="hx-nx"><strong>All solved</strong></span>}
        </article>
    );
}
