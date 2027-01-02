// One challenge: where to get it, what to do, how to know you are done, a hint, and your own notes.
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useRouter } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { SecStepView } from "../../api";
import { Actions, Back, Bar, MiniRow, Musts, Page, Pager, SkillLink, SkillLinks, StepLink, Waiting, groupLink, stepTurn } from "../../security/bits";
import { restart, stepQuery, useProgress, useSecurity, useStep } from "../../security/data";
import { dropDraft, keepDraft, noteOf, withDraft } from "../../security/drafts";
import { Digits } from "../../security/digits";
import { Rich, Txt } from "../../security/html";
import { Chevron, Down, Left, Out, TickMark } from "../../security/icons";
import { DIFFICULTY, PRIORITY, RELEVANCE, after, alike, byteOf, capital, done, facts, host, learned, levelOf, notesOf, platformOf, sources, tone, type Group, type Model, type Skill, type Step } from "../../security/model";
import { useNarrow } from "../../security/narrow";
import { InRoles, NextInRole } from "../../security/roles";
import { others, pick, whyPicked } from "../../security/pick";
import { TrailContext, trailTo, useFollow, type Trail } from "../../security/trail";
import { ON_PAGE, stepBench } from "./benches";
import { jumpTo } from "./shared";

export function SecurityStep({ id }: { id: string }) {
    const { model: m, failed, retry } = useSecurity();
    const qc = useQueryClient();
    const q = useStep(id);
    const s = m?.step.get(id);
    return (
        <Page title={m && !s ? "No such challenge" : s?.title}>
            {m && !s ? (
                <div className="hx-empty"><h1>There is no challenge called {id}</h1><Link className="hx-btn" to="/security/challenges">See all challenges</Link></div>
            ) : m && s ? <Challenge key={id} m={m} s={s} v={q.data} wait={<Waiting failed={q.error} retry={() => restart(qc, stepQuery(id).queryKey)} what="The rest of this challenge" shape="body" />} /> : <Waiting failed={failed} retry={retry} what="The challenge" shape="step" />}
        </Page>
    );
}

