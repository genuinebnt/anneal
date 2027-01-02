// The small parts the Security pages share: a byte, a tick box, a row, a progress bar, the page itself.
import { Link, useRouter, type LinkProps } from "@tanstack/react-router";
import { Fragment, createContext, useContext, useEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { Header } from "../components/Header";
import { ApiError, type SecLessonRow, type SecPriority } from "../api";
import { useArrival } from "./arrive";
import { useFreshMarks, useProgress } from "./data";
import { Digits } from "./digits";
import { Marked, Txt } from "./html";
import { Book, Left, Pen, Right, TickMark } from "./icons";
import { DIFFICULTY, PRIORITY, after, because, byteOf, done, home, mastered, noteLine, notesOf, platformOf, tone, type Group, type Model, type Skill, type Step } from "./model";
import { canMorph, morph } from "./morph";
import { useReload } from "./reload";
import { cameFrom, useFollow, watchWays } from "./trail";

/** The frame of every page of the section. */
export function Page({ children, title }: { children: ReactNode; title?: string }) {
    useFreshMarks();
    useReload();
    const router = useRouter();
    useEffect(() => {
        watchWays(router);
    }, [router]);
    const main = useRef<HTMLElement>(null);
    const follow = useArrival(main);
    useEffect(() => {
        if (!title) return;
        const before = document.title;
        document.title = `${title} · anneal`;
        return () => void (document.title = before);
    }, [title]);
    return (
        <>
            <Header area="sec" />
            <main className="hx" ref={main} onClickCapture={follow}>{children}</main>
        </>
    );
}

/** What a page shows until its data is there, or that it could not be loaded. `failed` is why, or nothing. */
export function Waiting({ failed, retry, what = "The challenge list", shape, title }: { failed: unknown; retry: () => void; what?: string; shape?: "map" | "step" | "body" | "lesson" | keyof typeof GHOSTS; title?: keyof typeof ABOUT | "Challenges" }) {
    // a load is tried a few times before it counts as failed, which takes a while
    const [slow, setSlow] = useState(false);
    /** "Try again" was pressed while it was still loading. */
    const [again, setAgain] = useState(false);
    useEffect(() => {
        setSlow(false);
        setAgain(false);
        const t = setTimeout(() => setSlow(true), 3000);
        return () => clearTimeout(t);
    }, [failed]);
    useEffect(() => {
        if (!again) return;
        const t = setTimeout(() => setAgain(false), 3000);
        return () => clearTimeout(t);
    }, [again]);
    const name = title && (title === "Challenges" ? <h1 className="hx-h1 sm">Challenges</h1> : <Intro title={title} />);
    if (failed) {
        const sorry = (
            <div className="hx-empty" role="alert">
                <p>{failed instanceof ApiError ? `Anneal had a problem, so ${what[0]!.toLowerCase()}${what.slice(1)} did not load. Try again in a moment.` : `${what} did not load. Check the connection, then try again.`}</p>
                <button type="button" className="hx-btn" onClick={retry}>Try again</button>
            </div>
        );
        return shape === "map" ? <div className="hx-top"><MapName />{sorry}</div> : title ? <div className="hx-top">{name}{sorry}</div> : sorry;
    }
    const late = slow && <div className="hx-slow"><p>{again ? "Trying again." : "This takes longer than usual."}</p><button type="button" className="hx-btn hx-quiet" onClick={() => (setAgain(true), retry())}>Try again</button></div>;
    const body = (
        <>
            <Sk h={46} w="220px" />
            {[92, 78, 86, 60].map((w) => <Sk key={w} h={16} w={`${w}%`} />)}
            <Sk h={210} />
        </>
    );
    // the rest of a challenge whose name is already on the page
    if (shape === "body") return <div className="hx-skb" role="status" aria-label="Loading">{body}{late}</div>;
    // the map's own frame, with its words where they are known, so nothing moves when the challenges come
    if (shape === "map")
        return (
            <div className="hx-top" role="status" aria-label="Loading">
                <div className="hx-hero">
                    <MapName />
                    <div className="hx-picks">{["nx1", "", ""].map((c, i) => <div key={i} className={`hx-pn hx-pick ${c}`}><Sk h={42} w="42px" /><span><Sk h={13} w="45%" top={8} /><Sk h={16} w="80%" top={8} /><Sk h={11} w="0" /></span></div>)}</div>
                </div>
                <div className="hx-topics">{[92, 118, 104, 128, 112, 96, 122, 108, 100, 116, 110, 98].map((w, i) => <Sk key={i} h={36} w={`${w}px`} />)}</div>
                <div className="hx-map">
                    <div className="hx-dump">
                        <div className="hx-seg top hx-skt"><Sk h={24} w="min(330px,55%)" /><Sk h={40} w="132px" /></div>
                        <div className="hx-seg"><Sk h={27} w="230px" /></div>
                        <div className="hx-ln hx-cols"><i /><div /><span /></div>
                        {Array.from({ length: 8 }, (_, i) => <div key={i} className="hx-ln hx-skl"><i><Sk h={12} w="66px" /></i><div>{Array.from({ length: 32 }, (_, j) => <Sk key={j} />)}</div><Sk h={14} w="150px" /></div>)}
                    </div>
                    <div className="hx-pn hx-insp"><Sk h={350} /></div>
                </div>
                {late}
            </div>
        );
    return (
        <div className="hx-top" role="status" aria-label="Loading">
            {shape === "step" || shape === "lesson" ? (
                <div className="hx-skc">
                    <div>
                        {shape === "step" ? <><div className="hd"><Sk h={74} /><Sk h={34} w="82%" /><Sk h={18} w="64%" /></div>{body}</> : <><Sk h={34} w="70%" />{[94, 88, 60].map((w) => <Sk key={w} h={16} w={`${w}%`} />)}<Sk h={26} w="40%" top={16} />{[90, 96, 72].map((w) => <Sk key={w} h={16} w={`${w}%`} />)}<Sk h={190} /></>}
                    </div>
                    <div>{[1, 2, 3, 4, 5, 6].map((i) => <Sk key={i} h={18} />)}<Sk h={130} /></div>
                </div>
            ) : title ? (
                <>
                    {name}
                    {GHOSTS[shape as keyof typeof GHOSTS]}
                </>
            ) : (
                <>
                    <Sk h={38} w="min(520px,80%)" />
                    <Sk h={18} w="min(400px,60%)" top={16} />
                    {Array.from({ length: 7 }, (_, i) => <Sk key={i} h={54} top={i ? 10 : 30} />)}
                </>
            )}
            {late}
        </div>
    );
}

/** What the map is called and how it reads, which is known before its challenges are. */
export const MapName = () => (
    <div>
        <h1 className="hx-h1 sm">Take software apart, byte by byte</h1>
        <p className="hx-sub">Every byte is one challenge. The first digit is its topic and the second is how hard it is. Solve one and it lights up.</p>
    </div>
);

/** What the pages of the section are for, known before the challenges are there. */
const ABOUT = {
    "The path": "Eight levels drawn the way a disassembler draws a program. Most hard jumps have a check before them: pass it and go on, or go back to the steps to redo.",
    Skills: "Every challenge again, sorted by what it trains. Each skill starts easy, climbs, and says what to learn before it.",
    Tracks: "Pick the job you want to be good at. All tracks share the same challenges, each with its own mix, and one you solve is ticked in every track that holds it.",
    Lessons: "The ideas behind the challenges, explained here. Lectures and books are extra depth, and you never need them to go on.",
};
export const Intro = ({ title }: { title: keyof typeof ABOUT }) => (
    <>
        <h1 className="hx-h1 sm">{title}</h1>
        <p className="hx-sub">{ABOUT[title]}</p>
    </>
);

const Sk = ({ h, w, top }: { h?: number; w?: string; top?: number }) => <div className="hx-sk" style={{ height: h, width: w, marginTop: top }} />;

/** The rough shape of each page's own content: words as bars, in the frames they will stand in. */
const some = (n: number, of: (i: number) => ReactNode) => Array.from({ length: n }, (_, i) => <Fragment key={i}>{of(i)}</Fragment>);
const row = (i: number) => <div className="hx-gr"><Sk h={20} w="20px" /><Sk h={20} w="26px" /><div><Sk h={14} w={`${[24, 31, 19, 27][i % 4]}%`} /><Sk h={12} w={`${[62, 48, 70, 55][i % 4]}%`} top={8} /></div></div>;
const chips = <div className="hx-topics">{some(12, (i) => <Sk h={36} w={`${[118, 78, 104, 112, 122, 88][i % 6]}px`} />)}</div>;
const stages = (n: number) => some(2, () => <div className="hx-stage"><div><Sk h={20} w="60%" /><Sk h={13} w="40%" top={12} /></div><div>{some(n, row)}</div></div>);
const GHOSTS = {
    path: <div className="hx-two"><div className="hx-flow">{some(6, () => <div className="hx-pn hx-gc"><Sk h={34} w="28px" /><div><Sk h={18} w="34%" /><Sk h={13} w="86%" top={14} /><Sk h={13} w="52%" top={8} /></div></div>)}</div><div className="hx-rail"><div>{some(7, () => <Sk h={14} top={16} />)}</div></div></div>,
    skills: <>{chips}<div style={{ marginTop: 112 }}>{stages(6)}</div></>,
    tracks: <div className="hx-trk hx-rt-grid">{some(6, () => <div className="hx-pn hx-gt"><Sk h={20} w="36%" /><Sk h={13} w="88%" top={16} /><Sk h={13} w="64%" top={8} /><Sk h={54} top={20} /><Sk h={8} top={24} /></div>)}</div>,
    list: <><div className="hx-find"><div className="hx-sk" style={{ flex: 1, height: 46 }} /></div><div className="hx-fp">{some(5, () => <Sk h={46} w="150px" top={22} />)}</div>{chips}<div style={{ marginTop: 40 }}>{some(9, row)}</div></>,
    lessons: <div style={{ marginTop: 110 }}>{stages(5)}</div>,
};

export const byteClass = (s: Step, solved: boolean) => `hx-b${solved ? " done" : ""}${s.priority === "optional" ? " opt" : ""}`;

/** A byte that only shows something. */
export function Byte({ m, s, big, next }: { m: Model; s: Step; big?: boolean; next?: boolean }) {
    const solved = m.solved.has(s.id);
    return (
        <i className={`${byteClass(s, solved && !big)}${next ? " next" : ""}`} style={tone(s.topic)} title={`${m.topics[s.topic]}, ${DIFFICULTY[s.difficulty]!.toLowerCase()}${solved ? ", solved" : ""}${next ? ", up next" : ""}`}>
            <Digits code={byteOf(s)} lit={solved} />
        </i>
    );
}

/** The link to a challenge: it remembers the list it was opened from and turns the pressed byte into the next page's opcode. */
export function StepLink({ id, children, within = "li", ...rest }: { id: string; children: ReactNode; within?: string; className?: string; style?: CSSProperties; "aria-label"?: string; "data-next"?: boolean }) {
    const follow = useFollow();
    const press = (e: MouseEvent<HTMLAnchorElement>) => {
        if (e.metaKey || e.ctrlKey || e.shiftKey) return;
        follow(id);
        morph(e.currentTarget.closest(within));
    };
    return <Link {...rest} to="/security/c/$id" params={{ id }} viewTransition={canMorph()} onClick={press}>{children}</Link>;
}

/** The tick box that marks a challenge solved without opening it. */
export function Tick({ m, s, onTick }: { m: Model; s: Step; onTick?: () => void }) {
    const p = useProgress();
    const on = m.solved.has(s.id);
    return (
        <button type="button" className="hx-ck" aria-pressed={on} aria-label={`Solved: ${s.title}`} onClick={() => (onTick?.(), p.solve(s, !on))}>
            <TickMark />
        </button>
    );
}

export const PriorityTag = ({ p }: { p: SecPriority }) => <span className={`hx-pr ${p}`}>{PRIORITY[p]}</span>;

/** The challenge a page recommends at its head: its row has the folded corner it has on the map. */
export const NextContext = createContext<string | undefined>(undefined);

/** A challenge in a list. `where` also says what it belongs to; `text` replaces the sentence under the title, and an empty one drops it.
 *  `marks`: the words of a search, which are marked, and when the row does not show one, what has it is said.
 *  `note`: your own note is shown although nothing in it was searched for.
 *  `tag` stands instead of its priority, null for none, `place` instead of what it belongs to.
 *  `hit`: a jump landed here, so it stands out for a moment. `bare`: every row here runs on the same system, which is said once above. */
export function StepRow({ m, s, where, text, marks, hit, bare = false, note = false, tag, place, onTick }: { m: Model; s: Step; where?: boolean; text?: string; marks?: readonly RegExp[]; hit?: boolean; bare?: boolean; note?: boolean; tag?: { cls: string; text: string } | null; place?: string; onTick?: () => void }) {
    const solved = m.solved.has(s.id);
    const next = useContext(NextContext) === s.id && !solved;
    const notes = [...(s.own ? [solved ? "Stand-in done" : "Stand-in for now"] : []), ...notesOf(m, s)];
    // a rough step only says its skill, unless the search was answered by its own sentence
    const answers = marks?.some((re) => s.title.search(re) < 0 && s.new.search(re) >= 0);
    const about = text ?? (s.estimated && where && !answers ? `${s.subtopic} task` : s.new);
    const row = `${s.title} ${about} ${home(s)} ${platformOf(s)} ${PRIORITY[s.priority]}`;
    const why = marks?.length ? because(m, s, marks, row) : [];
    const own = m.notes.get(s.id);
    const line = own && (note || marks?.length) ? noteLine(own, marks ?? [], row, note) : undefined;
    // only a name: on a phone its priority then stands beside it
    const slim = bare && text === "" && !notes.length;
    return (
        <li className={`hx-st${solved ? " ok" : ""}${hit ? " hit" : ""}${slim ? " slim" : ""}`} data-row={s.id}>
            <Tick m={m} s={s} onTick={onTick} />
            <Byte m={m} s={s} next={next} />
            <StepLink id={s.id}>
                <strong><Marked text={s.title} by={marks} />{next && <span className="vh">, up next</span>}{notes.map((n) => <Fragment key={n}>{"\u2002"}<em className="hx-own">{n}</em></Fragment>)}{own && <span className="hx-nm" title="You wrote a note">{"\u2002"}<Pen /><span className="vh">, with your note</span></span>}</strong>
                {text !== "" && <span><Txt marks={marks}>{about}</Txt>{why.map((w) => <small key={w}> <Marked text={w} by={marks} />.</small>)}</span>}
                {line && <span className="hx-nl"><b>Your note:</b> <Marked text={line} by={marks} /></span>}
            </StepLink>
            <div className="hx-tags">
                {(where || place !== undefined) && <span className="tw">{place ?? home(s)}</span>}
                {!bare && <span className="tp">{platformOf(s)}</span>}
                {tag ? <span className={`hx-pr ${tag.cls}`}>{tag.text}</span> : tag === undefined && <PriorityTag p={s.priority} />}
            </div>
        </li>
    );
}

/** A card that says what to open next, and why. */
export const PickStep = ({ s, why, cls = "" }: { s: Step; why: string; cls?: string }) => (
    <StepLink id={s.id} within=".hx-pick" className={`hx-pn hx-pick${cls}`} style={tone(s.topic)}>
        <i className="hx-b" style={tone(s.topic)}>{byteOf(s)}</i><span><small>{why}</small><strong>{s.title}</strong></span><Right />
    </StepLink>
);
export const PickLesson = ({ l, why }: { l: SecLessonRow; why: string }) => (
    <Link to="/security/lessons/$id" params={{ id: l.id }} className="hx-pn hx-pick" style={{ "--t": "var(--sc)" } as CSSProperties}>
        <i className="hx-b" style={{ "--t": "var(--sc)" } as CSSProperties}><Book /></i><span><small>{why}</small><strong>{l.title}</strong></span><Right />
    </Link>
);

/** A challenge beside something else: its byte and its name. */
export const MiniRow = ({ m, s }: { m: Model; s: Step }) => (
    <li className="hx-st mn">
        <Byte m={m} s={s} />
        <StepLink id={s.id}><strong>{s.title}</strong></StepLink>
    </li>
);

export function ReadTick({ m, l }: { m: Model; l: SecLessonRow }) {
    const p = useProgress();
    const on = m.read.has(l.id);
    return (
        <button type="button" className="hx-ck" aria-pressed={on} aria-label={`Read: ${l.title}`} onClick={() => p.read(l.id, !on)}>
            <TickMark />
        </button>
    );
}

export const Bar = ({ value, of, color = "var(--grn)" }: { value: number; of: number; color?: string }) => (
    <span className="hx-bar" style={{ "--c": color } as CSSProperties}><i style={{ transform: `scaleX(${of ? value / of : 0})` }} /></span>
);

/** A group's count and bar. */
export const Progress = ({ m, steps, more = "" }: { m: Model; steps: Step[]; more?: string }) => (
    <div className="hx-tkf">
        <Bar value={done(m, steps)} of={steps.length} />
        <span>{done(m, steps)} of {steps.length}{more}</span>
    </div>
);

/** A skill's must-learns as squares, or that it is learned. */
export function Musts({ m, k }: { m: Model; k: Skill }) {
    const must = k.kind === "list" ? [] : k.once.filter((s) => s.priority === "must");
    const full = must.length > 0 && mastered(m, k);
    return <span className="mu" role={must.length ? "img" : undefined} aria-label={must.length ? `${done(m, must)} of ${must.length} must-learns done` : undefined}>{full ? <em><TickMark />Learned</em> : must.map((s) => <i key={s.id} className={m.solved.has(s.id) ? "on" : undefined} />)}</span>;
}

/** What to do with a challenge. On its own page: mark it, and go on to the next once it is solved. Anywhere else (`open`) opening it
 *  always comes first, solved or not. `quiet`: there is something to do before marking it, so the button is an outline. */
export function Actions({ m, s, ids, open = false, small = false, quiet = false }: { m: Model; s: Step; ids?: readonly string[]; open?: boolean; small?: boolean; quiet?: boolean }) {
    const p = useProgress();
    const on = m.solved.has(s.id);
    const next = after(m, s, ids);
    const go = on && next && next.step !== s ? next : null;
    const say = s.own ? (small ? ["Mark done", "Mark not done"] : ["Mark stand-in done", "Mark stand-in not done"]) : ["Mark solved", "Mark unsolved"];
    return (
        <>
            {open ? (
                <StepLink id={s.id} within=".hx-insp,.hx-sheet" className={`hx-btn${go && !small ? " hx-quiet" : ""}`} aria-label={small ? `Open challenge: ${s.title}` : undefined}><span>{small ? "Open" : "Open challenge"}</span></StepLink>
            ) : null}
            <button type="button" className={`hx-btn${on || open || quiet ? " hx-quiet" : ""}`} onClick={() => p.solve(s, !on)}><span>{say[Number(on)]}</span></button>
            {/* after the button, which stays where it was pressed */}
            {!open && go && <StepLink id={go.step.id} className="hx-btn hx-onto" data-next><span><small>{go.label}:</small> {go.step.title}</span></StepLink>}
            {open && !small && go && <StepLink id={go.step.id} within=".hx-insp" className="hx-btn hx-onto"><span><small>{go.label}:</small> {go.step.title}</span></StepLink>}
        </>
    );
}

interface Turn {
    title: string;
    link: (children: ReactNode, cls?: string) => ReactNode;
}
/** Previous and Next at the end of a page. */
export function Pager({ prev, next, within = "" }: { prev?: Turn; next?: Turn; within?: string }) {
    return (
        <nav className="hx-pager" aria-label="Previous and next">
            {prev ? prev.link(<><Left /><span><small>Previous{within}</small><strong>{prev.title}</strong></span></>) : <span />}
            {next?.link(<><span><small>Next{within}</small><strong>{next.title}</strong></span><Right /></>, "n")}
        </nav>
    );
}
export const stepTurn = (s: Step | undefined): Turn | undefined => s && { title: s.title, link: (c, cls) => <StepLink id={s.id} className={cls}>{c}</StepLink> };

/** Back to where a page belongs. */
export function Back({ children, bare = false, ...to }: { children: ReactNode; bare?: boolean } & Pick<LinkProps, "to" | "params" | "search" | "hash">) {
    const router = useRouter();
    /** The list without what it only shows differently. */
    const list = (href: string | undefined) => {
        if (!href) return;
        const u = new URL(href, location.origin);
        u.searchParams.delete("now");
        return u.pathname + u.search;
    };
    const go = (e: MouseEvent) => {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
        // opened from that list: one page back it stands as it was left
        if (list(cameFrom(history.state ?? {})) !== list(router.buildLocation(to).href)) return;
        e.preventDefault();
        router.history.back();
    };
    return <Link className="hx-back" activeOptions={{ exact: true }} {...to} onClick={go}>{!bare && <Left />}{children}</Link>;
}

/** A skill's name, which leads to its exercises. */
export const SkillLink = ({ m, id }: { m: Model; id: string }) => <Link className="hx-x" to="/security/skills/$id" params={{ id }}>{m.skill.get(id)?.name}</Link>;
/** The same by commas. */
export const SkillLinks = ({ m, ids }: { m: Model; ids: readonly string[] }) => <>{ids.map((id, i) => <Fragment key={id}>{i > 0 && ", "}<SkillLink m={m} id={id} /></Fragment>)}</>;

/** Where a group lives: a level on the path, anything else on its own page. */
export const groupLink = (g: Group) => (g.kind === "level" ? ({ to: "/security/path", search: { level: g.number ?? undefined } } as const) : ({ to: "/security/tracks/$id", params: { id: g.id } } as const));
