// Everything beside the path: the tracks, one subject each; the libraries, by source; and the contests, by name and year.
import { Link } from "@tanstack/react-router";
import { Byte, Page, Progress, StepLink, Waiting, Bar } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Right } from "../../security/icons";
import { capital, count, done, listed, nextIn, ofKind, type Group, type Model } from "../../security/model";
import { TrailContext } from "../../security/trail";

export function SecurityTracks() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Tracks">{m ? <Tracks m={m} /> : <Waiting failed={failed} retry={retry} />}</Page>;
}

/** Contests by name, newest first: `CSAW Quals 2023` is the year 2023 of CSAW Quals. */
function families(contests: Group[]): [string, { year: string; g: Group }[]][] {
    const by = new Map<string, { year: string; g: Group }[]>();
    for (const g of contests) {
        const [, name = g.name, year = "", rest = ""] = g.name.match(/^(.*?) (\d{4})(.*)$/) ?? [];
        by.set(name, [...(by.get(name) ?? []), { year: (year + rest).trim() || "All", g }]);
    }
    return [...by].map(([name, l]) => [name, l.sort((a, b) => (parseInt(b.year) || 0) - (parseInt(a.year) || 0))]);
}

function Tracks({ m }: { m: Model }) {
    const contests = ofKind(m, "contest");
    return (
        <div className="hx-top">
            <h1 className="hx-h1 sm">Tracks</h1>
            <p className="hx-sub">One subject at a time, beside the path. Dip in when you want a change, or follow one to the end.</p>
            <div className="hx-trk">{ofKind(m, "track").map((g) => <Card key={g.id} m={m} g={g} />)}</div>
            <h2 className="hx-h2">Libraries<small>more of the same kind, by source</small></h2>
            <div className="hx-lib">
                {ofKind(m, "library").map((g) => {
                    // counted as its own page counts it
                    const all = listed(m, g);
                    return <Link key={g.id} to="/security/tracks/$id" params={{ id: g.id }}><span>{capital(g.name)}</span><Bar value={done(m, all)} of={all.length} /><small>{done(m, all)}/{all.length}</small></Link>;
                })}
            </div>
            <h2 className="hx-h2" id="contests">Contests<small>{count(contests.reduce((n, g) => n + g.steps.length, 0))} tasks, pick a year</small></h2>
            <div className="hx-fam">
                {families(contests).map(([name, l]) => (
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
