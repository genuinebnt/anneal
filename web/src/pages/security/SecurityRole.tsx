// One track by job: its own mix of the challenges the other tracks have too, walked in stages. A tick here is a tick in all of them.
import { useEffect } from "react";
import { Link, useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import { Back, NextContext, Page, PickStep, Progress, SkillLink, StepRow, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { MARK, done, nextInRole, type Model, type Role } from "../../security/model";
import { Mix, MixKey, trailOf } from "../../security/roles";
import { TrailContext } from "../../security/trail";
import { Stages } from "./SecurityTrack";
import { landOn } from "./shared";

export function SecurityRole({ id }: { id: string }) {
    const { model: m, failed, retry } = useSecurity();
    const r = m?.roles.find((x) => x.id === id);
    return (
        <Page title={m && !r ? "No such track" : r?.name}>
            {!m ? <Waiting failed={failed} retry={retry} /> : r ? <Track m={m} r={r} /> : <div className="hx-empty"><h1>There is no track called {id}</h1><Link className="hx-btn" to="/security/tracks">See all tracks</Link></div>}
        </Page>
    );
}

function Track({ m, r }: { m: Model; r: Role }) {
    const { step, show, stage } = useSearch({ strict: false }) as { step?: string; show?: "core"; stage?: number };
    // a way back to an extra needs its row
    const core = show === "core" && !(step && r.mark.get(step) === "extra");
    const next = nextInRole(m, r);
    const navigate = useNavigate();
    const { history } = useRouter();
    const settle = (search: { show?: "core"; stage?: number }) => void navigate({ to: "/security/roles/$id", params: { id: r.id }, search, replace: true, resetScroll: false, state: (s) => ({ ...s, landed: true }) });
    useEffect(() => {
        if (!step || (history.location.state as { landed?: boolean }).landed) return;
        settle(core ? { show: "core" } : {});
        return landOn(step);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    const skills = (ids: string[]) => <ul>{ids.map((id) => <li key={id}><SkillLink m={m} id={id} /></li>)}</ul>;
    const stages = r.stages.map((s) => {
        const steps = s.items.flatMap((i) => m.step.get(i) ?? []);
        const lessons = s.lessons.flatMap((l) => m.lesson.get(l) ?? []);
        return {
            title: s.title,
            text: s.text,
            items: s.items,
            steps: steps.filter((x) => r.mark.get(x.id) !== "extra"),
            beside: (
                <ul className="hx-rt-sk">
                    {lessons.length > 0 && <li><b>Read first</b><ul>{lessons.map((l) => <li key={l.id}><Link className="hx-x" to="/security/lessons/$id" params={{ id: l.id }}>{l.title}</Link></li>)}</ul></li>}
                    {s.main.length > 0 && <li className="hx-rt-run"><b>Skills it trains</b>{skills(s.main)}</li>}
                    {s.lighter.length > 0 && <li className="hx-rt-run"><b>{s.main.length ? "Also touches" : "Skills it touches"}</b>{skills(s.lighter)}</li>}
                </ul>
            ),
            rows: steps.flatMap((x) => {
                const mark = r.mark.get(x.id)!;
                const n = m.inRoles.get(x.id)!.length;
                return core && mark === "extra" ? [] : [<StepRow key={x.id} m={m} s={x} tag={core && mark === "core" ? null : { cls: `hx-rt-${mark}`, text: MARK[mark] }} place={n > 1 ? `In ${n} tracks` : ""} />];
            }),
        };
    });
    const pick = (name: string, on: boolean) => <button type="button" aria-pressed={core === on} onClick={() => settle({ ...(stage ? { stage } : {}), ...(on ? { show: "core" } : {}) })}>{name}</button>;
    return (
        <TrailContext value={trailOf(r, core ? r.core : r.steps)}>
            <div className="hx-top">
                <Back to="/security/tracks">All tracks</Back>
                <header className="hx-lead">
                    <div>
                        <h1 className="hx-h1 sm">{r.name}</h1>
                        <p className="hx-sub">{r.goal} {r.fit}</p>
                    </div>
                    <div className="hx-way">
                        <Progress m={m} steps={r.core} more=" solved" />
                        {next && <PickStep s={next} why={done(m, r.core) ? "Carry on with" : "Start with"} />}
                    </div>
                </header>
                <section className="hx-rt-how">
                    <h2>What this track is made of</h2>
                    <Mix m={m} r={r} big />
                    <MixKey m={m} r={r} />
                </section>
                <NextContext value={next?.id}><Stages
                    m={m}
                    id={r.id}
                    role
                    stages={stages}
                    step={step}
                    bar={(
                        <div className="hx-rt-bar">
                            <p>The track counts its core and the groundwork a later step needs. Extras are more of the same, when you want them.</p>
                            <div className="hx-segm" role="group" aria-label="What to show">{pick("Core only", true)}{pick("With extras", false)}</div>
                        </div>
                    )}
                /></NextContext>
            </div>
        </TrailContext>
    );
}
