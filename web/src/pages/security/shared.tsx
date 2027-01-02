// What several Security pages use beside the small parts in security/bits.tsx.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { tone, type Model } from "../../security/model";
import { calm } from "../../security/morph";

/** Long topic names drop their second half where the row is tight. */
const split = (name: string): [string, string] => (name.length > 14 && name.includes(" and ") ? [name.slice(0, name.indexOf(" and ")), name.slice(name.indexOf(" and "))] : [name, ""]);

/** One chip for each topic, in the order of its digit. The chosen one stays in sight on a phone, where the row scrolls. */
/** `here`: the topic the reader has scrolled to, where nothing is chosen. */
export function Topics({ m, value, here, onChange }: { m: Model; value: number | undefined; here?: number; onChange: (t: number | undefined) => void }) {
    const row = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const r = row.current!;
        const a = r.querySelector<HTMLElement>("[aria-pressed=true]");
        if (!a) return;
        const x = a.offsetLeft - r.offsetLeft;
        if (x < r.scrollLeft + 12 || x + a.offsetWidth > r.scrollLeft + r.clientWidth - 48) r.scrollLeft = x - (r.clientWidth - a.offsetWidth) / 2;
    }, [value]);
    return (
        <div className="hx-topics" role="group" aria-label="Show one topic" ref={row}>
            {m.topics.map((t, i) => {
                const [a, b] = split(t);
                return (
                    <button key={t} type="button" className="hx-tp" style={tone(i)} aria-pressed={value === i} aria-current={here === i ? "location" : undefined} aria-label={t} onClick={() => onChange(value === i ? undefined : i)}>
                        <b>{i.toString(16).toUpperCase()}</b>
                        <span>{a}{b && <span>{b}</span>}</span>
                    </button>
                );
            })}
        </div>
    );
}

/** Arrives at a challenge's row in a long list: in the middle of the window, with the keyboard on it and lit for a moment. */
export function landOn(id: string): (() => void) | undefined {
    const row = document.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"]`);
    if (!row) return;
    const land = () => {
        const r = row.getBoundingClientRect();
        scrollTo({ top: r.top + scrollY - (innerHeight - r.height) / 2, behavior: "instant" });
    };
    land();
    row.querySelector<HTMLElement>("a")?.focus({ preventScroll: true });
    row.classList.add("hit");
    // letters that arrive later change the lines above it
    let mine = document.fonts.status === "loading";
    const free = () => (mine = false);
    const kinds = ["wheel", "touchstart", "pointerdown", "keydown"];
    kinds.forEach((k) => addEventListener(k, free, { passive: true }));
    void document.fonts.ready.then(() => mine && land());
    const t = setTimeout(() => row.classList.remove("hit"), 4000);
    return () => {
        free();
        clearTimeout(t);
        row.classList.remove("hit");
        kinds.forEach((k) => removeEventListener(k, free));
    };
}

/** Goes to a part of the page from a list of them, `room` under the header, and takes the keyboard along: the next Tab goes on from there. */
export function jumpTo(id: string, room: number) {
    const e = document.getElementById(id);
    if (!e) return;
    const hdr = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")) || 0;
    scrollTo({ top: e.getBoundingClientRect().top + scrollY - hdr - room, behavior: calm() ? "instant" : "smooth" });
    const title = e.matches("h2") ? e : e.querySelector<HTMLElement>("h2");
    title?.setAttribute("tabindex", "-1");
    title?.focus({ preventScroll: true });
}

/** The index of the last of `elements()` that has scrolled past the top, following the scroll. `room`: how far under the header that is,
 *  or below 1 the part of the window. `hold(i)` keeps one marked that was
 *  chosen by hand, until the reader scrolls themselves. */
export function useSpy(elements: () => HTMLElement[], room: number, deps: unknown[]): [number, (i: number) => void] {
    const [at, setAt] = useState(0);
    const held = useRef<number | null>(null);
    useEffect(() => {
        let frame = 0;
        const look = () => {
            frame = 0;
            if (held.current !== null) return setAt(held.current);
            const top = room < 1 ? innerHeight * room : (parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")) || 0) + room;
            // over the last screenful the line that counts as read goes down to the bottom, so the last parts get their turn too
            const all = document.documentElement.scrollHeight - innerHeight;
            const near = Math.min(innerHeight, all);
            const line = near > 0 ? top + (innerHeight - top) * Math.max(0, 1 - (all - scrollY) / near) : top;
            let k = 0;
            elements().forEach((e, i) => e.getBoundingClientRect().top < line && (k = i));
            setAt(k);
        };
        const soon = () => (frame ||= requestAnimationFrame(look));
        const free = (e: Event) => {
            if (!(e instanceof KeyboardEvent) || /^(Arrow|Page|Home|End)/.test(e.key)) held.current = null;
        };
        look();
        addEventListener("scroll", soon, { passive: true });
        const kinds = ["wheel", "touchmove", "keydown"];
        kinds.forEach((k) => addEventListener(k, free, { passive: true }));
        return () => {
            cancelAnimationFrame(frame);
            removeEventListener("scroll", soon);
            kinds.forEach((k) => removeEventListener(k, free));
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, deps);
    return [at, (i) => ((held.current = i), setAt(i))];
}
