// A list of numbered code lines that can be read with the arrow keys and follows the lit line of C: the source and both listings of
// the compiler bench.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { calm } from "../morph";
import { scrollPage, sight } from "../sight";

export interface Row {
    id: string;
    /** The line of C it stands for, 0 for none. */
    line: number;
    /** What the gutter shows. */
    mark: ReactNode;
    html: string;
    /** Whether the line can be chosen, and whether its colour may show. */
    live: boolean;
    tinted: boolean;
    /** Which line of C it is from is still to be guessed: the arrows pass over it, and Enter takes the guess. */
    asks?: boolean;
    extra?: string;
}

/** Everything about the line being followed: `lit` is pointed at or chosen, `from` is the list that did it, which then stays put. */
export interface Follow {
    lit: number;
    pinned: number;
    from: string;
    /** How far the page is about to scroll for it. */
    shift: RefObject<number>;
}

/** How tall a line is drawn: taller where a finger picks it. */
const rowOf = (b: HTMLElement) => parseFloat(getComputedStyle(b).lineHeight) || 21;
/** Where the page starts to show a build's listing: under the header, or under the message and the build's name that stay in sight over it. */
function topOf(b: HTMLElement, shift: number): number {
    const over = b.closest(".cpane") && !b.closest("[data-beside]") ? [...b.closest(".cmp")!.querySelectorAll<HTMLElement>(".hx-cdw,.hx-cd")] : [];
    const name = b.closest(".cpane")?.querySelector<HTMLElement>(".cnm");
    if (name?.offsetHeight) over.push(name);
    return Math.max(sight()[0], ...over.map((e) => {
        const r = e.getBoundingClientRect();
        const css = getComputedStyle(e);
        return (css.position === "sticky" ? Math.max(r.top - shift, parseFloat(css.top)) : r.top - shift) + r.height;
    }));
}
/** The part of a list that can be seen once the page has scrolled by `shift`, counted from its top edge. */
function seenOf(b: HTMLElement, shift = 0): [number, number] {
    const top = topOf(b, shift);
    const bottom = sight()[1];
    const y = b.getBoundingClientRect().top - shift;
    return [Math.min(Math.max(0, top - y), b.clientHeight), Math.max(0, Math.min(b.clientHeight, bottom - y))];
}

/** How far the page has to scroll so a list can show the first rows of a line; 0 when it can already. */
export function missing(b: HTMLElement, line: number): number {
    const t = [...b.querySelectorAll<HTMLElement>(`:scope>[data-c="${line}"]`)].map((e) => e.offsetTop);
    if (!t.length) return 0;
    const row = rowOf(b);
    const end = Math.min(t[0]! + 5 * row, t.at(-1)! + row);
    const lowest = end - (b.scrollHeight - b.clientHeight);
    return Math.max(0, Math.max(lowest, Math.min(end, 6 * row)) + 12 - (sight()[1] - b.getBoundingClientRect().top));
}

/** How far the page can scroll with the first instruction of a line still under what stays in sight over the list. */
export function spare(b: HTMLElement, line: number): number {
    const e = b.querySelector<HTMLElement>(`:scope>[data-c="${line}"]`);
    return e ? Math.max(0, b.getBoundingClientRect().top + e.offsetTop - topOf(b, innerHeight) - rowOf(b)) : Infinity;
}

/** How far the page has to scroll so a list shows this many of the rows it starts with; 0 when it does already. */
export const below = (b: HTMLElement, rows: number) => Math.max(0, Math.min(rows * rowOf(b) + 8, b.clientHeight) + 12 - (sight()[1] - b.getBoundingClientRect().top));

