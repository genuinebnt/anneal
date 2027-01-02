// The path: eight levels drawn the way a disassembler draws a program. Most hard jumps have a readiness check before them, and "not
// yet" is a jump back to the steps to redo.
import { Link, useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { SecCheck } from "../../api";
import { Bar, Byte, Intro, Page, StepLink, StepRow, Waiting } from "../../security/bits";
import { useProgress, useSecurity } from "../../security/data";
import { Rich, Txt } from "../../security/html";
import { Chevron, Right, TickMark } from "../../security/icons";
import { done, levelOf, levels, listed, mastered, nextUp, tone, type Group, type Model } from "../../security/model";
import { calm } from "../../security/morph";
import { keep, kept as reloaded } from "../../security/reload";
import { scrollPage, sight } from "../../security/sight";
import { TrailContext } from "../../security/trail";
import { landOn, useSpy } from "./shared";

/** The levels left open, so Back finds them open. */
let kept: Set<string> | null = null;
/** The check that was answered with "not yet" last: its steps stand first in their level, also after a look at one of them. */
let unready: number | null = null;
interface Landed {
    landed?: boolean;
}

export function SecurityPath() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="The path">{m ? <Flow m={m} /> : <Waiting failed={failed} retry={retry} shape="path" title="The path" />}</Page>;
}

/** Names that keep their capitals in the middle of a sentence. */
const inline = (name: string) => (/^(ROP|Flare-On)$/.test(name) ? name : name.toLowerCase());

