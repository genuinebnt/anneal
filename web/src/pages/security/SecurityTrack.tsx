// One track, library or contest. A track with a route is walked in stages, which borrow steps from the path and from other tracks;
// the rest are lists, split by kind when they are long.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type FocusEvent, type ReactNode } from "react";
import { Link, useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import { Back, NextContext, Page, PickStep, Progress, ReadTick, StepRow, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Rich, Txt } from "../../security/html";
import { Book, TickMark } from "../../security/icons";
import { capital, done, listed, nextIn, platformOf, shelves, type Group, type Model, type Step } from "../../security/model";
import { TrailContext } from "../../security/trail";
import { jumpTo, landOn, useSpy } from "./shared";

export function SecurityTrack({ id }: { id: string }) {
    const { model: m, failed, retry } = useSecurity();
    const g = m?.group.get(id);
    return (
        <Page title={m && !g ? "No such track" : g && capital(g.name)}>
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
                <header className="hx-lead">
                    <div>
                        <h1 className="hx-h1 sm">{capital(g.name)}</h1>
                        <p className="hx-sub">{route?.summary ? <Rich html={route.summary} /> : g.summary}{common && <> <Txt>{common}</Txt></>}{folder && ` ${folder}`}{system && (system === "Any system" ? " They run on any system." : ` All of them: ${system}.`)}</p>
                    </div>
                    <div className="hx-way">
                        <Progress m={m} steps={all} more={g.kind === "library" ? " entries solved" : " solved"} />
                        {next && <PickStep s={next} why={done(m, all) ? "Carry on with" : "Start with"} />}
                    </div>
                </header>
                {all.length > g.steps.length && <p className="hx-n2">{g.steps.length} belong to this track. The other {all.length - g.steps.length} are borrowed from the path and other tracks, and count in both places.</p>}
                <NextContext value={next?.id}>{route ? <Stages m={m} id={g.id} stages={route.stages.map((s) => ({ ...s, steps: stepsOf(m, s.items), beside: s.links.length > 0 && <ul className="hx-read">{s.links.map(([label, url]) => <li key={url}><a className="hx-x" href={url} target="_blank" rel="noopener">{label}</a></li>)}</ul>, rows: s.items.map((item) => <Item key={item} m={m} item={item} />) }))} rest={rest} step={step} /> : <List m={m} parts={parts} common={common} bare={!!system} />}</NextContext>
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

export interface StageView {
    title: string;
    /** HTML. */
    text: string;
    /** Everything in it, as the address of a row may name it. */
    items: string[];
    /** What it counts. */
    steps: Step[];
    /** What stands under the count, beside the rows. */
    beside: ReactNode;
    rows: ReactNode;
}

/** A track walked in stages, with a way to jump to each. `role`: it is a track by job, which has its own address; `bar` stands above the stages. */
export function Stages({ m, id, role = false, stages, rest = [], step, bar }: { m: Model; id: string; role?: boolean; stages: StageView[]; rest?: Step[]; step: string | undefined; bar?: ReactNode }) {
    const left = (s: StageView) => s.steps.some((x) => !m.solved.has(x.id));
    const now = Math.max(0, stages.findIndex(left));
    // on a phone one stage is open at a time
    const { stage, show } = useSearch({ strict: false }) as { stage?: number; show?: "core" };
    const asked = stage && stage <= stages.length + Number(rest.length > 0) ? stage - 1 : undefined;
    const [open, setOpen] = useState(() => {
        const has = step ? stages.findIndex((s) => s.items.includes(step)) : -1;
        return asked ?? (has >= 0 ? has : step && rest.some((s) => s.id === step) ? stages.length : now);
    });
    // the address names the stage that was chosen, so a reload or a copied address opens it again
    const navigate = useNavigate();
    const { history } = useRouter();
    const name = (i: number | undefined) => void navigate({ to: role ? "/security/roles/$id" : "/security/tracks/$id", params: { id }, search: { ...(show ? { show } : {}), ...(i === undefined ? {} : { stage: i + 1 }) }, replace: true, resetScroll: false, state: (s) => ({ ...s, landed: true }) });
    useEffect(() => {
        if (asked !== undefined && !(history.location.state as { landed?: boolean }).landed) go(asked);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    const [at, hold] = useSpy(() => [...document.querySelectorAll<HTMLElement>(".hx-stage")], 120, [id]);
    const go = (i: number) => {
        setOpen(i);
        name(i);
        hold(i);
        requestAnimationFrame(() => jumpTo(`stage-${i}`, 6));
    };
    /** The numbers stay over the column beside the rows: a link the keyboard comes to is moved out from under them. */
    const uncovered = (e: FocusEvent<HTMLDivElement>) => {
        const nav = e.currentTarget.querySelector<HTMLElement>(".hx-jmp.on");
        if (!nav || nav.contains(e.target) || !e.target.matches(":focus-visible")) return;
        const over = nav.getBoundingClientRect();
        const r = e.target.getBoundingClientRect();
        if (r.left < over.right && r.top < over.bottom && r.bottom > 0) scrollBy({ top: r.top - over.bottom - 8, behavior: "instant" });
    };
    const fold = (i: number) => <button type="button" className="hx-lk hx-fo" aria-expanded={open === i} onClick={() => (setOpen(open === i ? -1 : i), name(open === i ? undefined : i))}>{open === i ? "Hide the steps" : "Show the steps"}</button>;
    return (
        <>
            {stages.length > 3 && (
                <nav className="hx-js" aria-label="Jump to a stage">
                    {stages.map((s, i) => {
                        const { steps } = s;
                        const n = done(m, steps);
                        const own = ownNumber(s);
                        const here = i === now && left(s);
                        return (
                            <button key={s.title} type="button" className={here ? "now" : undefined} aria-current={here ? "step" : undefined} onClick={() => go(i)}>
                                <b>{own?.[1] ?? i + 1}{here && <em>you are here</em>}</b>
                                <span>{s.title.slice(own?.[0].length ?? 0)}</span>
                                {steps.length > 0 && n === steps.length ? <small className="ok" role="img" aria-label="All solved"><TickMark /></small> : <small>{n}/{steps.length}</small>}
                                {n < steps.length && <i style={{ "--p": n / steps.length } as CSSProperties} />}
                            </button>
                        );
                    })}
                </nav>
            )}
            {bar}
            <div className="hx-sgs" style={{ marginTop: bar ? 20 : 30 }} onFocus={uncovered}>
                {stages.length > 3 && <Numbers m={m} stages={stages} at={at} now={left(stages[now]!) ? now : -1} go={go} />}
                {stages.map((s, i) => (
                    <section key={s.title} id={`stage-${i}`} className={`hx-stage fold${open === i ? " open" : ""}`}>
                        <div>
                            <h2>{s.title}</h2>
                            <p><Rich html={s.text} /></p>
                            <Solved m={m} steps={s.steps} />
                            {s.beside}
                            {fold(i)}
                        </div>
                        <ol className="hx-steps">{s.rows}</ol>
                    </section>
                ))}
                {rest.length > 0 && (
                    <section id={`stage-${stages.length}`} className={`hx-stage fold${open === stages.length ? " open" : ""}`}>
                        <div><h2>Also in this track</h2>{fold(stages.length)}</div>
                        <ol className="hx-steps">{rest.map((s) => <StepRow key={s.id} m={m} s={s} />)}</ol>
                    </section>
                )}
            </div>
        </>
    );
}

/** The number a title brings itself. */
const ownNumber = (s: StageView) => s.title.match(/^(\d+(?:\.\d+)+|\d+(?=\.))\.? /);

/** The stages as numbers, which stay above the title of the stage in view once the tiles are out of sight. The text of a first stage with
 *  few rows cannot wait under them: then they come once it has scrolled away. */
function Numbers({ m, stages, at, now, go }: { m: Model; stages: StageView[]; at: number; now: number; go: (i: number) => void }) {
    const box = useRef<HTMLElement>(null);
    const [on, setOn] = useState(false);
    // the titles stop under it, however many rows it takes
    useLayoutEffect(() => {
        const nav = box.current!;
        const all = nav.closest<HTMLElement>(".hx-sgs")!;
        const first = all.querySelector<HTMLElement>(".hx-stage")!;
        const [text, rows] = first.children as unknown as [HTMLElement, HTMLElement];
        let seen: IntersectionObserver | undefined;
        const fit = () => {
            const tall = nav.offsetHeight;
            all.style.setProperty("--sj", `${tall}px`);
            const hdr = Math.round(parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")) || 0);
            const waits = rows.offsetHeight - text.offsetHeight > 2 * tall;
            seen?.disconnect();
            // on once the stages reach the header, or once the first one's text is under it
            seen = new IntersectionObserver(([e]) => setOn(waits ? e!.isIntersecting : !e!.isIntersecting && e!.boundingClientRect.top < 0), { rootMargin: waits ? `-${hdr}px 0px ${hdr + 1 - innerHeight}px` : `-${hdr + tall}px 0px 0px` });
            seen.observe(waits ? all : first);
        };
        fit();
        const ro = new ResizeObserver(fit);
        [nav, text, rows].forEach((e) => ro.observe(e));
        addEventListener("resize", fit);
        return () => {
            removeEventListener("resize", fit);
            ro.disconnect();
            seen?.disconnect();
        };
    }, []);
    return (
        <div className="hx-sgn">
            <nav ref={box} className={`hx-jmp${on ? " on" : ""}`} aria-label="Stages">
                {stages.map((s, i) => {
                    const n = done(m, s.steps);
                    const full = s.steps.length > 0 && n === s.steps.length;
                    return <button key={s.title} type="button" className={`hx-ib${full ? " full" : i === now ? " cur" : ""}`} aria-current={i === at || undefined} title={s.title} aria-label={`Stage ${ownNumber(s)?.[1] ?? i + 1}, ${s.title}, ${full ? "all solved" : `${n} of ${s.steps.length} solved`}${i === now ? ", you are here" : ""}`} onClick={() => go(i)}>{ownNumber(s)?.[1] ?? i + 1}</button>;
                })}
            </nav>
        </div>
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