export function Lines({ name, label, rows, hue, follow, marks = false, onPin, onHover, under }: {
    name: string;
    label: string;
    rows: readonly Row[];
    hue: (line: number) => CSSProperties | undefined;
    follow: Follow;
    /** The rows carry the marks of a comparison. */
    marks?: boolean;
    /** `keep`: the line stays chosen when it already is. */
    onPin: (line: number, keep: boolean, id: string) => void;
    onHover: (line: number) => void;
    /** What opens under the chosen line. */
    under?: ReactNode;
}) {
    const box = useRef<HTMLDivElement>(null);
    const [cursor, setCursor] = useState<string | null>(null);
    const [edge, setEdge] = useState({ right: false, below: false, up: 0, down: 0 });
    const { lit, pinned, from, shift } = follow;
    const hot = (r: Row) => lit > 0 && r.line === lit && (r.tinted || name === "source");
    const tops = () => [...(box.current?.querySelectorAll<HTMLElement>(":scope>.hot") ?? [])].map((e) => e.offsetTop);

    const measure = () => {
        const b = box.current;
        if (!b) return;
        const [start, end] = seenOf(b);
        const t = name !== "source" && end - start > 40 ? tops() : [];
        b.parentElement!.style.setProperty("--lift", `${b.clientHeight - end}px`);
        b.parentElement!.style.setProperty("--drop", `${start}px`);
        const next = {
            right: b.scrollWidth - b.scrollLeft - b.clientWidth > 4,
            below: b.scrollHeight - b.scrollTop - b.clientHeight > 12,
            up: t.filter((y) => y < b.scrollTop + start - 4).length,
            down: t.filter((y) => y + rowOf(b) > b.scrollTop + end + 4).length,
        };
        setEdge((e) => (Object.entries(next).every(([k, v]) => e[k as keyof typeof e] === v) ? e : next));
    };
    useLayoutEffect(measure);
    useEffect(() => {
        const ro = new ResizeObserver(measure);
        ro.observe(box.current!);
        let frame = 0;
        const soon = () => (frame ||= requestAnimationFrame(() => ((frame = 0), measure())));
        if (name !== "source") addEventListener("scroll", soon, { passive: true });
        return () => {
            ro.disconnect();
            cancelAnimationFrame(frame);
            removeEventListener("scroll", soon);
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    // bring the lit line's rows into view: the whole group if it fits, else the spot that shows most of it
    useEffect(() => {
        const b = box.current!;
        const t = tops();
        if (!lit || from === name || !t.length || b.scrollHeight <= b.clientHeight + 2) return;
        // what lies below the window, or under the header, is not in view either
        const [lo, hi] = seenOf(b, shift.current);
        const h = hi - lo;
        const seen = (y: number) => t.filter((x) => x >= y + lo && x + rowOf(b) <= y + hi - 12).length;
        const first = t[0]!;
        const end = t.at(-1)! + rowOf(b);
        const at = (y: number) => Math.max(0, Math.min(y - lo, b.scrollHeight - b.clientHeight));
        const top = at(end - first < h - 50 ? first - (h - end + first) / 2 : t.reduce((a, x) => (seen(at(x - 24)) > seen(at(a)) ? x - 24 : a), first - 24));
        if (seen(b.scrollTop) < seen(top) || !seen(b.scrollTop)) b.scrollTo({ top, behavior: calm() ? "instant" : "smooth" });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [lit, from, rows]);
    // a new listing fades in over the old one
    const first = useRef(true);
    useEffect(() => {
        if (!first.current && name !== "source" && !calm()) box.current!.animate([{ opacity: 0.35 }, { opacity: 1 }], { duration: 150, easing: "ease-out" });
        first.current = false;
    }, [rows, name]);
    useEffect(() => {
        // a line chosen elsewhere: what was pressed here belongs to the one before
        if (!pinned || from !== name) setCursor(null);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [pinned]);
    useEffect(() => {
        if (cursor) document.getElementById(cursor)?.scrollIntoView({ block: "nearest" });
    }, [cursor]);

    const active = name === "source" ? rows.find((r) => pinned > 0 && r.line === pinned)?.id : (cursor ?? undefined);
    /** Where the arrows go on from once nothing is chosen any more. */
    const was = useRef(active);
    useEffect(() => {
        if (active) was.current = active;
    }, [active]);
    const keys = (e: KeyboardEvent) => {
        const now = rows.find((r) => r.id === active);
        if ((e.key === "Enter" || e.key === " ") && now?.asks) {
            e.preventDefault();
            return onPin(now.line, false, now.id);
        }
        if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
        e.preventDefault();
        const live = rows.filter((r) => r.live);
        if (!live.length) return;
        const at = live.findIndex((r) => r.id === (active ?? was.current));
        const n = live.length;
        const to = e.key === "Home" ? 0 : e.key === "End" ? n - 1 : e.key === "ArrowDown" ? (at < 0 ? Math.max(0, live.findIndex((r) => r.tinted)) : (at + 1) % n) : at < 0 ? n - 1 : (at - 1 + n) % n;
        setCursor(live[to]!.id);
        if (!live[to]!.asks) onPin(live[to]!.line, true, live[to]!.id);
    };
    /** The instruction a finger has just chosen comes out from behind the button that says how many more there are. */
    const foot = useRef<HTMLButtonElement>(null);
    const pressed = useRef({ id: "", at: 0 });
    useEffect(() => {
        const e = document.getElementById(pressed.current.id);
        if (!e || !foot.current || performance.now() - pressed.current.at > 1500 || !matchMedia("(pointer:coarse)").matches) return;
        const over = e.getBoundingClientRect().bottom - foot.current.getBoundingClientRect().top + 6;
        if (over <= 0 || over > 90) return;
        const b = box.current!;
        const own = Math.min(over, b.scrollHeight - b.clientHeight - b.scrollTop);
        if (own > 1) b.scrollBy({ top: own, behavior: calm() ? "instant" : "smooth" });
        scrollPage(over - Math.max(0, own));
    }, [edge.down, lit]);
    const jump = (up: boolean) => {
        const b = box.current!;
        const t = tops();
        const [lo, hi] = seenOf(b);
        const to = up ? t.filter((y) => y < b.scrollTop + lo - 4).at(-1) : t.find((y) => y + rowOf(b) > b.scrollTop + hi + 4);
        if (to === undefined) return;
        const top = Math.max(0, Math.min(to - lo - (up ? (hi - lo) / 2 : 30), b.scrollHeight - b.clientHeight));
        b.scrollTo({ top, behavior: calm() ? "instant" : "smooth" });
        // what the list cannot bring into view itself, the page does
        if (up) scrollPage(Math.min(0, Math.max(-lo, to - top - 2 * rowOf(b) - lo)));
        else scrollPage(Math.max(0, to - top + 3 * rowOf(b) - hi));
    };
    return (
        <>
            <div
                ref={box}
                className={`hx-lines${marks ? " df" : ""}${edge.right ? " mx" : ""}${edge.below ? " my" : ""}`}
                role="listbox"
                tabIndex={0}
                aria-label={label}
                aria-activedescendant={active}
                onScroll={measure}
                onKeyDown={keys}
                onPointerOver={(e) => {
                    if (e.pointerType === "touch") return;
                    const line = Number((e.target as HTMLElement).closest<HTMLElement>(".cl.u")?.dataset.c ?? 0);
                    onHover(line);
                }}
                onPointerLeave={() => onHover(0)}
            >
                {rows.map((r) => (
                    <RowView key={r.id} r={r} style={r.tinted ? hue(r.line) : undefined} hot={hot(r)} cur={name !== "source" && cursor === r.id} picked={name === "source" && pinned > 0 && pinned === r.line} onPick={() => ((pressed.current = { id: r.id, at: performance.now() }), setCursor(r.id), onPin(r.line, false, r.id))}>
                        {name === "source" && pinned > 0 && pinned === r.line && under}
                    </RowView>
                ))}
            </div>
            {edge.up > 0 && <button type="button" className="cmo up" tabIndex={-1} onClick={() => jump(true)}>{edge.up} more above</button>}
            {edge.down > 0 && <button type="button" className="cmo dn" ref={foot} tabIndex={-1} onClick={() => jump(false)}>{edge.down} more below</button>}
        </>
    );
}

function RowView({ r, style, hot, cur, picked, onPick, children }: { r: Row; style: CSSProperties | undefined; hot: boolean; cur: boolean; picked: boolean; onPick: () => void; children: ReactNode }) {
    return (
        <>
            <div
                id={r.id}
                className={`cl${r.tinted ? " u" : ""}${r.live ? " s" : ""}${hot ? " hot" : ""}${cur ? " cur" : ""}${r.extra ?? ""}`}
                role="option"
                aria-selected={picked || cur}
                aria-disabled={r.live ? undefined : true}
                data-c={r.line}
                style={style}
                onClick={r.live ? onPick : undefined}
            >
                <i>{r.mark}</i>
                <code dangerouslySetInnerHTML={{ __html: r.html }} />
            </div>
            {children}
        </>
    );
}
