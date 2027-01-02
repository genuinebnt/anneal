// The guide's text on the page. It holds a little HTML (the tags `crates/content/src/security.rs` allows): this turns it into React
// elements, keeps only those tags and no attributes but a link's, and makes links to other steps and lessons of `<a ref="…">`.
import { Link } from "@tanstack/react-router";
import { Children, Fragment, createElement, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Chevron, Out } from "./icons";
import { LANG_NAME, explorerLink, highlight, isCpp, isFunction, langOf } from "./code";
import { useSecurity } from "./data";
import type { Model } from "./model";

const KEEP = new Set(["STRONG", "EM", "SUP", "P", "UL", "OL", "LI"]);

/** A link to a step (`id`), a lesson (`#id`) or a track (`#id` of a group), named after it. `before` and `after`: the text around it, which
 *  can have a track's "the" and "track" already. */
function Ref({ to, m, before, after }: { to: string; m: Model | undefined; before: string; after: string }) {
    const id = to.replace(/^#/, "");
    const lesson = to[0] === "#" ? m?.lesson.get(id) : undefined;
    if (lesson) return <Link className="hx-x" to="/security/lessons/$id" params={{ id }}>{lesson.title}</Link>;
    const group = to[0] === "#" ? m?.group.get(id) : undefined;
    if (group) return <Link className="hx-x" to="/security/tracks/$id" params={{ id }}>{/\bthe\s+$/i.test(before) ? "" : "the "}{group.name.toLowerCase().replace(/ track$/, "")}{/^\s+tracks?\b/i.test(after) ? "" : " track"}</Link>;
    return <Link className="hx-x" to="/security/c/$id" params={{ id }}>{m?.step.get(id)?.title ?? id}</Link>;
}

/** Code up to this long stays on one line. */
const SHORT = 24;
/** Longer code may break at a space and after the signs that join its parts, never inside a word or after a hyphen. */
const soft = (t: string): ReactNode =>
    t.split(/(?<=\s)/).map((word, k) => (word.length < SHORT ? <span key={k} className="nb">{word}</span> : word.split(/(?<=[/\\._:](?![/\\._:]))/).map((part, i) => <Fragment key={`${k}.${i}`}>{i > 0 && <wbr />}{part}</Fragment>)));

/** The punctuation a text starts with, which stays with the code before it, and the rest. */
const tail = (t: string) => /^[.,;:!?)\]]+/.exec(t)?.[0] ?? "";
const loose = (t: string) => t.slice(tail(t).length);

const Code = ({ text, after = "", marks }: { text: string; after?: string; marks?: readonly RegExp[] }) => (after ? <span className={text.length < SHORT ? "nb" : undefined}><Code text={text} marks={marks} />{after}</span> : text.length < SHORT ? <code className="hx-ic nb"><Marked text={text} by={marks} /></code> : <code className="hx-ic">{soft(text)}</code>);

function toReact(nodes: NodeListOf<ChildNode> | ChildNode[], m: Model | undefined, heading: () => string): ReactNode[] {
    const list = [...nodes];
    return list.map((n, i) => {
        if (n.nodeType === Node.TEXT_NODE) return list[i - 1]?.nodeName === "CODE" ? loose(n.textContent ?? "") : n.textContent;
        if (!(n instanceof Element)) return null;
        const inner = () => toReact(n.childNodes, m, heading);
        if (n.tagName === "CODE") return <Code key={i} text={n.textContent ?? ""} after={tail(n.nextSibling?.nodeType === Node.TEXT_NODE ? (n.nextSibling.textContent ?? "") : "")} />;
        if (KEEP.has(n.tagName)) return createElement(n.tagName.toLowerCase(), { key: i }, ...inner());
        switch (n.tagName) {
            case "H2":
                return <h2 key={i} id={heading()}>{inner()}</h2>;
            case "PRE":
                return <CodeBox key={i} text={n.textContent ?? ""} />;
            case "TABLE":
                return <Grid key={i} heads={[...n.querySelectorAll("th")].map((h) => h.textContent ?? "")} rows={[...n.querySelectorAll("tbody tr")].map((r) => [...r.children].map((c) => toReact(c.childNodes, m, heading)))} />;
            case "DETAILS":
                return <details key={i} className="hx-hint">{toReact([...n.childNodes].filter((c) => c.nodeName === "SUMMARY"), m, heading)}<div className="hx-hb">{toReact([...n.childNodes].filter((c) => c.nodeName !== "SUMMARY"), m, heading)}</div></details>;
            case "SUMMARY":
                // the same words stand over it when it is open, so "Show the answer" is called "The answer"
                return <summary key={i}>{inner().map((x) => (typeof x === "string" ? x.replace(/^Show (the )?/, (_, the) => (the ? "The " : "")) : x))}<Chevron /></summary>;
            case "A": {
                const ref = n.getAttribute("ref");
                if (ref) return <Ref key={i} to={ref} m={m} before={list[i - 1]?.textContent ?? ""} after={list[i + 1]?.textContent ?? ""} />;
                const href = n.getAttribute("href") ?? "";
                return /^https?:\/\//.test(href) ? <a key={i} className="hx-x" href={href} target="_blank" rel="noopener">{inner()}</a> : <Fragment key={i}>{inner()}</Fragment>;
            }
            default:
                return <Fragment key={i}>{inner()}</Fragment>;
        }
    });
}

