// Every challenge in one list, with a search and filters. They live in the address, so a reload, Back and a bookmark bring the same list.
import { Link, useBlocker, useNavigate, useSearch } from "@tanstack/react-router";
import { Fragment, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import type { SecPriority } from "../../api";
import { toast } from "../../components/toasts";
import { NextContext, Page, StepRow, Waiting } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Chevron, Small } from "../../security/icons";
import { useNarrow } from "../../security/narrow";
import { DIFFICULTY, FROM, PLATFORM, PRIORITY, count, find, free, instead, isIn, meant, nextUp, readFilters, readSearch, skillsFor, tone, within, worth, type Filters, type From, type Model } from "../../security/model";
import { pick } from "../../security/pick";
import { keep as note, kept } from "../../security/reload";
import { TrailContext, useFollow } from "../../security/trail";
import { Topics } from "./shared";

const PAGE = 40;

export function SecurityChallenges() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Challenges">{m ? <List m={m} /> : <Waiting failed={failed} retry={retry} shape="list" title="Challenges" />}</Page>;
}

const address = (f: Filters) => {
    const q = new URLSearchParams(Object.entries(f).map(([k, v]) => [k, String(v)]));
    return `/security/challenges${q.size ? `?${q}` : ""}`;
};
/** How many rows were shown, by address, so Back finds the row it left. */
const shown = new Map<string, number>();

