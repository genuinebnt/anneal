// The lessons, by subject, and how many are read.
import { Link } from "@tanstack/react-router";
import type { SecLessonRow } from "../../api";
import { Bar, Page, PickLesson, ReadTick, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Txt } from "../../security/html";
import { subjectOf, tonight, type Model } from "../../security/model";
import { INTERACTIVE } from "./benches";

export function SecurityLessons() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Lessons">{m ? <Lessons m={m} /> : <Waiting failed={failed} retry={retry} what="The lessons" />}</Page>;
}

function Lessons({ m }: { m: Model }) {
    const by = new Map<string, SecLessonRow[]>();
    const { lesson, due } = tonight(m);
    for (const l of m.lessons) by.set(subjectOf(l), [...(by.get(subjectOf(l)) ?? []), l]);
    return (
        <div className="hx-top">
            <h1 className="hx-h1 sm">Lessons</h1>
            <p className="hx-sub">The ideas behind the challenges, explained here. Lectures and books are extra depth, and you never need them to go on.</p>
            <div className="hx-way">
                <div className="hx-tkf"><Bar value={m.read.size} of={m.lessons.length} /><span>{m.read.size} of {m.lessons.length} read</span></div>
                {lesson && <PickLesson l={lesson} why={due ? "Read first, for your next challenge" : "Read next"} />}
            </div>
            <div style={{ marginTop: 30 }}>
                {[...by].map(([subject, l]) => (
                    <section key={subject} className="hx-stage ls">
                        <div><h2>{subject}</h2><p>{l.filter((x) => m.read.has(x.id)).length} of {l.length} read</p></div>
                        <ol className="hx-steps">
                            {l.map((x) => (
                                <li key={x.id} className={`hx-ls${m.read.has(x.id) ? " ok" : ""}`}>
                                    <ReadTick m={m} l={x} />
                                    <Link to="/security/lessons/$id" params={{ id: x.id }}><strong>{x.title}</strong><span><Txt>{x.summary}</Txt></span></Link>
                                    <div className="hx-tags">{INTERACTIVE.has(x.id) && <span className="hx-pr must">Interactive</span>}<span>{x.minutes} min</span></div>
                                </li>
                            ))}
                        </ol>
                    </section>
                ))}
            </div>
        </div>
    );
}