/** A table. Where its columns don't fit side by side every row stands by itself: its first cell, and the others under it with their
 *  column's name. The roles keep it a table for a screen reader either way. */
function Grid({ heads, rows }: { heads: string[]; rows: ReactNode[][] }) {
    const box = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const e = box.current!;
        let width = 0;
        const look = () => {
            if (e.clientWidth === width) return;
            width = e.clientWidth;
            e.classList.remove("stk");
            e.classList.toggle("stk", e.scrollWidth > e.clientWidth + 1);
        };
        look();
        const ro = new ResizeObserver(look);
        ro.observe(e);
        // letters that arrive later are wider or narrower
        let mine = true;
        void document.fonts.ready.then(() => mine && ((width = 0), look()));
        return () => ((mine = false), ro.disconnect());
    }, [rows]);
    return (
        <div ref={box} className="tw">
            <table role="table">
                <thead role="rowgroup"><tr role="row">{heads.map((h, i) => <th key={i} role="columnheader">{h}</th>)}</tr></thead>
                <tbody role="rowgroup">{rows.map((r, i) => <tr key={i} role="row">{r.map((c, j) => <td key={j} role="cell">{j > 0 && heads[j] && <b className="th" aria-hidden="true">{heads[j]}</b>}<span>{c}</span></td>)}</tr>)}</tbody>
            </table>
        </div>
    );
}

/** `from`: the number of the first heading, when a page is drawn in two pieces. Headings get the ids `h-0`, `h-1`, and so on. */
export function Rich({ html, from = 0 }: { html: string; from?: number }) {
    const m = useSecurity().model;
    return useMemo(() => {
        let n = from;
        return <>{toReact(new DOMParser().parseFromString(html, "text/html").body.childNodes, m, () => `h-${n++}`)}</>;
    }, [html, from, m]);
}

/** Plain text with `code` marks. `marks`: words to mark in it. */
export function Txt({ children, marks }: { children: string; marks?: readonly RegExp[] }) {
    return <>{Children.toArray(children.split(/`([^`]+)`/g).map((t, i, all) => (i % 2 ? <Code text={t} after={tail(all[i + 1]!)} marks={marks} /> : <Marked text={i ? loose(t) : t} by={marks} />)))}</>;
}

/** A text with the words that were searched for marked. */
export function Marked({ text, by }: { text: string; by?: readonly RegExp[] }) {
    if (!by?.length) return text;
    const found = by.flatMap((re) => [...text.matchAll(re)].filter((m) => m[0]).map((m): [number, number] => [m.index, m.index + m[0].length])).sort((a, b) => a[0] - b[0] || b[1] - a[1]);
    const out: ReactNode[] = [];
    let at = 0;
    for (const [from, to] of found) {
        if (from < at) continue;
        out.push(text.slice(at, from), <mark key={from}>{text.slice(from, to)}</mark>);
        at = to;
    }
    return <>{out}{text.slice(at)}</>;
}

/** Code with its language's colours, line numbers where they help, Copy, and a way to build it when it is a whole function. */
export function CodeBox({ text }: { text: string }) {
    const all = useRef<HTMLDivElement>(null);
    const box = useRef<HTMLPreElement>(null);
    const [more, setMore] = useState(false);
    const [said, setSaid] = useState("");
    const { lang, html, lines } = useMemo(() => {
        const l = langOf(text);
        return { lang: l, html: highlight(text, l), lines: text.replace(/\n$/, "").split("\n").length };
    }, [text]);
    const cpp = lang === "c" && isCpp(text);
    // code that runs past the edge fades there until its end is reached
    const measure = () => box.current && setMore(box.current.scrollWidth - box.current.scrollLeft - box.current.clientWidth > 4);
    useLayoutEffect(() => {
        const look = () => {
            // a line or two stand beside their buttons, unless they only fit under them
            if (lines < 3) {
                all.current!.classList.remove("hd");
                all.current!.classList.toggle("hd", box.current!.scrollWidth > box.current!.clientWidth + 1);
            }
            measure();
        };
        look();
        const ro = new ResizeObserver(look);
        ro.observe(all.current!);
        return () => ro.disconnect();
    }, [text, lines]);
    const copy = () =>
        navigator.clipboard.writeText(text.replace(/\n$/, "")).then(
            () => setSaid("Copied"),
            () => {
                getSelection()?.selectAllChildren(box.current!);
                setSaid("Selected");
            },
        );
    useEffect(() => {
        if (!said) return;
        const t = setTimeout(() => setSaid(""), 1600);
        return () => clearTimeout(t);
    }, [said]);
    return (
        <div ref={all} className={`hx-pre${lines > 2 ? " hd" : ""}${lines > 3 && ["c", "py", "asm"].includes(lang) ? " hx-num" : ""}`}>
            <div className="bar">
                <b>{cpp ? "C++" : LANG_NAME[lang]}</b>
                {lang === "c" && isFunction(text) && (
                    <a href={explorerLink(text, [{ id: cpp ? "g162" : "cg162", options: "-O1" }], cpp ? "c++" : "c")} target="_blank" rel="noopener" aria-label="Open this code in Compiler Explorer">
                        Compile<Out />
                    </a>
                )}
                <button type="button" className="hx-copy" onClick={copy} aria-live="polite">{said || "Copy"}</button>
            </div>
            <pre ref={box} className={more ? "more" : undefined} tabIndex={0} onScroll={measure}>
                <code dangerouslySetInnerHTML={{ __html: html }} />
            </pre>
        </div>
    );
}