function List({ m }: { m: Model }) {
    const given = useSearch({ strict: false });
    const f = useMemo((): Filters => {
        const { language, ...rest } = readFilters(given);
        const known = language && m.languages.find(([l]) => l.toLowerCase() === language.toLowerCase())?.[0];
        return known ? { ...rest, language: known } : rest;
    }, [given, m.languages]);
    const navigate = useNavigate();
    const box = useRef<HTMLInputElement>(null);
    const [text, setText] = useState(f.q ?? "");
    const [panel, setPanel] = useState(false);
    const phone = useNarrow(720);
    /** Rows just ticked stay put until the filters change. */
    const [keep, setKeep] = useState<ReadonlySet<string>>(new Set());
    const here = address(f);
    const [n, setN] = useState(() => shown.get(here) ?? kept<number>("rows") ?? PAGE);
    useEffect(() => { note("rows", n); }, [n]);

    const set = (change: Partial<Filters>) => {
        const next = Object.fromEntries(Object.entries({ ...f, ...change }).filter(([, v]) => v !== undefined && v !== ""));
        setKeep(new Set());
        setN(PAGE);
        void navigate({ to: "/security/challenges", search: next, replace: true, resetScroll: false });
    };
    // a search from elsewhere (a link, Back) fills the box; what is typed here goes to the address as it is typed
    useEffect(() => {
        if ((f.q ?? "") !== text.trim()) setText(f.q ?? "");
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [f.q]);
    const live = useDeferredValue(f);
    const found = find(m, live, keep);
    const search = readSearch(m, live.q);
    const state = live.state ?? search.state;
    const fits = state ? found.filter((s) => isIn(m, s, state)).length : found.length;
    const list = { to: here, label: `${count(fits)} result${fits === 1 ? "" : "s"}`, within: " in your results", ids: found.map((s) => s.id) };
    const follow = useFollow(list);
    // what a code means is said unless the search was clearly for a name
    const codes = found[0]?.hay[0].includes(search.text) && search.text.length > 2 ? [] : search.codes;

    const ways = found.length && !live.state ? skillsFor(m, live.q ?? "") : [];
    const close = found.length || !live.q ? undefined : meant(m, live.q);
    const guess = close && find(m, { ...f, q: close }).length ? close : undefined;

    const others = found.length || !f.q?.trim() ? undefined : instead(m, f);
    /** The level that was asked for, when another word is what it does not have. */
    const level = others?.words.map(([w]) => /^level (\d)$/.exec(w)?.[1]).find(Boolean);

    const more = () => {
        shown.set(here, n + PAGE);
        setN(n + PAGE);
        requestAnimationFrame(() => document.querySelectorAll<HTMLElement>("#res .hx-st a")[n]?.focus({ preventScroll: true }));
    };
    /** On a phone the filters hang from the search row, over the list. Closing them shows the list from its start. */
    const shut = () => {
        setPanel(false);
        document.querySelector<HTMLElement>(".hx-ft")?.focus({ preventScroll: true });
        const row = document.querySelector(".hx-find")!.getBoundingClientRect().bottom;
        const top = document.getElementById("res")!.getBoundingClientRect().top;
        if (top < row) scrollBy({ top: top - row - 8, behavior: "instant" });
    };
    // the phone's Back shuts them before it leaves the page
    useBlocker({ shouldBlockFn: ({ action }) => (action === "BACK" ? (shut(), true) : false), disabled: !(panel && phone), enableBeforeUnload: false });
    const any = () => {
        const open = found.filter((s) => !m.solved.has(s.id));
        // a difficulty that was asked for is kept to
        const from = !open.length ? found : f.diff ? free(m, open) : within(m, on.length ? open : worth(open));
        if (!open.length) toast("in", "You have solved all of these", "So here is one to do again.");
        const id = pick(from.map((s) => s.id), !open.length ? "solved" : f.diff ? "asked" : "level", on.length ? `${count(found.length)} results: ${on.map(([name]) => name).join(", ")}` : undefined);
        follow(id);
        void navigate({ to: "/security/c/$id", params: { id } });
    };
    const clear = () => {
        setText("");
        setKeep(new Set());
        setN(PAGE);
        void navigate({ to: "/security/challenges", search: {}, replace: true, resetScroll: false });
        box.current?.focus({ preventScroll: true });
    };
    const drop = (change: Partial<Filters>) => {
        set(change);
        requestAnimationFrame(() => (document.querySelector<HTMLElement>(".hx-rm") ?? box.current)?.focus({ preventScroll: true }));
    };
    const on: [string, Partial<Filters>][] = [
        ...[...(f.diff ?? "")].map((d): [string, Partial<Filters>] => [DIFFICULTY[Number(d)]!, { diff: f.diff!.replace(d, "") }]),
        ...(f.priority ? [[PRIORITY[f.priority], { priority: undefined }] as [string, Partial<Filters>]] : []),
        ...(f.platform ? [[PLATFORM[f.platform]!, { platform: undefined }] as [string, Partial<Filters>]] : []),
        ...(f.language ? [[f.language, { language: undefined }] as [string, Partial<Filters>]] : []),
        ...(f.from ? [[FROM[f.from], { from: undefined }] as [string, Partial<Filters>]] : []),
        ...(f.state ? [[STATE[f.state], { state: undefined }] as [string, Partial<Filters>]] : []),
        ...(f.topic !== undefined && m.topics[f.topic] ? [[m.topics[f.topic]!, { topic: undefined }] as [string, Partial<Filters>]] : []),
        ...(f.q?.trim() ? [[`“${f.q.trim()}”`, { q: undefined }] as [string, Partial<Filters>]] : []),
    ];
    /** When nothing is left: what there would be without each of them, the most first. */
    const without = found.length || on.length < 2 ? [] : on.map(([name, change]) => {
        const g = { ...f, ...change };
        return { name, change, n: find(m, g).filter((s) => !g.state || isIn(m, s, g.state)).length };
    }).filter((w) => w.n).sort((a, b) => b.n - a.n);
    const inPanel = on.length - (f.topic !== undefined ? 1 : 0) - (f.q?.trim() ? 1 : 0);
    const order = <Pick name="Order" wide any={f.q?.trim() ? "Best match first" : "As in the guide"} value={f.sort} of={[["easy", "Easiest first"], ["hard", "Hardest first"]]} onChange={(v) => set({ sort: v as Filters["sort"] })} />;
    /** The languages of what the other choices leave. */
    const written = useMemo(() => {
        const n = new Map<string, number>();
        for (const s of find(m, { ...live, language: undefined })) if (s.language) n.set(s.language, (n.get(s.language) ?? 0) + 1);
        return m.languages.flatMap(([l]): [string, string][] => (n.has(l) || l === f.language ? [[l, `${l} (${count(n.get(l) ?? 0)})`]] : [])).sort((a, b) => (n.get(b[0]) ?? 0) - (n.get(a[0]) ?? 0));
    }, [m, live, f.language]);
    const filters = (
        <div className={`hx-fp${panel ? " on" : ""}`} id="filters">
            <div className="hx-lab">
                <span>Difficulty<small>, 1 easy to 5 hard</small></span>
                <div className="hx-segm" role="group" aria-label="Difficulty">
                    {[1, 2, 3, 4, 5].map((d) => {
                        const picked = !!f.diff?.includes(String(d));
                        return <button key={d} type="button" aria-pressed={picked} aria-label={`${d}, ${DIFFICULTY[d]}`} title={DIFFICULTY[d]} onClick={() => set({ diff: picked ? f.diff!.replace(String(d), "") : [...(f.diff ?? ""), d].sort().join("") })}>{d}</button>;
                    })}
                </div>
            </div>
            <Pick name="Priority" any="Any priority" value={f.priority} of={Object.entries(PRIORITY)} onChange={(v) => set({ priority: v as SecPriority })} />
            <Pick name="Platform" any="All platforms" value={f.platform} of={Object.entries(PLATFORM).filter(([k]) => m.steps.some((s) => s.platform === k))} onChange={(v) => set({ platform: v })} />
            <Pick name="Language" wide any="Any language" value={f.language} of={written} onChange={(v) => set({ language: v })} />
            <Pick name="From" any="Anywhere" value={f.from} of={Object.entries(FROM).filter(([k]) => k !== "more" || f.from === "more")} onChange={(v) => set({ from: v as From })} />
            <Pick name="Progress" any="Solved or not" value={f.state} of={Object.entries(STATE)} onChange={(v) => set({ state: v as Filters["state"] })} />
            {phone && order}
            {phone && <button type="button" className="hx-btn wide" onClick={shut}>Show {count(fits)} challenge{fits === 1 ? "" : "s"}</button>}
        </div>
    );
    return (
        <TrailContext value={list}>
            <div className="hx-top">
                <h1 className="hx-h1 sm">Challenges</h1>
                <div className="hx-find" onBlur={(e) => panel && phone && e.relatedTarget && !e.currentTarget.contains(e.relatedTarget) && setPanel(false)} onKeyDown={(e) => e.key === "Escape" && panel && phone && (e.stopPropagation(), shut())}>
                    <input ref={box} type="search" enterKeyHint="search" autoComplete="off" placeholder="Try 63, keygen or level 3" aria-label="Search challenges" value={text} onChange={(e) => (setText(e.target.value), set({ q: e.target.value.trim() || undefined }))} />
                    <button type="button" className="hx-btn hx-quiet hx-ft" aria-expanded={panel} aria-controls="filters" onClick={() => setPanel(!panel)}>Filters<b>{inPanel || ""}</b></button>
                    {phone && filters}
                </div>
                {/* a tap beside the open filters shuts them, and does nothing to the list under them */}
                {phone && panel && <div className="hx-veil" onClick={shut} aria-hidden="true" />}
                {!phone && filters}
                <Topics m={m} value={f.topic} onChange={(topic) => set({ topic })} />
                <div id="res">
                    <div className="hx-row hx-rh">
                        <strong role="status">{count(fits)} challenge{fits === 1 ? "" : "s"}</strong>
                        {on.map(([name, change]) => <button key={name} type="button" className="hx-rm" aria-label={`Remove ${name}`} onClick={() => drop(change)}>{name}<Small /></button>)}
                        {on.length > 0 && <button type="button" className="hx-lk" onClick={clear}>Clear all</button>}
                        {found.length > 1 && <span className="hx-ord">{!phone && order}<button type="button" id="rnd" className="hx-btn hx-quiet" onClick={any}>Pick one for me</button></span>}
                    </div>
                    {search.level && <p className="hx-code1">Level {search.level} is {m.groups.find((g) => g.kind === "level" && g.number === search.level)?.name}. Its challenges come first.</p>}
                    {search.state && !live.state && <p className="hx-code1">Only the ones you have {search.state === "done" ? "solved" : "not solved"}.</p>}
                    {search.language && !live.language && <Spoken m={m} names={search.language} onOnly={(l) => (setText(""), set({ q: undefined, language: l }))} />}
                    {codes.map((c) => (
                        <p key={c} className="hx-code1" style={tone(parseInt(c[0]!, 16))}><b>{c}</b>means {m.topics[parseInt(c[0]!, 16)]}{c[1] && `, ${DIFFICULTY[Number(c[1])]!.toLowerCase()}`}{c === search.text && !live.language && m.languages.filter(([l]) => l.toLowerCase() === c).map(([l, x]) => <Fragment key={l}>. For the language, <button type="button" className="hx-lk" onClick={() => (setText(""), set({ q: undefined, language: l }))}>show only {l}</button> ({count(x)}).</Fragment>)}</p>
                    ))}
                    {ways.length > 0 && <p className="hx-code1">In order, as {ways.length > 1 ? "skills" : "a skill"}: {ways.map((k, i) => <Fragment key={k.id}>{i > 0 && " and "}<Link className="hx-x" to="/security/skills/$id" params={{ id: k.id }}>{k.name}</Link> ({count(k.once.length)} challenges)</Fragment>)}.</p>}
                    {found.length ? (
                        <NextContext value={nextUp(m)?.id}><ol className="hx-steps">{found.slice(0, n).map((s) => <StepRow key={s.id} m={m} s={s} where marks={search.marks} note={state === "note"} onTick={() => state && setKeep(new Set([...keep, s.id]))} />)}</ol></NextContext>
                    ) : (
                        <div className="hx-empty">
                            {guess && <p>Nothing has “{f.q}”. Did you mean <button type="button" className="hx-lk" onClick={() => (setText(guess), set({ q: guess }))}>{guess}</button>? {count(find(m, { ...f, q: guess }).length)} challenge{find(m, { ...f, q: guess }).length === 1 ? "" : "s"}.</p>}
                            {!guess && <p>{f.state === "note" && !m.notes.size ? "You have no notes yet. Every challenge's page has a place for them." : on.length > (f.q?.trim() ? 1 : 0) ? without.length ? "Nothing matches all of that." : "Nothing matches all of that, or all but one of it. Clear some filters, or search for something wider." : others?.words.length ? level && others.words.length === 2 ? `Level ${level} has no challenge with “${others.words.find(([w]) => w !== `level ${level}`)![0]}”.` : "No challenge has all of those words." : search.state && !search.text ? search.state === "done" ? "You have not solved any yet." : "You have solved them all." : "No challenge has those words. Try fewer, or a tool, a topic or a site."}</p>}
                            {without.length > 0 && <div className="hx-row">{without.map((w) => <button key={w.name} type="button" className="hx-btn hx-quiet" onClick={() => drop(w.change)}><span>Without {w.name}<small>{count(w.n)}<span className="vh"> challenge{w.n === 1 ? "" : "s"}</span></small></span></button>)}</div>}
                            {!!others?.words.length && <div className="hx-row">{others.words.map(([w, n]) => <button key={w} type="button" className="hx-btn hx-quiet" onClick={() => (setText(w), set({ q: w }), box.current?.focus({ preventScroll: true }))}><span>Only “{w}”<small>{count(n)}<span className="vh"> challenge{n === 1 ? "" : "s"}</span></small></span></button>)}</div>}
                            {!!others && others.skills.length + others.lessons.length > 0 && (
                                <ul className="hx-read">
                                    {others.skills.map((k) => <li key={k.id}><Link className="hx-x" to="/security/skills/$id" params={{ id: k.id }}>{k.name}</Link> <small>a skill, {k.once.length} challenges</small></li>)}
                                    {others.lessons.map((l) => <li key={l.id}><Link className="hx-x" to="/security/lessons/$id" params={{ id: l.id }}>{l.title}</Link> <small>a lesson</small></li>)}
                                </ul>
                            )}
                        </div>
                    )}
                    {found.length > n && (
                        <>
                            <button type="button" className="hx-btn hx-quiet" style={{ marginTop: 14 }} onClick={more}>{found.length - n > PAGE ? `Show ${PAGE} more` : `Show the last ${found.length - n}`}</button>
                            <span className="hx-dim" style={{ marginLeft: 14, fontSize: 14 }}>{n} of {count(found.length)}</span>
                        </>
                    )}
                </div>
            </div>
        </TrailContext>
    );
}

/** What is said when a language is all that was searched for, with the way to only that one. */
function Spoken({ m, names, onOnly }: { m: Model; names: string[]; onOnly: (l: string) => void }) {
    const of = names.map((l) => [l, m.languages.find(([x]) => x === l)![1]] as const);
    const n = of.reduce((sum, [, x]) => sum + x, 0);
    return (
        <p className="hx-code1">
            {names.length > 1 ? "These are languages" : `${names[0]} is a language`}, and the {n === 1 ? "challenge" : `${count(n)} challenges`} written in {names.length > 1 ? "them" : "it"} come{n === 1 ? "s" : ""} first.{" "}
            {of.length === 1 ? <button type="button" className="hx-lk" onClick={() => onOnly(names[0]!)}>Show only {names[0]}</button> : <>Show only {of.map(([l, x], i) => <Fragment key={l}>{i > 0 && (i < of.length - 1 ? ", " : " or ")}<button type="button" className="hx-lk" onClick={() => onOnly(l)}>{l}</button>{` (${count(x)})`}</Fragment>)}.</>}
        </p>
    );
}

const STATE = { todo: "Not solved", done: "Solved", note: "With your notes" };

function Pick({ name, any, value, of, wide, onChange }: { name: string; wide?: boolean; any: string; value: string | undefined; of: [string, string][]; onChange: (v: string | undefined) => void }) {
    return (
        <label className={wide ? "wide" : undefined}>
            {name}
            <span className="hx-sel">
                <select value={value ?? ""} onChange={(e) => onChange(e.target.value || undefined)}>
                    <option value="">{any}</option>
                    {of.map(([k, v]) => <option key={k} value={k}>{v}</option>)}
                </select>
                <Chevron />
            </span>
        </label>
    );
}
