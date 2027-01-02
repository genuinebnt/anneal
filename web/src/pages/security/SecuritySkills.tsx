// What there is to be good at: every skill by topic, in the order to learn them, with how far you are in each.
import { useEffect, useRef, useState } from "react";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { Musts, Intro, Page, SkillLinks, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Chevron } from "../../security/icons";
import { done, isOpen, isStarted, mastered, nextUp, tone, type Model, type Skill } from "../../security/model";
import { useNarrow } from "../../security/narrow";
import { Topics, useSpy } from "./shared";

/** The topics unfolded on a phone, so Back finds them as they were. */
let kept: ReadonlySet<number> | undefined;
/** How many of the open skills each part shows at first, and the parts that were opened to all of theirs. */
const FEW = 8;
let whole: ReadonlySet<string> = new Set();

export function SecuritySkills() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Skills">{m ? <Skills m={m} /> : <Waiting failed={failed} retry={retry} shape="skills" title="Skills" />}</Page>;
}

function Skills({ m }: { m: Model }) {
    const { topic, now } = useSearch({ strict: false }) as { topic?: number; now?: true };
    const navigate = useNavigate();
    const go = (search: { topic?: number; now?: true }) => void navigate({ to: "/security/skills", search, replace: true, resetScroll: false });
    const phone = useNarrow(720);
    const [open, setOpen] = useState<ReadonlySet<number>>(() => kept ?? new Set([nextUp(m)?.skill?.topic ?? 0]));
    const fold = (i: number) => {
        const next = new Set(open);
        if (!next.delete(i)) next.add(i);
        setOpen((kept = next));
    };
    const inTopic = (k: Skill) => topic === undefined || k.topic === topic;
    const order = m.topics.map((_, i) => i);
    const topics = order.filter((i) => topic === undefined || i === topic).map((i) => ({ i, all: m.skills.filter((k) => k.topic === i) })).filter((t) => t.all.length);
    const ready = order.flatMap((i) => m.skills.filter((k) => k.topic === i && inTopic(k) && isOpen(m, k)));
    const [all, setAll] = useState(whole);
    const left = (k: Skill) => k.once.filter((s) => s.priority === "must" && !m.solved.has(s.id)).length;
    // what is nearest to learned first, and of those the earliest level
    ready.sort((a, b) => left(a) - left(b) || a.level - b.level);
    const groups: [string, string, Skill[]][] = [
        ["Under way", "You solved some of their must-learns, or the path asks for them next. The nearest to learned come first.", ready.filter((k) => isStarted(m, k))],
        ["Ready to start", "What they need is learned, and you have reached their level.", ready.filter((k) => !isStarted(m, k))],
    ];
    // the line over the list counts as its first part: before it no topic is reached
    const [at] = useSpy(() => [...document.querySelectorAll<HTMLElement>(".hx-skk,.hx-sks")], 110, [topic, now, phone]);
    const list = useRef<HTMLDivElement>(null);
    const was = useRef(topic);
    useEffect(() => {
        if (was.current === topic) return;
        was.current = topic;
        // chosen from the row that stays in sight: the new list is shown from its start
        const room = document.querySelector(".hx-pin")!.getBoundingClientRect().bottom;
        const top = list.current!.getBoundingClientRect().top;
        if (top < room) scrollBy({ top: top - room, behavior: "instant" });
    }, [topic]);
    return (
        <div className="hx-top">
            <Intro title="Skills" />
            <div className="hx-pin"><Topics m={m} value={topic} here={topic === undefined && !now && !phone ? topics[at - 1]?.i : undefined} onChange={(t) => go({ topic: t, now })} /></div>
            <div className="hx-row" style={{ marginTop: 18 }}>
                <div className="hx-segm" role="group" aria-label="Show">
                    <button type="button" aria-pressed={!now} onClick={() => go({ topic })}>All skills</button>
                    <button type="button" aria-pressed={!!now} onClick={() => go({ topic, now: true })}>Open to you now</button>
                </div>
            </div>
            <p className="hx-skk"><i /> is a must-learn. Solve them all and the skill is learned; the rest is practice. <b>L3</b> is the level a skill starts at.</p>
            <div style={{ marginTop: 26 }} ref={list}>
                {now ? groups.filter(([, , l]) => l.length).map(([name, text, l]) => (
                    <section key={name} className="hx-stage hx-sks">
                        <div><h2>{name}<small>{l.length}</small></h2><p className="hx-n">{text}</p></div>
                        <div>
                            <ol>{(all.has(name) ? l : l.slice(0, FEW)).map((k) => <Row key={k.id} m={m} k={k} now />)}</ol>
                            {!all.has(name) && l.length > FEW && <button type="button" className="hx-btn hx-quiet" style={{ marginTop: 14 }} onClick={(e) => {
                                const list = e.currentTarget.previousElementSibling!;
                                setAll((whole = new Set([...all, name])));
                                requestAnimationFrame(() => list.querySelectorAll<HTMLElement>("li > div > a")[FEW]?.focus({ preventScroll: true }));
                            }}>Show the other {l.length - FEW}</button>}
                        </div>
                    </section>
                )) : topics.map(({ i, all }) => {
                    const real = all.filter((k) => k.kind !== "list" && k.once.some((s) => s.priority === "must"));
                    const shown = !phone || topic === i || open.has(i);
                    const name = <><b>{i.toString(16).toUpperCase()}</b>{m.topics[i]}</>;
                    const learned = `${real.filter((k) => mastered(m, k)).length} of ${real.length}`;
                    return (
                        <section key={i} className="hx-stage hx-sks" style={tone(i)}>
                            <div>
                                <h2>{phone && topic !== i ? <button type="button" aria-expanded={shown} aria-controls={`sk-${i}`} onClick={() => fold(i)}>{name}<small>{learned} learned</small><Chevron /></button> : name}</h2>
                                {shown && <p className="hx-n">{done(m, all.flatMap((k) => k.once))} of {all.reduce((n, k) => n + k.once.length, 0)} solved{real.length > 0 && !(phone && topic !== i) && `, ${learned} skills learned`}</p>}
                            </div>
                            <ol id={`sk-${i}`} hidden={!shown}>{shown && all.map((k) => <Row key={k.id} m={m} k={k} />)}</ol>
                        </section>
                    );
                })}
                {now && !ready.length && <div className="hx-empty"><p>Nothing is open here yet. A skill opens with its first must-learn solved, or once the skills before it are learned and the path has reached its level.</p><button type="button" className="hx-btn" onClick={() => go({ topic })}>Show all skills</button></div>}
            </div>
        </div>
    );
}

/** `now`: in the list of what is open, which mixes the topics. */
function Row({ m, k, now = false }: { m: Model; k: Skill; now?: boolean }) {
    const full = k.kind !== "list" && k.once.some((s) => s.priority === "must") && mastered(m, k);
    const first = k.needs.filter((n) => !mastered(m, m.skill.get(n)!));
    return (
        <li className={`hx-skr${full ? " ok" : ""}`} style={now ? tone(k.topic) : undefined}>
            <span className="lv" title={`Starts at level ${k.level}`}>{k.kind === "list" ? "" : `L${k.level}`}</span>
            <div>
                <Link to="/security/skills/$id" params={{ id: k.id }}><strong>{k.name}</strong></Link>
                <span>{k.kind === "list" ? "A collection, in its own order" : `Learn to ${k.goal}`}</span>
                {(now || (first.length > 0 && !full)) && <small>{now && <b>{m.topics[k.topic]}</b>}{first.length > 0 && !full && <>{now ? ", easier after " : "After "}<SkillLinks m={m} ids={first} /></>}</small>}
            </div>
            <Musts m={m} k={k} />
            <small className="ct">{done(m, k.once)}/{k.once.length}</small>
        </li>
    );
}
