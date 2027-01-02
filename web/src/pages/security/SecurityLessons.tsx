// The lessons, by subject, and how many are read.
import { useState } from "react";
import { Link } from "@tanstack/react-router";
import type { SecLessonRow } from "../../api";
import { Bar, Intro, Page, PickLesson, ReadTick, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Txt } from "../../security/html";
import { Chevron } from "../../security/icons";
import { isInteractive, split, subjectOf, tone, tonight, topicOf, type Model } from "../../security/model";
import { useNarrow } from "../../security/narrow";
import { jumpTo } from "./shared";

/** The subjects unfolded on a phone, so Back finds them as they were. */
let kept: ReadonlySet<string> | undefined;

export function SecurityLessons() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Lessons">{m ? <Lessons m={m} /> : <Waiting failed={failed} retry={retry} what="The lessons" shape="lessons" title="Lessons" />}</Page>;
}

function Lessons({ m }: { m: Model }) {
    const by = new Map<string, SecLessonRow[]>();
    const { lesson, due } = tonight(m);
    for (const l of m.lessons) by.set(subjectOf(l), [...(by.get(subjectOf(l)) ?? []), l]);
    const phone = useNarrow(720);
    const [open, setOpen] = useState<ReadonlySet<string>>(() => kept ?? new Set([lesson ? subjectOf(lesson) : [...by.keys()][0]!]));
    const fold = (subject: string) => {
        const next = new Set(open);
        if (!next.delete(subject)) next.add(subject);
        setOpen((kept = next));
    };
    /** The topic's digit, as it is on the map; Setup and Lectures have none. */
    const digit = (subject: string) => {
        const t = topicOf(m.topics, subject);
        return t < 0 ? null : <b style={tone(t)}>{t.toString(16).toUpperCase()}</b>;
    };
    const full = (subject: string) => m.topics[topicOf(m.topics, subject)] ?? subject;
    const read = (l: SecLessonRow[]) => `${l.filter((x) => m.read.has(x.id)).length} of ${l.length} read`;
    return (
        <div className="hx-top">
            <Intro title="Lessons" />
            <div className="hx-way">
                <div className="hx-tkf"><Bar value={m.read.size} of={m.lessons.length} /><span>{m.read.size} of {m.lessons.length} read</span></div>
                {lesson && <PickLesson l={lesson} why={due ? "Read first, for your next challenge" : "Read next"} />}
            </div>
            {!phone && (
                <nav className="hx-topics hx-subs" aria-label="Jump to a subject">
                    {[...by].map(([subject, l], i) => <button key={subject} type="button" className="hx-tp" style={topicOf(m.topics, subject) < 0 ? undefined : tone(topicOf(m.topics, subject))} aria-label={`${full(subject)}, ${l.length} lesson${l.length === 1 ? "" : "s"}`} onClick={() => jumpTo(`ls-${i}`, 10)}>{digit(subject)}{split(full(subject))[0]}<small>{l.length}</small></button>)}
                </nav>
            )}
            <div style={{ marginTop: phone ? 22 : 30 }}>
                {[...by].map(([subject, l], i) => (
                    <section key={subject} id={`ls-${i}`} className={`hx-stage ls${phone ? " hx-sks" : ""}`}>
                        <div>{phone ? <h2><button type="button" aria-expanded={open.has(subject)} aria-controls={`ll-${i}`} onClick={() => fold(subject)}>{digit(subject)}{full(subject)}<small>{read(l)}</small><Chevron /></button></h2> : <><h2>{digit(subject)}{full(subject)}</h2><p>{read(l)}</p></>}</div>
                        <ol className="hx-steps" id={`ll-${i}`} hidden={phone && !open.has(subject)}>
                            {(!phone || open.has(subject)) && l.map((x) => (
                                <li key={x.id} className={`hx-ls${m.read.has(x.id) ? " ok" : ""}`}>
                                    <ReadTick m={m} l={x} />
                                    <Link to="/security/lessons/$id" params={{ id: x.id }}><strong>{x.title}</strong><span><Txt>{x.summary}</Txt></span></Link>
                                    <div className="hx-tags">{isInteractive(x.id) && <span className="hx-pr must">Interactive</span>}<span>{x.minutes} min</span></div>
                                </li>
                            ))}
                        </ol>
                    </section>
                ))}
            </div>
        </div>
    );
}
