// What there is to be good at: every skill by topic, in the order to learn them, with how far you are in each.
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { Page, SkillLinks, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { TickMark } from "../../security/icons";
import { done, isOpen, isStarted, mastered, tone, topicOrder, type Model, type Skill } from "../../security/model";
import { Topics } from "./shared";

export function SecuritySkills() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Skills">{m ? <Skills m={m} /> : <Waiting failed={failed} retry={retry} />}</Page>;
}

function Skills({ m }: { m: Model }) {
    const { topic, now } = useSearch({ strict: false }) as { topic?: number; now?: true };
    const navigate = useNavigate();
    const go = (search: { topic?: number; now?: true }) => void navigate({ to: "/security/skills", search, replace: true, resetScroll: false });
    const open = m.skills.filter((k) => isOpen(m, k));
    const has = (k: Skill) => (topic === undefined || k.topic === topic) && (!now || open.includes(k));
    const topics = topicOrder(m).map((i) => ({ i, all: m.skills.filter((k) => k.topic === i), list: m.skills.filter((k) => k.topic === i && has(k)).sort((a, b) => (now ? Number(isStarted(m, b)) - Number(isStarted(m, a)) : 0)) })).filter((t) => t.list.length);
    return (
        <div className="hx-top">
            <h1 className="hx-h1 sm">Skills</h1>
            <p className="hx-sub">Every challenge again, sorted by what it trains. Each skill starts easy, climbs, and says what to learn before it.</p>
            <Topics m={m} value={topic} onChange={(t) => go({ topic: t, now })} />
            <div className="hx-row" style={{ marginTop: 18 }}>
                <div className="hx-segm" role="group" aria-label="Show">
                    <button type="button" aria-pressed={!now} onClick={() => go({ topic })}>All skills</button>
                    <button type="button" aria-pressed={!!now} onClick={() => go({ topic, now: true })}>Open to you now</button>
                </div>
            </div>
            <p className="hx-skk"><i /> is a must-learn. Solve them all and the skill is learned; the rest is practice. <b>L3</b> is the level a skill starts at.</p>
            <div style={{ marginTop: 26 }}>
                {topics.map(({ i, all, list }) => {
                    const real = all.filter((k) => k.kind !== "list" && k.once.some((s) => s.priority === "must"));
                    return (
                        <section key={i} className="hx-stage hx-sks" style={tone(i)}>
                            <div><h2><b>{i.toString(16).toUpperCase()}</b>{m.topics[i]}</h2><p className="hx-n">{done(m, all.flatMap((k) => k.once))} of {all.reduce((n, k) => n + k.once.length, 0)} solved, {real.filter((k) => mastered(m, k)).length} of {real.length} skills learned</p></div>
                            <ol>{list.map((k) => <Row key={k.id} m={m} k={k} />)}</ol>
                        </section>
                    );
                })}
                {!topics.length && <div className="hx-empty"><p>Nothing is open here yet. Each skill opens once the ones before it are learned and the path has reached its level.</p><button type="button" className="hx-btn" onClick={() => go({ topic })}>Show all skills</button></div>}
            </div>
        </div>
    );
}

function Row({ m, k }: { m: Model; k: Skill }) {
    const must = k.once.filter((s) => s.priority === "must");
    const full = k.kind !== "list" && must.length > 0 && mastered(m, k);
    const first = k.needs.filter((n) => !mastered(m, m.skill.get(n)!));
    return (
        <li className={`hx-skr${full ? " ok" : ""}`}>
            <span className="lv" title={`Starts at level ${k.level}`}>{k.kind === "list" ? "" : `L${k.level}`}</span>
            <div>
                <Link to="/security/skills/$id" params={{ id: k.id }}><strong>{k.name}</strong></Link>
                <span>{k.kind === "list" ? "A collection, in its own order" : `Learn to ${k.goal}`}</span>
                {first.length > 0 && !full && <small>After <SkillLinks m={m} ids={first} /></small>}
            </div>
            <span className="mu" role={k.kind === "list" ? undefined : "img"} aria-label={k.kind === "list" ? undefined : `${done(m, must)} of ${must.length} must-learns done`}>{full ? <em><TickMark />Learned</em> : k.kind !== "list" && must.map((s) => <i key={s.id} className={m.solved.has(s.id) ? "on" : undefined} />)}</span>
            <small className="ct">{done(m, k.once)}/{k.once.length}</small>
        </li>
    );
}
