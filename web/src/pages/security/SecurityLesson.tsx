// One lesson: its text, the parts to run yourself, and the challenges that use it.
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";
import { ApiError, type SecLesson } from "../../api";
import { Back, MiniRow, Page, Pager, StepLink, Waiting } from "../../security/bits";
import { lessonKey, restart, useLesson, useProgress, useSecurity } from "../../security/data";
import { Rich, Txt } from "../../security/html";
import { Chevron } from "../../security/icons";
import type { Model } from "../../security/model";
import { TrailContext } from "../../security/trail";
import { lessonBench } from "./benches";
import { jumpTo, useSpy } from "./shared";

export function SecurityLesson({ id }: { id: string }) {
    const { model: m, failed, retry } = useSecurity();
    const q = useLesson(id);
    const qc = useQueryClient();
    const title = m?.lesson.get(id)?.title;
    const none = (m && !title) || (q.error instanceof ApiError && q.error.status === 404);
    return (
        <Page title={none ? "No such lesson" : title}>
            {none ? (
                <div className="hx-empty"><h1>There is no lesson called {id}</h1><Link className="hx-btn" to="/security/lessons">See all lessons</Link></div>
            ) : m && q.data ? <Lesson key={id} m={m} l={q.data} /> : <Waiting failed={failed || q.error} retry={() => (retry(), restart(qc, lessonKey(id)))} what="The lesson" shape="lesson" />}
        </Page>
    );
}

const plain = (html: string) => new DOMParser().parseFromString(html, "text/html").body.textContent ?? "";
const headings = (html: string) => [...html.matchAll(/<h2>(.*?)<\/h2>/g)].map((x) => plain(x[1]!));

function Lesson({ m, l }: { m: Model; l: SecLesson }) {
    const p = useProgress();
    const read = m.read.has(l.id);
    const at = m.lessons.findIndex((x) => x.id === l.id);
    const { part } = useSearch({ strict: false }) as { part?: number };
    const navigate = useNavigate();
    const [menu, setMenu] = useState(false);
    // the bench stands in the middle of the text, as one more entry of the contents
    const { parts, toc, bench } = useMemo(() => {
        const b = lessonBench(l.id);
        const cut = !b ? -1 : b.before === "last h2" ? l.html.lastIndexOf("<h2>") : l.html.indexOf(b.before);
        const parts = cut > 0 ? [l.html.slice(0, cut), l.html.slice(cut)] : [l.html];
        const first = headings(parts[0]!).map((title, i) => ({ title, id: `h-${i}` }));
        const rest = parts[1] === undefined ? [] : headings(parts[1]).map((title, i) => ({ title, id: `h-${first.length + i}` }));
        return { parts, bench: cut > 0 ? b : null, toc: cut > 0 && b ? [...first, { title: b.title, id: "bench" }, ...rest] : first };
    }, [l]);
    const [spot, hold] = useSpy(() => toc.flatMap((t) => document.getElementById(t.id) ?? []), 0.4, [toc]);
    const go = (i: number) => {
        setMenu(false);
        hold(i);
        requestAnimationFrame(() => jumpTo(toc[i]!.id, 20));
    };
    // opened at a part from the search; the address then stays the lesson's own
    useEffect(() => {
        if (part === undefined) return;
        requestAnimationFrame(() => jumpTo(`h-${part}`, 20));
        void navigate({ to: "/security/lessons/$id", params: { id: l.id }, search: {}, replace: true, resetScroll: false });
    }, [part]);
    const contents = (
        <ol className="hx-toc">{toc.map((t, i) => <li key={t.id}><button type="button" className={spot === i ? "on" : undefined} aria-current={spot === i ? "true" : undefined} onClick={() => go(i)}>{t.title}</button></li>)}</ol>
    );
    const uses = l.next.flatMap((id) => m.step.get(id) ?? []);
    const before = m.lessons[at - 1];
    const after = m.lessons[at + 1];
    /** What was read is used at once. */
    const tryIt = uses.find((s) => !m.solved.has(s.id));
    return (
        <TrailContext value={{ to: `/security/lessons/${l.id}`, label: l.title, within: " in this list", ids: uses.map((s) => s.id) }}>
            <div className="hx-pg one">
                <article>
                    <Back to="/security/lessons">All lessons</Back>
                    <h1 className="hx-h1 sm">{l.title}</h1>
                    <p className="hx-sub" style={{ marginBottom: 26 }}><Txt>{l.summary}</Txt></p>
                    {toc.length > 1 && (
                        <details className="hx-hint hx-otp" open={menu} onToggle={(e) => setMenu(e.currentTarget.open)}><summary>On this page<Chevron /></summary>{contents}</details>
                    )}
                    <div className="hx-body">
                        <Rich html={parts[0]!} />
                        {bench && <div id="bench">{bench.node}</div>}
                        {parts[1] !== undefined && <Rich html={parts[1]} from={headings(parts[0]!).length} />}
                    </div>
                    <div className="hx-row" style={{ marginTop: 34 }}>
                        <button type="button" className={`hx-btn${read ? " hx-quiet" : ""}`} onClick={() => p.read(l.id, !read)}>{read ? "Mark unread" : "Mark as read"}</button>
                        {read && (tryIt ? <StepLink id={tryIt.id} className="hx-btn"><span>Try it: {tryIt.title}</span></StepLink> : after && <Link className="hx-btn" to="/security/lessons/$id" params={{ id: after.id }}>Next lesson: {after.title}</Link>)}
                    </div>
                </article>
                <aside className="hx-info">
                    {toc.length > 1 && <nav aria-label="On this page"><h2>On this page</h2>{contents}</nav>}
                    <section><h2>Use it in</h2><ol className="hx-steps">{uses.map((s) => <MiniRow key={s.id} m={m} s={s} />)}</ol></section>
                </aside>
                <Pager
                    prev={before && { title: before.title, link: (c, cls) => <Link className={cls} to="/security/lessons/$id" params={{ id: before.id }}>{c}</Link> }}
                    next={after && { title: after.title, link: (c, cls) => <Link className={cls} to="/security/lessons/$id" params={{ id: after.id }}>{c}</Link> }}
                />
            </div>
        </TrailContext>
    );
}
