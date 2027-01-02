// One skill: what it is good for, what to read first, and its exercises from the easiest up.
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { useState } from "react";
import { Back, NextContext, Musts, Page, Pager, PickStep, Progress, ReadTick, SkillLinks, StepRow, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Chevron, Out, TickMark } from "../../security/icons";
import { useNarrow } from "../../security/narrow";
import { done, host, mastered, nextOf, tone, type Model, type Skill, type Step } from "../../security/model";
import { TrailContext } from "../../security/trail";

export function SecuritySkill({ id }: { id: string }) {
    const { model: m, failed, retry } = useSecurity();
    const k = m?.skill.get(id);
    return (
        <Page title={m && !k ? "No such skill" : k?.name}>
            {!m ? <Waiting failed={failed} retry={retry} /> : k ? <One key={id} m={m} k={k} /> : <div className="hx-empty"><h1>There is no skill called {id}</h1><Link className="hx-btn" to="/security/skills">See all skills</Link></div>}
        </Page>
    );
}

type Show = "must" | "most" | "all";

function One({ m, k }: { m: Model; k: Skill }) {
    const { show: asked } = useSearch({ strict: false }) as { show?: "must" | "all" };
    const navigate = useNavigate();
    const list = k.kind === "list";
    const once = k.once;
    const again = k.steps.filter((s) => s.repeats);
    const sets: [Show, string, Step[]][] = [
        ["must", "Must learn", once.filter((s) => s.priority === "must")],
        ["most", once.some((s) => s.priority === "must") ? "Practice too" : "Practice", once.filter((s) => s.priority !== "optional")],
        ["all", "Everything", once],
    ];
    // a choice that would show nothing new isn't offered
    const offered = sets.filter(([, , l], i) => l.length && l.length !== sets[i + 1]?.[2].length);
    const shown = offered.find(([id]) => id === asked) ?? offered.find(([id]) => id === "most") ?? offered.at(-1)!;
    // a collection is a list of sites, all of them worth seeing
    const [, , rows] = list && !asked ? offered.at(-1)! : shown;
    const chosen = list && !asked ? offered.at(-1)![0] : shown[0];
    const next = nextOf(m, k);
    const musts = list ? [] : sets[0]![2];
    const learned = musts.length > 0 && mastered(m, k);
    const basis = (on: boolean) => k.needs.filter((n) => mastered(m, m.skill.get(n)!) === on);
    const first = list || learned ? [] : basis(false);
    const known = learned ? k.needs : basis(true);
    const why = learned ? "More practice" : done(m, once) ? "Carry on with" : "Start with";
    const narrow = useNarrow(980);
    const near = m.skills.filter((x) => x.topic === k.topic);
    const at = near.indexOf(k);
    const turn = (x: Skill | undefined) => x && { title: x.name, link: (c: React.ReactNode, cls?: string) => <Link className={cls} to="/security/skills/$id" params={{ id: x.id }}>{c}</Link> };
    const [more, setMore] = useState(false);
    /** What is around this skill: beside what to read first, so that the exercises have the whole width; after them on a narrow screen. */
    const around = (!list || known.length > 0 || k.opens.length > 0) && (
        <aside className="hx-rail hx-ks">
            {known.length > 0 && <section><h2>Builds on</h2><Names m={m} ids={known} /></section>}
            {k.opens.length > 0 && <section><h2>Opens the way to</h2><p><SkillLinks m={m} ids={k.opens} /></p></section>}
            {!list && <section><h2>On the path</h2><p>{k.kind === "side" ? "A side skill: useful in contests, and not needed on the path." : <>Starts at <Link className="hx-x" to="/security/path" search={{ level: k.level }}>level {k.level}</Link>.</>}</p></section>}
        </aside>
    );
    return (
        <TrailContext value={{ to: `/security/skills/${k.id}${asked ? `?show=${asked}` : ""}`, label: k.name, within: " in this skill", ids: [...rows, ...(more ? again : [])].map((s) => s.id) }}>
            <div className="hx-top" style={tone(k.topic)}>
                <p className="hx-bks"><Back to="/security/skills">All skills</Back><Back bare to="/security/skills" search={{ topic: k.topic }}>{m.topics[k.topic]}</Back></p>
                <header className="hx-lead">
                    <div>
                        <h1 className="hx-h1 sm">{k.name}</h1>
                        <p className="hx-sub">{list ? k.intro || "A collection: whole sites and contests, each in its own order." : <>Learn to {k.goal}. {k.intro}</>}</p>
                    </div>
                    <div className={next && "hx-way"}>
                        <div>
                            <div className="hx-skh">
                                {musts.length > 0 && <div className="hx-mus" role="status"><Musts m={m} k={k} />{!learned && <span>{done(m, musts)} of {musts.length} must-learn{musts.length === 1 ? "" : "s"}</span>}</div>}
                                <Progress m={m} steps={once} more=" solved" />
                            </div>
                            {first.length > 0 && <p className="hx-fst"><b>Learn first</b> <SkillLinks m={m} ids={first} /></p>}
                        </div>
                        {next && <PickStep s={next} why={why} />}
                    </div>
                </header>
                {(k.learn.length > 0 || (around && !narrow)) && (
                    <div className={around && !narrow ? "hx-two" : "hx-one"}>
                        {k.learn.length > 0 && (
                            <section className="hx-lrn">
                                <h2 className="hx-h2">Read first</h2>
                                <ul>{k.learn.map(([label, to]) => <Learn key={to} m={m} label={label} to={to} />)}</ul>
                            </section>
                        )}
                        {!narrow && around}
                    </div>
                )}
                <div className="hx-exh">
                    <h2 className="hx-h2">{list ? "Sites and sets" : "Exercises"}<small>{list && `${once.length}, `}from the easiest up</small></h2>
                    {offered.length > 1 && (
                        <div className="hx-segm" role="group" aria-label="Show">
                            {offered.map(([id, name, l]) => <button key={id} type="button" aria-pressed={chosen === id} onClick={() => void navigate({ to: "/security/skills/$id", params: { id: k.id }, search: id === "most" ? {} : { show: id }, replace: true, resetScroll: false })}>{name} <small>{l.length}</small></button>)}
                        </div>
                    )}
                </div>
                <NextContext value={next?.id}><ol className="hx-steps">{rows.map((s) => <StepRow key={s.id} m={m} s={s} where={!s.own} bare />)}</ol></NextContext>
                {again.length > 0 && (
                    <details className="hx-hint" open={more} onToggle={(e) => setMore(e.currentTarget.open)}>
                        <summary>{again.length === 1 ? "One more is a repeat" : `${again.length} more are repeats`} of a task you meet elsewhere<Chevron /></summary>
                        <ol className="hx-steps" style={{ padding: "0 16px 10px" }}>{again.map((s) => <StepRow key={s.id} m={m} s={s} where={!s.own} bare />)}</ol>
                    </details>
                )}
                {narrow && around}
                <Pager prev={turn(near[at - 1])} next={turn(near[at + 1])} within={` in ${m.topics[k.topic]!.toLowerCase()}`} />
            </div>
        </TrailContext>
    );
}

const Names = ({ m, ids }: { m: Model; ids: string[] }) => (
    <ul className="hx-nms">{ids.map((id) => <li key={id}><SkillLinks m={m} ids={[id]} />{mastered(m, m.skill.get(id)!) ? <em><TickMark />Learned</em> : <small>Not learned yet</small>}</li>)}</ul>
);

/** One of our lessons with its tick, or a page elsewhere. */
function Learn({ m, label, to }: { m: Model; label: string; to: string }) {
    const l = to[0] === "#" ? m.lesson.get(to.slice(1)) : undefined;
    if (l) return <li><ReadTick m={m} l={l} /><Link to="/security/lessons/$id" params={{ id: l.id }}><strong>{l.title}</strong><small>Lesson here, {l.minutes} min</small></Link></li>;
    return <li><Out /><a href={to} target="_blank" rel="noopener"><strong>{label}</strong><small>{host(to)}</small></a></li>;
}