/** `wait` stands below the name, which is known at once, until the rest (`v`) has come. */
function Challenge({ m, s, v, wait }: { m: Model; s: Step; v: SecStepView | undefined; wait: ReactNode }) {
    const p = useProgress();
    const solved = m.solved.has(s.id);
    // solving leaves the write-ups shut: opening them would move the button that was just pressed
    const [was, setWas] = useState(solved);
    // back to unsolved is another try: what opened by itself shuts
    if (was && !solved) setWas(false);
    const [trail] = useState(() => trailTo(s.id));
    // the exercise in the page's own bench was done
    const [proved, setProved] = useState(false);
    // what is written while working stands before the button that ends it
    const narrow = useNarrow(980);
    const phone = useNarrow(720);
    const level = levelOf(m, s);
    const list = trail ? trail.ids.flatMap((id) => m.step.get(id) ?? []) : (level ?? s.group).steps;
    const at = list.indexOf(s);
    const head = (
        <>
            <Ways m={m} g={level ?? s.group} id={s.id} trail={trail} />
            <div className="hx-hd">
                <b className={`hx-opc${solved ? " done" : ""}`} aria-hidden="true"><Digits code={byteOf(s)} lit={solved} /></b>
                <div><h1 className="hx-h1 sm">{s.title}</h1><p className="hx-sub" style={{ marginTop: 10 }}><Txt>{s.new}</Txt></p></div>
            </div>
        </>
    );
    if (!v) return <TrailContext value={null}><div className="hx-pg one" style={tone(s.topic)}><article className="hx-tx">{head}{wait}</article></div></TrailContext>;
    const full = v.step;
    const { open, solutions, both } = sources(full);
    const tasks = full.tasks.map((_, i) => v.state.tasks[i] ?? (solved && !s.own));
    const ticked = tasks.filter(Boolean).length;
    const lessons = full.lessons.flatMap((l) => m.lesson.get(l) ?? []);
    const near = full.related.flatMap((id) => m.step.get(id) ?? []);
    const like = near.length ? near : alike(m, s);
    const before = full.needs.flatMap((id) => m.step.get(id) ?? []);
    const same = s.repeats ? m.step.get(s.repeats) : undefined;
    const within = trail ? trail.within : level ? ` in level ${level.number}` : "";
    // a page with somewhere to go first keeps one filled button: marking waits for the tasks, or the bench
    const quiet = !proved && open.length > 0 && (full.tasks.length === 0 || ticked < full.tasks.length);
    const ids = trail && trail.to !== "/security" ? trail.ids : undefined;
    const bench = stepBench(s.id, (again) => <Onward m={m} s={s} ids={ids} quiet={again} />, () => setProved(true));
    // where the tool is a desktop program, a phone does the work on the page
    const here = bench && !s.own && open.length > 0 ? ON_PAGE[s.id] : undefined;
    const toWork = () => {
        jumpTo("bench", 14);
        // the keys go to the byte that is chosen. On a phone that would only move the page again
        if (!phone) document.querySelector<HTMLElement>("#bench [data-h][tabindex='0']")?.focus({ preventScroll: true });
    };
    const toBench = here && <button type="button" className={`hx-btn two${phone ? "" : " hx-quiet"}`} onClick={toWork}><span>{here}<small>on this page</small></span><Down /></button>;
    const task = (i: number) => p.task(s.id, i, tasks.map((t, j) => (i === j ? !t : t)));
    return (
        <TrailContext value={null}>
            <div className="hx-pg one" style={tone(s.topic)}>
                <article className="hx-tx">
                    {head}
                    <div className="hx-sum">
                        <ul className="hx-facts"><li className={`hx-pr ${s.priority}`}>{PRIORITY[s.priority]}</li>{[m.topics[s.topic]!, DIFFICULTY[s.difficulty]!, ...notesOf(m, s), ...facts(s)].map((f) => <li key={f}>{f}</li>)}</ul>
                    </div>
                    {before.length > 0 && (
                        <p className="hx-rf"><strong>Solve first</strong><span>{before.map((x) => <StepLink key={x.id} id={x.id} within=".hx-rf" className={m.solved.has(x.id) ? "ok" : undefined}>{m.solved.has(x.id) && <TickMark />}{x.title}</StepLink>)}</span></p>
                    )}
                    {lessons.length > 0 && (
                        <p className="hx-rf"><strong>Read first</strong><span>{lessons.map((l) => <Link key={l.id} to="/security/lessons/$id" params={{ id: l.id }} className={m.read.has(l.id) ? "ok" : undefined}>{m.read.has(l.id) && <TickMark />}{l.title}</Link>)}</span></p>
                    )}
                    {same && <p className="hx-gp">This repeats <StepLink id={same.id} within=".hx-gp" className="hx-x">{same.title}</StepLink>. Do that one. This entry stays because its own list has it too.</p>}
                    {full.server && <p className="hx-gp">It needs the contest's server, which may be gone. If it is, work from the files and check yourself with a write-up.</p>}
                    {full.local && <p className="hx-gp">It is a service, and you don't need the contest's server for it: the challenge folder has what it takes to start one on your own machine.</p>}
                    {s.own && bench}
                    {s.own && (
                        <section className="hx-alt">
                            <h2>{bench ? "For more, do this stand-in" : "Do this stand-in for now"}</h2>
                            <p>{full.alternative ? <Rich html={full.alternative} /> : "Pick any challenge of the same topic and difficulty."}</p>
                            <small>{bench ? "The full version isn't built yet." : "Our own version isn't built yet."} Its plan is further down.</small>
                        </section>
                    )}
                    {(open.length > 0 || full.password) && (
                        <div className="hx-links">
                            {phone && toBench}
                            {open.map(([label, url], i) => <a key={url} className={`hx-btn two${i || (phone && here) ? " hx-quiet" : ""}`} href={url} target="_blank" rel="noopener"><span>{label}<small>{host(url)}</small></span><Out /></a>)}
                            {!phone && toBench}
                            {full.password && <span>Zip password: <code>{full.password}</code></span>}
                        </div>
                    )}
                    {both && <p className="hx-gp">That page shows the solution too. Take the file from it, and read no further until you are done.</p>}
                    {!open.length && solutions.length > 0 && !s.own && <p className="hx-gp">The only source we know is a walkthrough, and it gives the answer away. It is under <b>Show write-ups</b>, further down.</p>}
                    {full.gap && <Gap m={m} gap={full.gap} rest={full.rest} />}
                    {!s.own && (
                        <>
                            {full.tasks.length > 0 && <h2 className="hx-h2" style={{ marginTop: 30 }}>Do this</h2>}
                            {full.tasks.map((t, i) => (
                                // the words tick it as well, but a link in them opens and text that is being selected stays
                                <div key={i} className="hx-task" onClick={(e) => !(e.target as Element).closest("a,button") && !getSelection()?.toString() && task(i)}>
                                    <button type="button" className="hx-ck" aria-pressed={tasks[i]} aria-label={`Task ${i + 1} done`} onClick={() => task(i)}><TickMark /></button>
                                    <div><Rich html={t} /></div>
                                </div>
                            ))}
                            {bench && <div id="bench">{bench}</div>}
                            {v.snippet && <div className="hx-body" style={{ marginTop: 22 }}><Rich html={v.snippet} /></div>}
                            {full.done_when && <div className="hx-goal"><b>You are done when</b><Rich html={full.done_when} /></div>}
                        </>
                    )}
                    {full.hint && !s.own && <details className="hx-hint"><summary>Show a hint<Chevron /></summary><p><Rich html={full.hint} /></p></details>}
                    {full.lectures.length > 0 && (
                        <section>
                            <h2 className="hx-h2">Lectures that go with it</h2>
                            <ul className="hx-read">{full.lectures.map(([n, title, video]) => <li key={video}><a className="hx-x" href={`https://www.youtube.com/watch?v=${video}`} target="_blank" rel="noopener">{n}. {title}</a></li>)}</ul>
                        </section>
                    )}
                    {full.reads.length > 0 && <section><h2 className="hx-h2">Papers and articles</h2><Links links={full.reads} /></section>}
                    {(solutions.length > 0 || full.tags.length > 0) && (
                        <details className="hx-hint hx-wri" open={was}>
                            <summary><span>{solutions.length ? "Show write-ups" : "Show the technique"}<small>{solved ? `compare ${solutions.length ? "them" : "it"} with your way` : "gives the answer away"}</small></span><Chevron /></summary>
                            <div>
                                {full.tags.length > 0 && <p><b>Techniques:</b> {full.tags.join(", ")}</p>}
                                {solutions.length > 0 && <Links links={solutions} />}
                            </div>
                        </details>
                    )}
                    {narrow && <Notes id={s.id} saved={v.state.note} />}
                    <div className="hx-row hx-act" style={{ marginTop: 28 }}>
                        <Actions m={m} s={s} ids={ids} quiet={quiet} />
                        {!solved && ticked > 0 && <span className="hx-dim" style={{ fontSize: 14 }} role="status">{ticked === full.tasks.length ? "Every task is ticked. Check the line above, then mark it." : `${ticked} of ${full.tasks.length} tasks ticked`}</span>}
                    </div>
                    {s.own && (full.tasks.length > 0 || full.done_when) && (
                        <details className="hx-hint plan">
                            <summary>What our own version will ask<Chevron /></summary>
                            <div>
                                {full.tasks.length > 0 && <ul>{full.tasks.map((t, i) => <li key={i}><Rich html={t} /></li>)}</ul>}
                                {full.done_when && <p><b>Done when:</b> <Rich html={full.done_when} /></p>}
                                {full.hint && <p><b>Hint:</b> <Rich html={full.hint} /></p>}
                            </div>
                        </details>
                    )}
                    <InRoles m={m} s={s} />
                    <NextInRole m={m} s={s} trail={trail} />
                    {like.length > 0 && <section className="hx-rel"><h2 className="hx-h2">{near.length ? "Related" : "More like this"}</h2><ol className="hx-steps">{like.map((x) => <MiniRow key={x.id} m={m} s={x} />)}</ol></section>}
                </article>
                <aside className="hx-info">
                    <section className="hx-fx">
                        <dl>
                            <div><dt>Topic</dt><dd>{m.topics[s.topic]}</dd></div>
                            <div><dt>Difficulty</dt><dd>{DIFFICULTY[s.difficulty]}{s.estimated && ", estimated"}<span className="hx-pips" aria-hidden="true">{[1, 2, 3, 4, 5].map((d) => <i key={d} className={d <= s.difficulty ? "on" : undefined} />)}</span></dd></div>
                            <div><dt>Priority</dt><dd>{[PRIORITY[s.priority], ...notesOf(m, s).map((n) => n.toLowerCase())].join(", ")}</dd></div>
                            <div><dt>Platform</dt><dd>{platformOf(s)}</dd></div>
                            {s.language && <div><dt>Language</dt><dd><Link className="hx-x" to="/security/challenges" search={{ language: s.language }} title={`All challenges in ${s.language}`}>{s.language}</Link></dd></div>}
                            {s.format && s.format !== "Any" && <div><dt>Format</dt><dd>{s.format}</dd></div>}
                            <div><dt>Kind</dt><dd>{s.kind}</dd></div>
                            {s.relevance && <div><dt>Useful for reversing</dt><dd>{RELEVANCE[s.relevance]}</dd></div>}
                            {level && level !== s.group && s.group.kind !== "level" && <div><dt>From</dt><dd><Link className="hx-x" {...groupLink(s.group)}>{capital(s.group.name)}</Link></dd></div>}
                        </dl>
                    </section>
                    {s.skill && (
                        <section className="hx-sks1">
                            <h2>{s.skill.kind === "list" ? "In the collection" : "The skill it trains"}</h2>
                            <p className="nm"><SkillLink m={m} id={s.skill.id} />{s.skill.kind !== "list" && learned(m, s.skill) && <em><TickMark />Learned</em>}</p>
                            <HowFar m={m} k={s.skill} />
                            {full.also.length > 0 && <p className="al">Also uses <SkillLinks m={m} ids={full.also} /></p>}
                        </section>
                    )}
                    {!narrow && <Notes id={s.id} saved={v.state.note} />}
                </aside>
                <Pager prev={stepTurn(list[at - 1])} next={stepTurn(list[at + 1])} within={within} />
            </div>
        </TrailContext>
    );
}

/** How far a skill is: its must-learns, which are what makes it learned. One without any has only how much of it is solved. */
function HowFar({ m, k }: { m: Model; k: Skill }) {
    const must = k.kind === "list" ? [] : k.once.filter((s) => s.priority === "must");
    const all = `${done(m, k.once)} of ${k.once.length} solved`;
    if (!must.length) return <div className="hx-tkf"><Bar value={done(m, k.once)} of={k.once.length} /><span>{all}</span></div>;
    return (
        <>
            {!learned(m, k) && <div className="hx-mus"><Musts m={m} k={k} /><span>{done(m, must)} of {must.length} must-learn{must.length === 1 ? "" : "s"}</span></div>}
            <p className="ct">{all}</p>
        </>
    );
}

/** What to press when the page's own exercise is done: mark the challenge, then open the next one. `quiet`: something else comes first. */
function Onward({ m, s, ids, quiet }: { m: Model; s: Step; ids: readonly string[] | undefined; quiet: boolean }) {
    const p = useProgress();
    const box = useRef<HTMLSpanElement>(null);
    const on = m.solved.has(s.id);
    const next = on ? after(m, s, ids) : null;
    // the button turns into the link, which takes the focus over
    const pressed = useRef(false);
    const cls = `hx-btn${quiet ? " hx-quiet" : ""}`;
    useEffect(() => {
        if (on && pressed.current) box.current?.querySelector("a")?.focus({ preventScroll: true });
        pressed.current = false;
    }, [on]);
    return (
        <span ref={box} className="hx-onw">
            {!on ? <button type="button" className={cls} onClick={() => ((pressed.current = true), void p.solve(s, true))}>{s.own ? "Mark done" : "Mark solved"}</button> : next && next.step !== s && <StepLink id={next.step.id} className={cls} data-next><span>{next.label}</span></StepLink>}
        </span>
    );
}

/** Why this one came up, where the way back does not say it already. `set`: `31 results: “heap”, Medium`; none when nothing was asked for. */
const WHY = {
    level: (set?: string) => (set ? "Picked to suit your level." : "Picked to suit your level. For harder ones, choose a difficulty in the list."),
    asked: () => "",
    solved: () => "You have solved all of these, so this is one to do again.",
};

/** Another from the same results, for a challenge that "Pick one for me" gave. Solved ones are passed over while there are others. */
function Another({ m, id, all, children }: { m: Model; id: string; all: string[]; children: ReactNode }) {
    const navigate = useNavigate();
    const follow = useFollow();
    const from = others(id, all);
    const { why, set } = whyPicked(id);
    if (!from) return children;
    const said = why && WHY[why](set);
    const open = from.filter((x) => x === id || !m.solved.has(x));
    const press = () => {
        const left = open.length > 1;
        // once what was narrowed down is used up, it is anything of the list
        const next = pick(left ? open : from, from === all ? undefined : left ? why : "solved", left ? set : undefined);
        follow(next);
        void navigate({ to: "/security/c/$id", params: { id: next } });
    };
    return (
        <>
            <button type="button" className="hx-back" onClick={press}>Pick another</button>
            {children}
            {said && <small className="hx-pw">{said}</small>}
        </>
    );
}

/** Back to the list it was opened from, and where it belongs. */
function Ways({ m, g, id, trail }: { m: Model; g: Group; id: string; trail: Trail | null }) {
    const router = useRouter();
    const name = g.kind === "level" ? `Level ${g.number}, ${g.name}` : capital(g.name);
    const home = g.kind === "level" ? "/security/path" : `/security/tracks/${g.id}`;
    const link = g.kind === "level" ? ({ to: "/security/path", search: { level: g.number!, step: id } } as const) : ({ to: "/security/tracks/$id", params: { id: g.id }, search: { step: id } } as const);
    // a picked one names what it was picked from
    const { set } = whyPicked(id);
    if (!trail || trail.to === home) return <p className="hx-bks"><Back {...link}>{name}</Back></p>;
    return (
        <p className="hx-bks">
            <a
                className="hx-back"
                href={trail.to}
                onClick={(e) => {
                    if (e.metaKey || e.ctrlKey || e.shiftKey) return;
                    e.preventDefault();
                    // one page back is the list as it was left: scrolled, and with the same rows
                    if (trail.steps === 1) router.history.back();
                    else router.history.push(trail.to);
                }}
            >
                <Left />Back to {set?.startsWith(`${trail.label}:`) ? set : trail.label}
            </a>
            <Another m={m} id={id} all={trail.ids}><Link className="hx-back" {...link}>In {g.kind === "level" ? name.replace("L", "l") : name}</Link></Another>
        </p>
    );
}

const Links = ({ links }: { links: [string, string][] }) => <ul className="hx-read">{links.map(([label, url]) => <li key={url}><a className="hx-x" href={url} target="_blank" rel="noopener">{label}</a> <small>{host(url)}</small></li>)}</ul>;

function Gap({ m, gap, rest }: { m: Model; gap: string; rest: string[] }) {
    const links = rest.flatMap((id) => {
        const s = m.step.get(id);
        const g = m.group.get(id);
        return s ? [<Link key={id} className="hx-x" to="/security/c/$id" params={{ id }}>{s.title}</Link>] : g ? [<Link key={id} className="hx-x" to="/security/tracks/$id" params={{ id }}>{g.name}</Link>] : [];
    });
    return <p className="hx-gp">{gap}{links.length > 0 && <> The rest is in {links.flatMap((l, i) => (i ? [", ", l] : [l]))}.</>}</p>;
}

/** The owner's notes: saved a moment after the last key, and when the page is left. Until the server has them they are kept on this
 *  device too (security/drafts.ts), and a save that failed is tried again. */
function Notes({ id, saved }: { id: string; saved: string }) {
    const p = useProgress();
    const [text, setText] = useState(() => noteOf(id, saved));
    const [state, setState] = useState<"" | "saving" | "saved" | "both" | "failed">("");
    /** What the server has, as far as this page knows. */
    const last = useRef(saved);
    const now = useRef(text);
    now.current = text;
    const busy = useRef(false);
    /** Set while this browser refuses to keep the text. */
    const loose = useRef(false);
    const box = useRef<HTMLTextAreaElement>(null);
    // as tall as what is in it, in a browser that can't do that by itself
    useLayoutEffect(() => {
        const e = box.current!;
        if (CSS.supports("field-sizing", "content")) return;
        e.style.height = "auto";
        e.style.height = `${e.scrollHeight + 2}px`;
    }, [text]);
    const show = (t: string) => {
        now.current = t;
        setText(t);
    };
    const save = () => {
        const t = now.current;
        if (t === last.current || busy.current) return;
        busy.current = true;
        setState("saving");
        void p.note(id, t, last.current).then((server) => {
            busy.current = false;
            if (server === undefined) return setState("failed");
            last.current = server;
            if (now.current === t) {
                show(server);
                setState(server === t ? "saved" : "both");
                return;
            }
            // more was typed meanwhile
            show(withDraft(server, { text: now.current, from: t }));
            loose.current = !keepDraft(id, now.current, server);
            save();
        });
    };
    const type = (t: string) => {
        setText(t);
        setState("");
        loose.current = !keepDraft(id, t, last.current);
        if (t === last.current) dropDraft(id, t);
    };
    // the save sent as the page closed may have arrived with nobody left to hear it: the copy kept here would bring old text back later
    useEffect(() => { dropDraft(id, saved); }, [id, saved]);
    // the note changed on another device: shown here, unless something is being written; then the save puts the two together
    useEffect(() => {
        if (saved === last.current || now.current !== last.current) return;
        last.current = saved;
        show(saved);
    }, [saved]);
    useEffect(() => {
        if (text === last.current) return;
        const t = setTimeout(save, 600);
        return () => clearTimeout(t);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [text]);
    useEffect(() => {
        if (state !== "failed") return;
        const t = setInterval(save, 15_000);
        addEventListener("online", save);
        return () => {
            clearInterval(t);
            removeEventListener("online", save);
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [state]);
    useEffect(() => {
        const leave = () => save();
        const warn = (e: BeforeUnloadEvent) => {
            if (loose.current && now.current !== last.current) e.preventDefault();
        };
        addEventListener("pagehide", leave);
        addEventListener("beforeunload", warn);
        return () => {
            removeEventListener("pagehide", leave);
            removeEventListener("beforeunload", warn);
            leave();
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    return (
        <section className="hx-note">
            <label htmlFor="note">Your notes</label>
            <textarea ref={box} id="note" value={text} maxLength={20_000} placeholder="What the check does, offsets, names you gave things" onChange={(e) => type(e.target.value)} onBlur={save} />
            <small role="status">{state === "saved" && "Saved"}{state === "both" && "Also changed on another device. Both texts are here."}{state === "failed" && <>{loose.current ? "Not saved." : "Kept on this device only."} <button type="button" className="hx-lk" onClick={save}>Try again</button></>}</small>
        </section>
    );
}