function Flow({ m }: { m: Model }) {
    const { level: asked, step } = useSearch({ strict: false }) as { level?: number; step?: string };
    const navigate = useNavigate();
    const all = levels(m);
    const next = nextUp(m);
    const current = next && levelOf(m, next);
    const { history } = useRouter();
    /** This entry of the history was landed on before, and the page is still as it was left: Back must not move it. */
    kept ??= reloaded<string[]>("levels") ? new Set(reloaded<string[]>("levels")) : null;
    const back = useRef(!!kept && !!(history.location.state as Landed).landed);
    const [open, setOpen] = useState(() => (asked && !back.current ? new Set([`L${asked}`]) : (kept ?? new Set(current ? [current.id] : []))));
    /** What a jump landed on: a level, or a challenge in it. */
    const [hit, setHit] = useState<{ level: number; row?: string } | null>(null);
    const [redo, setRedo] = useState(() => (back.current ? m.path.checks.find((c) => c.before === unready) : undefined));
    unready = redo?.before ?? null;
    const flow = useRef<HTMLDivElement>(null);
    kept = open;
    useEffect(() => { keep("levels", [...open]); }, [open]);

    // the address names the level opened last, so a reload or a copied address opens it again
    const named = useRef(back.current ? asked : undefined);
    const name = (level: number | undefined) => {
        named.current = level;
        void navigate({ to: "/security/path", search: level ? { level } : {}, replace: true, resetScroll: false, state: (s) => ({ ...s, landed: true }) });
    };
    const show = (id: string, on: boolean) => setOpen((o) => new Set(on ? [...o, id] : [...o].filter((x) => x !== id)));
    /** The level that was just opened by hand. */
    const [fresh, setFresh] = useState<{ level: number } | null>(null);
    // its first rows come into view; one that shows them already stays where it is
    useEffect(() => {
        const box = fresh && flow.current?.querySelector<HTMLElement>(`#level-${fresh.level}`);
        const row = box && [...box.querySelectorAll(".hx-st")].slice(0, 3).at(-1);
        const [top, low] = sight();
        if (row && row.getBoundingClientRect().bottom > low) scrollPage(box.getBoundingClientRect().top - top - 14);
    }, [fresh]);
    const toggle = (g: Group, on: boolean) => {
        show(g.id, on);
        setFresh(on ? { level: g.number! } : null);
        if (on) name(g.number ?? undefined);
        else if (asked === g.number) name(undefined);
    };
    const jump = (n: number, check?: SecCheck) => {
        show(`L${n}`, true);
        setRedo(check);
        setHit({ level: n });
        name(n);
    };
    useEffect(() => {
        if (!hit) return;
        if (hit.row) return landOn(hit.row);
        const box = flow.current?.querySelector<HTMLElement>(`#level-${hit.level}`);
        const land = (behavior: ScrollBehavior) => {
            const hdr = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")) || 0;
            if (box) scrollTo({ top: box.getBoundingClientRect().top + scrollY - hdr - 14, behavior });
        };
        land(calm() ? "instant" : "smooth");
        box?.querySelector("button")?.focus({ preventScroll: true });
        // letters that arrive after the first jump change the lines above the level, and would leave it under the header
        let mine = document.fonts.status === "loading";
        const free = () => (mine = false);
        const kinds = ["wheel", "touchstart", "pointerdown", "keydown"];
        kinds.forEach((k) => addEventListener(k, free, { passive: true }));
        void document.fonts.ready.then(() => mine && land("instant"));
        const t = setTimeout(() => setHit(null), 1400);
        return () => {
            free();
            clearTimeout(t);
            kinds.forEach((k) => removeEventListener(k, free));
        };
    }, [hit]);
    // a link from elsewhere names the level it means
    useEffect(() => {
        if (!asked || asked === named.current) return;
        jump(asked);
        if (step && m.step.get(step)?.level === asked) setHit({ level: asked, row: step });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [asked]);

    const [at, hold] = useSpy(() => [...(flow.current?.querySelectorAll<HTMLElement>(".hx-blk") ?? [])], 120, [open]);
    const topics = m.topics.map((name, i) => ({ name, i, steps: all.flatMap((g) => g.steps.filter((s) => s.topic === i)) })).filter((t) => t.steps.length);
    const started = m.solved.size > 0;
    return (
        <TrailContext value={{ to: "/security/path", label: "the path", within: "", ids: all.flatMap((g) => g.steps.map((s) => s.id)) }}>
            <div className="hx-top">
                <Intro title="The path" />
                <div className="hx-two">
                    <div className="hx-flow" ref={flow}>
                        <Jumps m={m} open={open} />
                        {all.map((g, i) => (
                            <Level key={g.id} m={m} g={g} before={all[i - 1]} current={g === current} open={open.has(g.id)} hit={hit?.level === g.number && !hit.row} redo={redo && Number(redo.back) === g.number ? redo : undefined} onToggle={(on) => toggle(g, on)} onJump={jump} />
                        ))}
                    </div>
                    <aside className="hx-rail">
                        <section>
                            <h2>{!next ? "All eight levels done" : started ? "Carry on" : "Start here"}</h2>
                            {!next && <p>That was the whole path. <Link className="hx-x" to="/security/tracks">The tracks and contests</Link> are next, or <Link className="hx-x" to="/security/challenges" search={{ state: "todo", diff: "5" }}>the hardest challenges you have left</Link>.</p>}
                            {next && <StepLink id={next.id} within=".hx-go" className="hx-go" style={tone(next.topic)}>
                                <Byte m={m} s={next} />
                                <span><strong>{next.title}</strong><small><Txt>{next.new}</Txt></small></span>
                            </StepLink>}
                        </section>
                        <section>
                            <h2>Jump to a level</h2>
                            <div className="hx-jmp">
                                {all.map((g, i) => {
                                    const full = mastered(m, g);
                                    return (
                                        <button key={g.id} type="button" className={`hx-ib${full ? " full" : g === current ? " cur" : ""}`} aria-current={i === at || undefined} onClick={() => (hold(i), jump(g.number!))} aria-label={`Level ${g.number}, ${g.name}${full ? ", must-learns done" : g === current ? ", your next challenge is here" : ""}`}>
                                            {g.number}
                                        </button>
                                    );
                                })}
                            </div>
                            {current && <p className="hx-jk"><i />Your next challenge is in level {current.number}</p>}
                        </section>
                        <section>
                            <h2>Your balance of topics</h2>
                            <p>Solved on the path, by topic. A short bar is a good place to switch to: press it for what is left there.</p>
                            <ul className="hx-bal">
                                {topics.map((t) => (
                                    <li key={t.i}><Link to="/security/challenges" search={{ topic: t.i, from: "level", state: "todo" }} aria-label={`${t.name}: ${done(m, t.steps)} of ${t.steps.length} solved. Show the rest.`}><span>{t.name}</span><Bar value={done(m, t.steps)} of={t.steps.length} color={`var(--tp${t.i})`} /><b>{done(m, t.steps)}/{t.steps.length}</b></Link></li>
                                ))}
                            </ul>
                        </section>
                    </aside>
                </div>
            </div>
        </TrailContext>
    );
}

interface LevelProps {
    m: Model;
    g: Group;
    before: Group | undefined;
    current: boolean;
    open: boolean;
    /** A jump landed here. */
    hit: boolean;
    /** The check that was not passed yet and sends here. */
    redo: SecCheck | undefined;
    onToggle: (on: boolean) => void;
    onJump: (level: number, check?: SecCheck) => void;
}

function Level({ m, g, before, current, open, hit, redo, onToggle, onJump }: LevelProps) {
    const full = mastered(m, g);
    // the last must-learn was solved while the path was open: the level's number and the line to the next one light up
    const was = useRef(full);
    const [won, setWon] = useState(false);
    useEffect(() => {
        if (full && !was.current) setWon(true);
        was.current = full;
    }, [full]);
    const shown = useRef(false);
    useEffect(() => {
        shown.current = true;
    }, []);
    const check = m.path.checks.find((c) => c.before === g.number);
    const fed = before && mastered(m, before) ? " fed" : "";
    return (
        <>
            {check ? <Gate m={m} c={check} fed={fed} onJump={onJump} /> : before && <div className={`hx-join${fed}`} />}
            <section className={`hx-pn hx-blk${current ? " cur" : ""}${full ? " full" : ""}${hit ? " hit" : ""}${won ? " won" : ""}`} id={`level-${g.number}`}>
                <button type="button" aria-expanded={open} aria-controls={`in-${g.number}`} onClick={() => onToggle(!open)}>
                    <span className="lv">{g.number}</span>
                    <h2>{g.name}</h2>
                    <span className="ct">{full && <em><TickMark />Must-learns done</em>}{done(m, g.steps)}/{g.steps.length}<Chevron /></span>
                    <span className="ds">{g.summary}</span>
                    <span className="hx-strip" aria-hidden="true">{g.steps.map((s) => <i key={s.id} className={m.solved.has(s.id) ? "done" : undefined} style={tone(s.topic)} />)}</span>
                </button>
                <div className="hx-in" id={`in-${g.number}`} hidden={!open}>{open && <Inside m={m} g={g} full={full} redo={redo} fresh={shown.current} />}</div>
            </section>
        </>
    );
}

function Inside({ m, g, full, redo, fresh }: { m: Model; g: Group; full: boolean; redo: SecCheck | undefined; fresh: boolean }) {
    // only a level that was opened here comes in row by row, not one that was open when the page came
    const [moves] = useState(fresh);
    const note = m.path.levels.find((l) => l.number === g.number);
    return (
        <div className={`hx-drop${moves ? " hx-new" : ""}`}>
            {redo && <Redo m={m} c={redo} />}
            {note && !full && !redo && <p className="hx-skip"><b>Skip this level if you can already</b> {note.skip}.</p>}
            <ol className="hx-steps">{g.steps.slice(0, g.walk).map((s) => <StepRow key={s.id} m={m} s={s} />)}</ol>
            {g.steps.length > g.walk && (
                <>
                    {g.walk > 0 && <h3 className="hx-h3">Also at this level<small>not needed to go on</small></h3>}
                    <ol className="hx-steps">{g.steps.slice(g.walk).map((s) => <StepRow key={s.id} m={m} s={s} />)}</ol>
                </>
            )}
            <div className="hx-side hx-tx">
                {g.read && <div><b>Read or watch alongside</b><Rich html={g.read} /></div>}
                {g.extra && <div><b>Extra practice</b><Rich html={g.extra} /></div>}
                {note && full && <div><b>You can now</b>{note.skip}.</div>}
            </div>
            {note?.opens.map((id) => {
                const t = m.group.get(id);
                return t && (
                    <Link key={id} className="hx-fork" to="/security/tracks/$id" params={{ id }}>
                        <strong>{t.name}</strong><span>opens here, {listed(m, t).length} challenges beside the path</span><Right />
                    </Link>
                );
            })}
        </div>
    );
}

/** The few steps a check asks for, before all the others of their level, and the way back to the check. */
function Redo({ m, c }: { m: Model; c: SecCheck }) {
    const steps = c.steps.flatMap((id) => m.step.get(id) ?? []);
    const back = () => {
        const gate = document.querySelector<HTMLElement>(`.hx-gate[data-from="${c.before}"]`)!;
        gate.scrollIntoView({ block: "center", behavior: calm() ? "instant" : "smooth" });
        gate.querySelector<HTMLElement>("button")?.focus({ preventScroll: true });
    };
    return (
        <div className="hx-redo">
            <div><h3>Redo {steps.length > 1 ? `these ${steps.length}` : "this one"} before {inline(c.name)}</h3><button type="button" className="hx-lk" onClick={back}>Back to the check</button></div>
            <ol className="hx-steps">{steps.map((s) => <StepRow key={s.id} m={m} s={s} />)}</ol>
        </div>
    );
}

/** A readiness check, drawn as the branch before a level. */
function Gate({ m, c, fed, onJump }: { m: Model; c: SecCheck; fed: string; onJump: (level: number, check?: SecCheck) => void }) {
    const p = useProgress();
    const passed = m.passed.has(c.before);
    // the button that was pressed goes away, so the one in its place takes the focus
    const button = useRef<HTMLButtonElement>(null);
    const pressed = useRef(false);
    useEffect(() => {
        if (pressed.current) button.current?.focus({ preventScroll: true });
        pressed.current = false;
    }, [passed]);
    const pass = (on: boolean) => {
        pressed.current = true;
        p.pass(c.before, on);
    };
    const said = `check-${c.before}`;
    const lesson = c.back[0] === "#" ? c.back.slice(1) : null;
    return (
        <div className={`hx-gate${passed ? " yes" : ""}${fed}`} data-from={c.before} data-to={lesson || passed ? undefined : c.back}>
            <span className="hx-dia" aria-hidden="true">{passed && <TickMark />}</span>
            {passed ? (
                <>
                    <p id={said}><b>Ready for {inline(c.name)}.</b> You passed this check.</p>
                    <button ref={button} type="button" className="hx-lk" aria-describedby={said} onClick={() => pass(false)}>Undo</button>
                </>
            ) : (
                <div>
                    <p id={said}><b>Ready for {inline(c.name)}?</b> {c.test}</p>
                    <div className="hx-row">
                        <button ref={button} type="button" className="hx-btn hx-quiet" aria-describedby={said} onClick={() => pass(true)}>I can do this</button>
                        {lesson ? <Link className="hx-lk no" to="/security/lessons/$id" params={{ id: lesson }}>Not yet, {c.redo}</Link> : <button type="button" className="hx-lk no" onClick={() => onJump(Number(c.back), c)}>Not yet, {c.redo}</button>}
                    </div>
                </div>
            )}
        </div>
    );
}

/** The dashed lines that go back from a check to the level to redo, drawn from where both stand. The one whose link is pointed at is red. */
function Jumps({ m, open }: { m: Model; open: ReadonlySet<string> }) {
    const box = useRef<SVGSVGElement>(null);
    const [lines, setLines] = useState<{ from: string; d: string; head: string }[]>([]);
    const [hot, setHot] = useState<string | null>(null);
    const passed = useMemo(() => [...m.passed].join(), [m.passed]);
    useLayoutEffect(() => {
        const f = box.current!.parentElement!;
        const draw = () => {
            const top = f.getBoundingClientRect().top;
            setLines(
                [...f.querySelectorAll<HTMLElement>(".hx-gate")].flatMap((g, i) => {
                    const to = g.dataset.to && f.querySelector(`#level-${g.dataset.to}`);
                    if (!to) return [];
                    const a = g.querySelector(".hx-dia")!.getBoundingClientRect();
                    const y1 = Math.round(a.top + a.height / 2 - top);
                    const y2 = Math.round(to.getBoundingClientRect().top - top + 34);
                    const x = 46 - (i % 4) * 11; // each line has its own lane
                    return [{ from: g.dataset.from!, d: `M84 ${y1}H${x + 7}q-7 0-7-7V${y2 + 7}q0-7 7-7H58`, head: `M53 ${y2 - 4.5}l6 4.5-6 4.5` }];
                }),
            );
        };
        draw();
        const ro = new ResizeObserver(draw);
        ro.observe(f);
        const over = (e: PointerEvent) => setHot((e.target as Element).closest(".no") ? ((e.target as Element).closest<HTMLElement>(".hx-gate")?.dataset.from ?? null) : null);
        f.addEventListener("pointerover", over);
        return () => {
            ro.disconnect();
            f.removeEventListener("pointerover", over);
        };
    }, [passed, open]);
    return (
        <svg aria-hidden="true" ref={box}>
            {lines.map((l) => <g key={l.from} className={hot === l.from ? "hot" : undefined}><path d={l.d} /><path className="h" d={l.head} /></g>)}
        </svg>
    );
}
