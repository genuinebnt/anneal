// One track, library or contest. A track with a route is walked in stages, which borrow steps from the path and from other tracks;
// the rest are lists, split by kind when they are long.
import { useEffect, useState } from "react";
import { Link, useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import type { SecRoute } from "../../api";
import { Back, Page, PickStep, Progress, ReadTick, StepRow, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Rich, Txt } from "../../security/html";
import { Book, TickMark } from "../../security/icons";
import { capital, done, listed, nextIn, platformOf, shelves, type Group, type Model, type Step } from "../../security/model";
import { calm } from "../../security/morph";
import { TrailContext } from "../../security/trail";
import { landOn, useSpy } from "./shared";

export function SecurityTrack({ id }: { id: string }) {
    const { model: m, failed, retry } = useSecurity();
    const g = m?.group.get(id);
    return (
        <Page title={g && capital(g.name)}>
            {!m ? <Waiting failed={failed} retry={retry} /> : g ? <Track key={id} m={m} g={g} /> : <div className="hx-empty"><h1>There is no track called {id}</h1><Link className="hx-btn" to="/security/tracks">See all tracks</Link></div>}
        </Page>
    );
}

const stepsOf = (m: Model, items: string[]) => items.flatMap((i) => m.step.get(i) ?? []);

function Track({ m, g }: { m: Model; g: Group }) {
    const route = m.routes[g.id];
    const next = nextIn(m, g);
    const inRoute = new Set(route?.stages.flatMap((s) => s.items));
    const rest = g.steps.filter((s) => !inRoute.has(s.id));
    const parts = route ? [] : shelves(m, g, rest);
    // in the order of the page, which is the order the arrows of a challenge follow
    const all = route ? listed(m, g) : parts.flatMap(([, l]) => l);
    // a challenge's way back names its row
    const { step } = useSearch({ strict: false }) as { step?: string };
    const navigate = useNavigate();
    const { history } = useRouter();
    useEffect(() => {
        if (!step || (history.location.state as { landed?: boolean }).landed) return;
        void navigate({ to: "/security/tracks/$id", params: { id: g.id }, replace: true, resetScroll: false, state: (s) => ({ ...s, landed: true }) });
        return landOn(step);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    // a sentence most of its steps share is said once, above them
    const times = new Map<string, number>();
    rest.forEach((s) => times.set(s.new, (times.get(s.new) ?? 0) + 1));
    const common = [...times].find(([t, n]) => n > 4 && n > rest.length / 2 && !/ task from /.test(t))?.[0];
    const system = !route && rest.length > 4 && rest.every((s) => s.platform === rest[0]!.platform) ? platformOf(rest[0]!) : undefined;
    const folder = /\bsource\b/.test(g.summary) ? undefined : rest.find((s) => / task from .*\. The folder/.test(s.new))?.new.match(/The folder has.*$/)?.[0];
    return (
        <TrailContext value={{ to: `/security/tracks/${g.id}`, label: capital(g.name), within: g.kind === "track" ? " in this track" : " in this list", ids: all.map((s) => s.id) }}>
            <div className="hx-top">
                <Back to="/security/tracks">All tracks</Back>
                <h1 className="hx-h1 sm">{capital(g.name)}</h1>
                <p className="hx-sub">{route?.summary ? <Rich html={route.summary} /> : g.summary}{common && <> <Txt>{common}</Txt></>}{folder && ` ${folder}`}{system && (system === "Any system" ? " They run on any system." : ` All of them: ${system}.`)}</p>
                <div className="hx-way">
                    <Progress m={m} steps={all} more=" solved" />
                    {next && <PickStep s={next} why={done(m, all) ? "Carry on with" : "Start with"} />}
                </div>
                {all.length > g.steps.length && <p className="hx-n2">{g.steps.length} belong to this track. The other {all.length - g.steps.length} are borrowed from the path and other tracks, and count in both places.</p>}
                {route ? <Route m={m} id={g.id} route={route} rest={rest} step={step} /> : <List m={m} parts={parts} common={common} bare={!!system} />}
            </div>
        </TrailContext>
    );
}

const Solved = ({ m, steps }: { m: Model; steps: Step[] }) => <p className="hx-n">{done(m, steps)} of {steps.length} solved</p>;

function List({ m, parts, common, bare }: { m: Model; parts: [string, Step[]][]; common: string | undefined; bare: boolean }) {
    const split = parts.length > 1;
    const rows = (l: Step[]) => l.map((s) => <StepRow key={s.id} m={m} s={s} bare={bare} text={s.new !== common && !/ task from /.test(s.new) ? undefined : split || s.new === common ? "" : `${s.subtopic} task`} />);
    return (
        <div style={{ marginTop: 30 }}>
            {split ? parts.map(([kind, l]) => (
                <section key={kind} className="hx-stage"><div><h2>{kind}</h2><Solved m={m} steps={l} /></div><ol className="hx-steps">{rows(l)}</ol></section>
            )) : <ol className="hx-steps">{rows(parts[0]![1])}</ol>}
        </div>
    );
}

function Route({ m, id, route, rest, step }: { m: Model; id: string; route: SecRoute; rest: Step[]; step: string | undefined }) {
    const left = (items: string[]) => stepsOf(m, items).some((s) => !m.solved.has(s.id));
    const now = Math.max(0, route.stages.findIndex((s) => left(s.items)));
    // on a phone one stage is open at a time
    const { stage } = useSearch({ strict: false }) as { stage?: number };
    const asked = stage && stage <= route.stages.length + Number(rest.length > 0) ? stage - 1 : undefined;
    const [open, setOpen] = useState(() => {
        const has = step ? route.stages.findIndex((s) => s.items.includes(step)) : -1;
        return asked ?? (has >= 0 ? has : step && rest.some((s) => s.id === step) ? route.stages.length : now);
    });
    // the address names the stage that was chosen, so a reload or a copied address opens it again
    const navigate = useNavigate();
    const { history } = useRouter();
    const name = (i: number | undefined) => void navigate({ to: "/security/tracks/$id", params: { id }, search: i === undefined ? {} : { stage: i + 1 }, replace: true, resetScroll: false, state: (s) => ({ ...s, landed: true }) });
    useEffect(() => {
        if (asked !== undefined && !(history.location.state as { landed?: boolean }).landed) go(asked);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    const [at, hold] = useSpy(() => [...document.querySelectorAll<HTMLElement>(".hx-stage")], 120, [route]);
    const go = (i: number) => {
        setOpen(i);
        name(i);
        hold(i);
        requestAnimationFrame(() => {
            const hdr = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")) || 0;
            const top = document.getElementById(`stage-${i}`)?.getBoundingClientRect().top;
            if (top !== undefined) scrollTo({ top: top + scrollY - hdr - 6, behavior: calm() ? "instant" : "smooth" });
        });
    };
    const fold = (i: number) => <button type="button" className="hx-lk hx-fo" aria-expanded={open === i} onClick={() => (setOpen(open === i ? -1 : i), name(open === i ? undefined : i))}>{open === i ? "Hide the steps" : "Show the steps"}</button>;
    return (
        <>
            {route.stages.length > 3 && (
                <nav className="hx-js" aria-label="Jump to a stage">
                    {route.stages.map((s, i) => {
                        const steps = stepsOf(m, s.items);
                        const n = done(m, steps);
                        // a title that brings its own number keeps that one
                        const own = s.title.match(/^(\d+(?:\.\d+)+|\d+(?=\.))\.? /);
                        const here = i === now && left(s.items);
                        return (
                            <button key={s.title} type="button" className={`${at === i ? "on" : ""}${here ? " now" : ""}`} aria-current={at === i ? "true" : undefined} onClick={() => go(i)}>
                                <b>{own?.[1] ?? i + 1}{here && <em>you are here</em>}</b>
                                <span>{s.title.slice(own?.[0].length ?? 0)}</span>
                                {steps.length > 0 && n === steps.length ? <small className="ok" role="img" aria-label="All solved"><TickMark /></small> : <small>{n}/{steps.length}</small>}
                                {n > 0 && n < steps.length && <i style={{ transform: `scaleX(${n / steps.length})` }} />}
                            </button>
                        );
                    })}
                </nav>
            )}
            <div style={{ marginTop: 30 }}>
                {route.stages.map((s, i) => (
                    <section key={s.title} id={`stage-${i}`} className={`hx-stage fold${open === i ? " open" : ""}`}>
                        <div>
                            <h2>{s.title}</h2>
                            <p><Rich html={s.text} /></p>
                            <Solved m={m} steps={stepsOf(m, s.items)} />
                            {s.links.length > 0 && <ul className="hx-read">{s.links.map(([label, url]) => <li key={url}><a className="hx-x" href={url} target="_blank" rel="noopener">{label}</a></li>)}</ul>}
                            {fold(i)}
                        </div>
                        <ol className="hx-steps">{s.items.map((item) => <Item key={item} m={m} item={item} />)}</ol>
                    </section>
                ))}
                {rest.length > 0 && (
                    <section id={`stage-${route.stages.length}`} className={`hx-stage fold${open === route.stages.length ? " open" : ""}`}>
                        <div><h2>Also in this track</h2>{fold(route.stages.length)}</div>
                        <ol className="hx-steps">{rest.map((s) => <StepRow key={s.id} m={m} s={s} />)}</ol>
                    </section>
                )}
            </div>
        </>
    );
}

/** A stage's item: a challenge, or a lesson to read on the way. */
function Item({ m, item }: { m: Model; item: string }) {
    const s = m.step.get(item);
    if (s) return <StepRow m={m} s={s} />;
    const l = m.lesson.get(item.replace("#", ""));
    return l ? (
        <li className={`hx-st${m.read.has(l.id) ? " ok" : ""}`}>
            <ReadTick m={m} l={l} />
            <i className="hx-b" style={{ "--t": "var(--sc)" } as React.CSSProperties}><Book /></i>
            <Link to="/security/lessons/$id" params={{ id: l.id }}><strong>{l.title}</strong><span><Txt>{l.summary}</Txt></span></Link>
            <div className="hx-tags"><span className="hx-pr">Lesson</span></div>
        </li>
    ) : null;
}
