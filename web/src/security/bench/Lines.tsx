// A list of numbered code lines that can be read with the arrow keys and follows the lit line of C: the source and both listings of
// the compiler bench.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { calm } from "../morph";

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
    extra?: string;
}

/** Everything about the line being followed: `lit` is pointed at or chosen, `from` is the list that did it, which then stays put. */
export interface Follow {
    lit: number;
    pinned: number;
    from: string;
}

/** How tall a line is drawn: taller where a finger picks it. */
const rowOf = (b: HTMLElement) => parseFloat(getComputedStyle(b).lineHeight) || 21;

export function Lines({ name, label, rows, hue, follow, marks = false, onPin, onHover, under }: {
    name: string;
    label: string;
    rows: readonly Row[];
    hue: (line: number) => CSSProperties | undefined;
    follow: Follow;
    /** The rows carry the marks of a comparison. */
    marks?: boolean;
    /** `keep`: the line stays chosen when it already is. */
    onPin: (line: number, keep: boolean) => void;
    onHover: (line: number) => void;
    /** What opens under the chosen line. */
    under?: ReactNode;
}) {
    const box = useRef<HTMLDivElement>(null);
    const [cursor, setCursor] = useState<string | null>(null);
    const [edge, setEdge] = useState({ right: false, below: false, up: 0, down: 0 });
    const { lit, pinned, from } = follow;
    const hot = (r: Row) => lit > 0 && r.line === lit && (r.tinted || name === "source");
    const tops = () => [...(box.current?.querySelectorAll<HTMLElement>(":scope>.hot") ?? [])].map((e) => e.offsetTop);

    const measure = () => {
        const b = box.current;
        if (!b) return;
        const t = name !== "source" && b.scrollHeight > b.clientHeight + 2 ? tops() : [];
        const next = {
            right: b.scrollWidth - b.scrollLeft - b.clientWidth > 4,
            below: b.scrollHeight - b.scrollTop - b.clientHeight > 12,
            up: t.filter((y) => y < b.scrollTop - 4).length,
            down: t.filter((y) => y + rowOf(b) > b.scrollTop + b.clientHeight + 4).length,
        };
        setEdge((e) => (Object.entries(next).every(([k, v]) => e[k as keyof typeof e] === v) ? e : next));
    };
    useLayoutEffect(measure);
    useEffect(() => {
        const ro = new ResizeObserver(measure);
        ro.observe(box.current!);
        return () => ro.disconnect();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    // bring the lit line's rows into view: the whole group if it fits, else the spot that shows most of it
    useEffect(() => {
        const b = box.current!;
        const t = tops();
        if (!lit || from === name || !t.length || b.scrollHeight <= b.clientHeight + 2) return;
        const h = b.clientHeight;
        const seen = (y: number) => t.filter((x) => x >= y && x + rowOf(b) <= y + h - 24).length;
        const first = t[0]!;
        const end = t.at(-1)! + rowOf(b);
        const top = end - first < h - 50 ? first - (h - end + first) / 2 : t.reduce((a, x) => (seen(x - 24) > seen(a) ? x - 24 : a), first - 24);
        if (seen(b.scrollTop) < seen(Math.max(0, Math.min(top, b.scrollHeight - h))) || !seen(b.scrollTop)) b.scrollTo({ top, behavior: calm() ? "instant" : "smooth" });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [lit, from, rows]);
    // a new listing fades in over the old one
    const first = useRef(true);
    useEffect(() => {
        if (!first.current && name !== "source" && !calm()) box.current!.animate([{ opacity: 0.35 }, { opacity: 1 }], { duration: 150, easing: "ease-out" });
        first.current = false;
    }, [rows, name]);
    useEffect(() => {
        if (!pinned) setCursor(null);
    }, [pinned]);
    useEffect(() => {
        if (cursor) document.getElementById(cursor)?.scrollIntoView({ block: "nearest" });
    }, [cursor]);

    const active = name === "source" ? rows.find((r) => pinned > 0 && r.line === pinned)?.id : (cursor ?? undefined);
    const keys = (e: KeyboardEvent) => {
        if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
        e.preventDefault();
        const live = rows.filter((r) => r.live);
        if (!live.length) return;
        const at = live.findIndex((r) => r.id === active);
        const n = live.length;
        const to = e.key === "Home" ? 0 : e.key === "End" ? n - 1 : e.key === "ArrowDown" ? (at + 1) % n : at < 0 ? n - 1 : (at - 1 + n) % n;
        setCursor(live[to]!.id);
        onPin(live[to]!.line, true);
    };
    const jump = (up: boolean) => {
        const b = box.current!;
        const t = tops();
        b.scrollTo({ top: up ? t.filter((y) => y < b.scrollTop - 4).at(-1)! - b.clientHeight / 2 : t.find((y) => y + rowOf(b) > b.scrollTop + b.clientHeight + 4)! - 30, behavior: calm() ? "instant" : "smooth" });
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
            >
                {rows.map((r) => (
                    <RowView key={r.id} r={r} style={r.tinted ? hue(r.line) : undefined} hot={hot(r)} cur={name !== "source" && cursor === r.id} picked={name === "source" && pinned > 0 && pinned === r.line} onPick={() => (setCursor(r.id), onPin(r.line, false))}>
                        {name === "source" && pinned > 0 && pinned === r.line && under}
                    </RowView>
                ))}
            </div>
            {edge.up > 0 && <button type="button" className="cmo up" tabIndex={-1} onClick={() => jump(true)}>{edge.up} more above</button>}
            {edge.down > 0 && <button type="button" className="cmo dn" tabIndex={-1} onClick={() => jump(false)}>{edge.down} more below</button>}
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
