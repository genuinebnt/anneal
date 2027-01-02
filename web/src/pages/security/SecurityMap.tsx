// The map: every challenge is one byte. The path and the tracks are bytes to walk through; the libraries and contests, over a thousand
// of them, are packed squares, one strip for each topic.
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { getPref, setPref } from "../../prefs";
import { Actions, MapName, Page, PickLesson, PickStep, StepLink, Waiting, byteClass } from "../../security/bits";
import { useSecurity } from "../../security/data";
import { Digits } from "../../security/digits";
import { Txt } from "../../security/html";
import { Close, Left, Right, TickMark } from "../../security/icons";
import { DIFFICULTY, PRIORITY, byteOf, capital, count, done, facts, label, levelOf, listed, nextAbout, nextUp, notesOf, ofKind, tone, tonight, type Group, type Model, type Step } from "../../security/model";
import { calm } from "../../security/morph";
import { sight } from "../../security/sight";
import { TrailContext } from "../../security/trail";
import { Topics } from "./shared";

/** The byte you left the map with, so Back finds it. */
let last: string | null = null;
/** The solved bytes light up one after the other the first time the map is opened. */
let lit = false;
const NAMES = "security.names";

interface Tip {
    x: number;
    y: number;
    s: Step;
    /** The square that is pointed at, when it is too small to show it by itself, and where the block it is in ends. */
    at?: { x: number; y: number; size: number; end: number };
}

export function SecurityMap() {
    const { model: m, failed, retry } = useSecurity();
    return <Page title="Security">{m ? <Dump m={m} /> : <Waiting failed={failed} retry={retry} shape="map" />}</Page>;
}

function Dump({ m }: { m: Model }) {
    const { topic } = useSearch({ strict: false }) as { topic?: number };
    const navigate = useNavigate();
    const next = nextUp(m);
    /** What the map opens on: the next of the topic it is narrowed to, or of the path. */
    const start = (t: number | undefined) => (t === undefined ? (next ?? m.steps.find((x) => !m.solved.has(x.id)) ?? m.steps[0]!) : (nextAbout(m, t) ?? m.steps.find((x) => x.topic === t) ?? m.steps[0]!));
    const [picked, setPicked] = useState(() => {
        const was = last ? m.step.get(last) : undefined;
        return was && (topic === undefined || was.topic === topic) ? was.id : start(topic).id;
    });
    const [sheet, setSheet] = useState(false);
    /** The sheet is one line while its byte is out of sight, so that it covers less of what is being looked through. */
    const [small, setSmall] = useState(false);
    /** Until when the page is on its way to a byte by itself. */
    const going = useRef(0);
    const [names, setNames] = useState(() => getPref(NAMES, false));
    const [tip, setTip] = useState<Tip | null>(null);
    const dump = useRef<HTMLDivElement>(null);
    const s = m.step.get(picked) ?? m.steps[0]!;

    const strips = useMemo(() => {
        const rest = ofKind(m, "library", "contest").flatMap((g) => g.steps.filter((x) => !x.level));
        return m.topics.map((_, i) => rest.filter((x) => x.topic === i).sort((a, b) => a.difficulty - b.difficulty));
    }, [m.groups]); // eslint-disable-line react-hooks/exhaustive-deps
    const path = ofKind(m, "level");
    // a byte is on the map once: what the path borrows from a track or a contest stands on the path
    const tracks = useMemo(() => ofKind(m, "track").map((g) => ({ g, steps: g.steps.filter((x) => !x.level) })), [m.groups]); // eslint-disable-line react-hooks/exhaustive-deps
    const shown = useCallback((x: Step) => topic === undefined || x.topic === topic, [topic]);
    // the arrows follow the squares as they are drawn: the path, the tracks, then each topic's strip
    const order = useMemo(() => [...path.flatMap((g) => g.steps), ...tracks.flatMap((t) => t.steps), ...strips.flat()].filter(shown), [strips, shown]); // eslint-disable-line react-hooks/exhaustive-deps

    const pick = useCallback((id: string, bar = true) => {
        last = id;
        setPicked(id);
        setSheet(bar);
        setSmall(false);
    }, []);
    const byteEl = (id: string) => dump.current?.querySelector<HTMLElement>(`[data-b="${CSS.escape(id)}"]`);
    const move = (by: number) => {
        const at = order.indexOf(s);
        const to = order[at < 0 ? 0 : (at + by + order.length) % order.length];
        if (!to) return;
        pick(to.id, sheet);
        say(to, true);
        reveal(to, sheet);
    };
    /** Where a byte is in the window: a square of its own, or one in a topic's strip, which has to be drawn with it chosen. */
    const spot = (to: Step) => {
        const r = byteEl(to.id)?.getBoundingClientRect();
        if (r) return { x: r.left, y: r.top, w: r.width, h: r.height };
        const strip = dump.current?.querySelector<HTMLElement>(`[data-strip="${to.topic}"]`);
        if (!strip) return null;
        const b = strip.getBoundingClientRect();
        const size = Number(strip.dataset.size ?? 0);
        return { x: b.left + Number(strip.dataset.x ?? 0), y: b.top + Number(strip.dataset.y ?? 0), w: size, h: size, strip: b };
    };
    /** Keeps a byte in sight, above the sheet on a phone. */
    const reveal = (to: Step, sheet: boolean, middle = false, jump = false) => {
        going.current = performance.now() + 700;
        requestAnimationFrame(() => {
            const at = spot(to);
            if (!at) return;
            const low = sight()[0] + 30;
            const high = innerHeight - (sheet ? 300 : 80);
            if (middle || at.y < low || at.y > high) scrollBy({ top: at.y - (low + high) / 2, behavior: jump || calm() ? "instant" : "smooth" });
        });
    };
    /** How tall the whole card is, known from when it was last shown. */
    const tall = useRef(200);
    /** Whether a byte is where the whole card leaves it in sight: under the header, and not behind the card. */
    const clear = (at: { y: number; h: number }) => {
        const card = document.querySelector<HTMLElement>(".hx-sheet");
        if (card && !card.querySelector(".min")) tall.current = card.offsetHeight;
        const [top, bottom] = sight();
        return at.y + at.h >= top && at.y + at.h / 2 <= bottom - (card?.offsetHeight ? tall.current + 10 : 0);
    };
    /** What a screen reader says of a chosen byte besides its label: all of it when a button chose it and the focus stays there. */
    const [said, setSaid] = useState("");
    const say = (to: Step, whole: boolean) => setSaid(`${whole ? `${label(m, to)}. ` : ""}${to.new.replaceAll("`", "")} ${PRIORITY[to.priority]}.`);
    const telling = useRef(0);
    /** Names the byte the arrows came to where no panel stands beside the map and the sheet is shut. Scrolling takes a name away, so it waits for that. */
    const tell = (to: Step) => {
        clearTimeout(telling.current);
        if (innerWidth > 980 || (names && byteEl(to.id))) return;
        telling.current = window.setTimeout(() => {
            const at = spot(to);
            if (!at || !dump.current?.contains(document.activeElement)) return;
            setTip(at.strip ? { x: at.x + at.w / 2, y: at.strip.top, s: to, at: { x: at.x, y: at.y, size: at.w, end: at.strip.bottom } } : { x: at.x + at.w / 2, y: at.y + 4, s: to });
        }, 80);
    };
    useEffect(() => () => clearTimeout(telling.current), []);
    /** An arrow key came to this byte: the sheet goes along if it is open. */
    const step = (to: Step) => {
        pick(to.id, sheet);
        say(to, false);
        reveal(to, sheet, false, !sheet);
        if (!sheet) tell(to);
    };
    useEffect(() => {
        if (!sheet) return;
        let late = 0;
        const look = () => {
            clearTimeout(late);
            const wait = going.current - performance.now();
            if (wait > 0) return void (late = window.setTimeout(look, wait));
            const at = spot(s);
            // the buttons the keyboard is on stay where they are
            if (at && !document.querySelector(".hx-sheet :focus-visible")) setSmall(!clear(at));
        };
        addEventListener("scroll", look, { passive: true });
        return () => {
            clearTimeout(late);
            removeEventListener("scroll", look);
        };
    }, [sheet, picked]); // eslint-disable-line react-hooks/exhaustive-deps
    const tap = (id: string) => {
        pick(id);
        say(m.step.get(id)!, false);
        setTip(null); // the panel says it now
        if (innerWidth <= 980) reveal(m.step.get(id)!, true);
    };
    const home = () => (byteEl(s.id) ?? dump.current?.querySelector<HTMLElement>(`[data-strip="${s.topic}"]`))?.focus({ preventScroll: true });
    const shut = () => {
        if (sheet) setSheet(false);
        home();
    };
    const keys = (e: KeyboardEvent<HTMLElement>) => {
        // the arrows bring the next name themselves
        if (!e.key.startsWith("Arrow")) setTip(null);
        if (e.key === "Escape" && (sheet || (e.target as Element).closest(".hx-insp"))) return shut();
        const b = (e.target as Element).closest<HTMLElement>("[data-b], [data-strip]");
        if (!b) return;
        const packed = b.dataset.strip !== undefined;
        if (e.key === "Enter") {
            if (packed && String(s.topic) !== b.dataset.strip) return;
            // the challenge's own buttons are the next stop
            e.preventDefault();
            const phone = innerWidth <= 980;
            pick(b.dataset.b ?? s.id, phone);
            requestAnimationFrame(() => document.querySelector<HTMLElement>(phone ? ".hx-sheet .hx-btn" : ".hx-insp .hx-btn")?.focus({ preventScroll: true }));
            return;
        }
        if (packed) return; // a strip moves its own squares
        // only the bytes of the chosen topic. A faded one can still be tapped, and the way on from it is to the nearest that counts
        const all = [...dump.current!.querySelectorAll<HTMLElement>("[data-b]:not(.off)")].filter((x) => x.offsetParent);
        const before = all.filter((x) => x.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING).length;
        let to = { ArrowRight: before + Number(all[before] === b), ArrowLeft: before - 1, Home: 0, End: all.length - 1 }[e.key];
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            const r = b.getBoundingClientRect();
            const way = e.key === "ArrowDown" ? 1 : -1;
            to = all
                .map((x, n) => ({ n, r: x.getBoundingClientRect() }))
                .filter((x) => (x.r.top - r.top) * way > 4)
                .sort((x, y) => Math.abs(x.r.top - r.top) - Math.abs(y.r.top - r.top) || Math.abs(x.r.left - r.left) - Math.abs(y.r.left - r.left))[0]?.n;
        }
        const el = to === undefined ? undefined : all[to];
        if (!el) return;
        e.preventDefault();
        step(m.step.get(el.dataset.b!)!);
        el.focus({ preventScroll: true });
        if (!sheet) el.scrollIntoView({ block: "nearest" });
    };
    const hover = (e: PointerEvent<HTMLElement>) => {
        if (e.pointerType === "touch") return;
        const b = names ? null : (e.target as Element).closest<HTMLElement>("[data-b]");
        const x = b && m.step.get(b.dataset.b!);
        if (!b || !x) return setTip(null);
        const r = b.getBoundingClientRect();
        if (tip?.s !== x) setTip({ x: r.left + r.width / 2, y: r.top + 4, s: x });
    };
    useEffect(() => {
        if (!tip) return;
        const away = () => setTip(null);
        addEventListener("scroll", away, { passive: true });
        return () => removeEventListener("scroll", away);
    }, [tip]);
    useEffect(() => {
        if (lit) return;
        lit = true;
        if (calm()) return;
        // what is solved starts as a byte to do, so the grid has no holes, and only its fill goes over it
        const on = [...(dump.current?.querySelectorAll(".hx-b.done[data-b]") ?? [])];
        on.forEach((b, i) => b.animate([{ background: "transparent", color: "color-mix(in oklab,var(--t) 55%,var(--dim))" }, {}], { duration: 200, delay: (i * 400) / on.length, fill: "backwards", easing: "ease-out" }));
    }, []);

    const choose = (t: number | undefined) => {
        void navigate({ to: "/security", search: { topic: t }, replace: true, resetScroll: false });
        setSheet(false);
        if (t !== undefined && s.topic !== t) pick(start(t).id, false);
    };
    const show = (on: boolean) => {
        const top = dump.current!.getBoundingClientRect().top;
        const from = calm() ? null : places(dump.current!);
        setNames(on);
        setPref(NAMES, on);
        requestAnimationFrame(() => {
            if (!dump.current) return;
            scrollBy({ top: dump.current.getBoundingClientRect().top - top, behavior: "instant" });
            // the page stays with the switch that was pressed. A card whose byte is now somewhere else gets small and leads to it
            const at = sheet && spot(s);
            if (at) setSmall(!clear(at));
            if (from) turn(dump.current, from, on);
        });
    };

    /** The byte with the folded corner: what is next of what is shown. */
    const nextHere = topic === undefined ? next : nextAbout(m, topic);
    let offset = 0;
    const row = (g: Group, steps: Step[]) => {
        const at = offset;
        offset += steps.length;
        return <Row key={g.id} m={m} g={g} steps={steps} offset={at} names={names} topic={topic} next={nextHere?.id} picked={s.id} tab={byteIn(s, topic) ? s.id : order[0]?.id} />;
    };
    const level = path.map((g) => row(g, g.steps));
    const track = tracks.map((t) => row(t.g, t.steps));
    const has = (l: { steps: Step[] }[]) => l.some((g) => g.steps.some(shown));
    /** How much of a part is lit, of what the chosen topic leaves. */
    const solvedOf = (l: { steps: Step[] }[]) => {
        const all = l.flatMap((g) => g.steps.filter(shown));
        return `${count(done(m, all))} of ${count(all.length)} solved`;
    };
    const more = strips.reduce((n, l, i) => n + (topic === undefined || topic === i ? l.length : 0), 0);
    return (
        <TrailContext value={{ to: topic === undefined ? "/security" : `/security?topic=${topic}`, label: "the map", within: " on the map", ids: order.map((x) => x.id) }}>
            <div className="hx-top" onKeyDown={keys}>
                <div className="hx-hero">
                    <MapName />
                    <Tonight m={m} />
                </div>
                <Topics m={m} value={topic} onChange={choose} />
                <p className="hx-hm" role="status">{topic !== undefined && <HowMany m={m} topic={topic} onClear={() => choose(undefined)} />}</p>
                <div className="hx-map">
                    <div className={`hx-dump${names ? " nms" : ""}${topic === undefined ? "" : " flt"}`} ref={dump} onPointerMove={hover} onPointerLeave={() => setTip(null)} onBlur={() => setTip(null)} onClick={(e) => {
                        const b = (e.target as Element).closest<HTMLElement>("[data-b]");
                        if (b) tap(b.dataset.b!);
                    }}>
                        <div className="hx-seg top">
                            <div className="hx-key2">
                                {(["done:solved", ":to do", "opt:optional", "next:next"] as const).map((k) => <span key={k}><i className={`hx-b ${k.split(":")[0]}`} style={tone(topic ?? 0)}>{(topic ?? 0).toString(16).toUpperCase()}1</i>{k.split(":")[1]}</span>)}
                            </div>
                            <div className="hx-segm" role="group" aria-label="Show">
                                <button type="button" aria-pressed={!names} onClick={() => show(false)}>Digits</button>
                                <button type="button" aria-pressed={names} onClick={() => show(true)}>Names</button>
                            </div>
                        </div>
                        {has(path) && <div className="hx-seg"><h2>The path</h2><small>{topic === undefined && "eight levels, "}{solvedOf(path)}</small></div>}
                        {!names && has(path) && (
                            <div className="hx-ln hx-cols" aria-hidden="true"><i>offset</i><div>{[..."0123456789ABCDEF"].map((c) => <span key={c}>{c}</span>)}</div><span /></div>
                        )}
                        {level}
                        {has(tracks) && <div className="hx-seg"><h2>Tracks</h2><small>beside the path, one subject each</small></div>}
                        {track}
                        {more > 0 && <div className="hx-seg"><h2>Libraries and contests</h2><small>{solvedOf(strips.map((steps) => ({ steps })))}. Each row is one difficulty, the easiest first</small></div>}
                        {strips.map((l, i) => {
                            const at = offset;
                            offset += l.length;
                            if (!l.length || !(topic === undefined || topic === i)) return null;
                            return <StripRow key={i} m={m} topic={i} strip={l} offset={at} picked={s.topic === i ? s.id : null} onPick={tap} onMove={step} onTip={setTip} />;
                        })}
                    </div>
                    <Inspector m={m} s={s} why={m.solved.has(s.id) ? undefined : topic !== undefined && s === start(topic) ? `Next in ${m.topics[topic]}` : s === next ? "Next for you" : undefined} then={topic === undefined ? next : start(topic)} thenIs={topic === undefined ? "Next for you" : `Next in ${m.topics[topic]}`} onMove={move} />
                </div>
            </div>
            <Sheet m={m} s={s} open={sheet} small={small} onMove={move} onClose={shut} onBack={() => (setSmall(false), reveal(s, true, true), home())} />
            <ByteTip m={m} tip={tip} />
            <p className="vh" role="status" id="said">{said}</p>
        </TrailContext>
    );
}

/** Where the digits of every byte stand in the window. */
const places = (dump: HTMLElement) => new Map([...dump.querySelectorAll<HTMLElement>("[data-b]")].flatMap((b): [string, DOMRect][] => (b.offsetParent ? [[b.dataset.b!, b.firstElementChild!.getBoundingClientRect()]] : [])));
/** Digits to names and back: each byte that is in the window goes from where it was to where it is now, and its name comes in after it. */
function turn(dump: HTMLElement, from: Map<string, DOMRect>, names: boolean) {
    const [low, high] = sight();
    for (const [id, r] of places(dump)) {
        if (r.bottom < low || r.top > high) continue;
        const b = dump.querySelector<HTMLElement>(`[data-b="${CSS.escape(id)}"]`)!;
        const was = from.get(id);
        const near = was && was.bottom > low && was.top < high;
        const moving = names ? (b.firstElementChild as HTMLElement) : b;
        if (near) moving.animate([{ transform: `translate(${was.x + was.width / 2 - r.x - r.width / 2}px,${was.y + was.height / 2 - r.y - r.height / 2}px)` }, {}], { duration: 240, easing: "cubic-bezier(.16,1,.3,1)" });
        else moving.animate([{ opacity: 0 }, {}], { duration: 200, easing: "ease-out" });
        b.querySelector("em")?.animate([{ opacity: 0 }, { opacity: 0, offset: 0.4 }, {}], { duration: 300, easing: "ease-out" });
    }
}

const byteIn = (s: Step, topic?: number) => (topic === undefined || s.topic === topic) && (!!s.level || s.group.kind === "track");

const Row = memo(function Row({ m, g, steps, offset, names, topic, next, picked, tab }: { m: Model; g: Group; steps: Step[]; offset: number; names: boolean; topic: number | undefined; next: string | undefined; picked: string; tab: string | undefined }) {
    const mine = topic === undefined ? steps : steps.filter((s) => s.topic === topic);
    // a track is counted as its own page counts it, with what stands on the path or in another track
    const all = topic === undefined && g.kind !== "level" ? listed(m, g) : mine;
    const away = all.length - mine.length;
    if (!mine.length) return null;
    return (
        <div className={`hx-ln${steps.length > 16 ? " hx-rows" : ""}`}>
            <i>{offset.toString(16).padStart(8, "0")}</i>
            <div>
                {steps.map((s) => {
                    const solved = m.solved.has(s.id);
                    const cls = `${byteClass(s, solved)}${names ? " nm" : ""}${next === s.id ? " next" : ""}${picked === s.id ? " sel" : ""}${topic !== undefined && s.topic !== topic ? " off" : ""}`;
                    return (
                        <button key={s.id} type="button" className={cls} style={tone(s.topic)} data-b={s.id} tabIndex={tab === s.id ? 0 : -1} aria-label={label(m, s)}>
                            <Digits code={byteOf(s)} lit={solved} />
                            {names && <em>{s.title}</em>}
                        </button>
                    );
                })}
            </div>
            <Link {...(g.kind === "level" ? { to: "/security/path", search: { level: g.number ?? undefined } } : { to: "/security/tracks/$id", params: { id: g.id } })}>
                <b>{g.kind === "level" && `${g.number}. `}{g.name}{away > 0 && <small>{away} more in other rows</small>}</b>
                <span>{done(m, all)}/{all.length}</span>
                <Right />
            </Link>
        </div>
    );
});

/** Room for a row's byte beside its squares. */
const LABEL = 28;
/** One topic's packed squares, on a canvas: full colour is solved, pale is not. Each difficulty starts a row, named by its byte. */
function StripRow({ m, topic, strip, offset, picked, onPick, onMove, onTip }: { m: Model; topic: number; strip: Step[]; offset: number; picked: string | null; onPick: (id: string) => void; onMove: (s: Step) => void; onTip: (t: Tip | null) => void }) {
    const canvas = useRef<HTMLCanvasElement>(null);
    const sets = useMemo(() => [1, 2, 3, 4, 5].map((d) => strip.filter((s) => s.difficulty === d)).filter((l) => l.length), [strip]);
    /** Squares in a row, their size, and where each set begins. */
    const grid = useRef({ n: 1, size: 1, tops: [] as number[] });
    const solved = done(m, strip);
    useLayoutEffect(() => {
        const c = canvas.current!;
        const draw = () => {
            const w = c.clientWidth;
            if (!w) return;
            const css = getComputedStyle(c);
            const n = Math.floor((w - LABEL) / (w < 500 ? 13 : 14));
            const size = (w - LABEL) / n;
            let h = 0;
            const tops = sets.map((l) => {
                const top = h;
                h += Math.ceil(l.length / n) * size + 4;
                return top;
            });
            h -= 4;
            const dpr = Math.min(devicePixelRatio || 1, 3);
            grid.current = { n, size, tops };
            c.width = w * dpr;
            c.height = h * dpr;
            c.style.height = `${h}px`;
            const x = c.getContext("2d")!;
            x.scale(dpr, dpr);
            x.fillStyle = css.color;
            x.font = `500 12px ${css.getPropertyValue("--mono")}`;
            x.textBaseline = "middle";
            sets.forEach((l, k) => x.fillText(byteOf(l[0]!).toUpperCase(), 0, tops[k]! + size / 2 + 1));
            sets.forEach((l, k) => l.forEach((s, i) => {
                const X = LABEL + (i % n) * size + 1;
                const Y = tops[k]! + Math.floor(i / n) * size + 1;
                x.globalAlpha = m.solved.has(s.id) ? 1 : 0.24;
                x.fillRect(X, Y, size - 2, size - 2);
                if (s.id !== picked) return;
                c.dataset.y = String(Y);
                c.dataset.x = String(X - 1);
                c.dataset.size = String(size);
                x.globalAlpha = 1;
                x.strokeStyle = css.getPropertyValue("--fg");
                x.lineWidth = 2;
                x.strokeRect(X, Y, size - 2, size - 2);
            }));
        };
        draw();
        void document.fonts.ready.then(draw);
        const ro = new ResizeObserver(draw);
        ro.observe(c);
        const theme = new MutationObserver(draw);
        theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
        const dark = matchMedia("(prefers-color-scheme: dark)");
        dark.addEventListener("change", draw);
        return () => {
            ro.disconnect();
            theme.disconnect();
            dark.removeEventListener("change", draw);
        };
    }, [sets, m.solved, picked]);
    /** The square under the pointer; a press beside one means the closest, as the squares are smaller than a finger. */
    const at = (e: { clientX: number; clientY: number }, press = false): { s: Step; x: number; y: number } | undefined => {
        const r = canvas.current!.getBoundingClientRect();
        const { n, size, tops } = grid.current;
        const y = e.clientY - r.top;
        let col = Math.floor((e.clientX - r.left - LABEL) / size);
        let k = Math.max(0, tops.findLastIndex((t) => t <= y));
        let line = Math.floor((y - tops[k]!) / size);
        if (press) {
            const lines = Math.ceil(sets[k]!.length / n);
            if (line >= lines && tops[k + 1] !== undefined && tops[k + 1]! - y < 2) [k, line] = [k + 1, 0];
            line = Math.max(0, Math.min(line, Math.ceil(sets[k]!.length / n) - 1));
            const end = Math.min(n, sets[k]!.length - line * n) - 1;
            if (col > end && col - end < 2) col = end;
            if (col === -1) col = 0;
        }
        const s = col < 0 || col >= n ? undefined : sets[k]?.[line * n + col];
        return s && { s, x: r.left + LABEL + col * size, y: r.top + tops[k]! + line * size };
    };
    /** The arrows walk the squares as they walk the bytes above: left and right through all of them, up and down by rows. */
    const walk = (e: KeyboardEvent<HTMLCanvasElement>) => {
        if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) return;
        e.preventDefault();
        const all = sets.flat();
        const now = all.findIndex((s) => s.id === picked);
        if (now < 0) return onMove(all[0]!);
        let to = { ArrowLeft: now - 1, ArrowRight: now + 1, Home: 0, End: all.length - 1 }[e.key];
        if (to === undefined) {
            const { n } = grid.current;
            const lines = sets.flatMap((l) => Array.from({ length: Math.ceil(l.length / n) }, (_, i) => l.slice(i * n, i * n + n)));
            const row = lines.findIndex((l) => l.includes(all[now]!));
            const next = lines[row + (e.key === "ArrowDown" ? 1 : -1)];
            to = next ? all.indexOf(next[Math.min(lines[row]!.indexOf(all[now]!), next.length - 1)]!) : now;
        }
        if (all[to] && to !== now) onMove(all[to]!);
    };
    const order = sets.flat();
    const at1 = order.findIndex((s) => s.id === picked);
    const chosen = at1 < 0 ? undefined : { s: order[at1]!, at: at1 + 1 };
    return (
        <div className="hx-ln hx-rows hx-stp" style={tone(topic)}>
            <i>{offset.toString(16).padStart(8, "0")}</i>
            <canvas
                ref={canvas}
                data-strip={topic}
                data-at={chosen?.s.id}
                style={{ color: "var(--t)" }}
                role="slider"
                aria-roledescription="strip of bytes"
                aria-valuemin={1}
                aria-valuemax={strip.length}
                aria-valuenow={chosen ? chosen.at : 1}
                aria-valuetext={chosen ? `${chosen.s.title}, ${m.solved.has(chosen.s.id) ? "solved" : "not solved"}` : "none chosen"}
                tabIndex={0}
                onKeyDown={walk}
                aria-label={`${strip.length} ${m.topics[topic]} challenges, ${solved} solved. ${sets.map((l) => `${DIFFICULTY[l[0]!.difficulty]}: ${l.length}`).join(", ")}`}
                onClick={(e) => {
                    const b = at(e, true);
                    if (b) onPick(b.s.id);
                }}
                onPointerMove={(e) => {
                    e.stopPropagation();
                    const b = e.pointerType === "touch" ? undefined : at(e);
                    const block = canvas.current!.getBoundingClientRect();
                    // over the whole block, so the rows that are compared stay in sight
                    onTip(b ? { x: b.x + grid.current.size / 2, y: block.top, s: b.s, at: { x: b.x, y: b.y, size: grid.current.size, end: block.bottom } } : null);
                }}
            />
            <Link to="/security/challenges" search={{ topic, from: "more" }}>
                <b>{m.topics[topic]}</b>
                <span>{solved}/{strip.length}</span>
                <Right />
            </Link>
        </div>
    );
}

const MoveButtons = ({ onMove }: { onMove: (by: number) => void }) => (
    <>
        <button type="button" className="hx-ib" onClick={() => onMove(-1)} aria-label="Previous byte"><Left /></button>
        <button type="button" className="hx-ib" onClick={() => onMove(1)} aria-label="Next byte"><Right /></button>
    </>
);

/** What the chosen byte is, beside the map. */
function Inspector({ m, s, why, then, thenIs, onMove }: { m: Model; s: Step; why: string | undefined; then: Step | undefined; thenIs: string; onMove: (by: number) => void }) {
    const g = levelOf(m, s) ?? s.group;
    return (
        <aside className="hx-pn hx-insp" style={tone(s.topic)} aria-label="The chosen byte">
            <div className="hx-insp-in">
                <div className="hx-row">
                    <span className="hx-where">{m.solved.has(s.id) ? <><span className="hx-sv"><TickMark />Solved</span><br /></> : why && <><b>{why}</b><br /></>}{g.kind === "level" ? `Level ${g.number}, ${g.name}` : capital(g.name)}</span>
                    <span className="hx-nav"><MoveButtons onMove={onMove} /></span>
                </div>
                <div>
                    <div className="hx-fade" key={s.id}>
                        <div className="hx-op">
                            <b><Digits code={byteOf(s)} lit={m.solved.has(s.id)} /></b>
                            <dl>
                                <div><dt>{s.topic.toString(16).toUpperCase()}</dt><dd>{m.topics[s.topic]}</dd></div>
                                <div><dt>{s.difficulty}</dt><dd>{DIFFICULTY[s.difficulty]}</dd></div>
                            </dl>
                        </div>
                        <h3><StepLink id={s.id} within=".hx-insp">{s.title}</StepLink></h3>
                        <p><Txt>{s.new}</Txt></p>
                        <ul className="hx-facts"><li><b>{PRIORITY[s.priority]}</b></li>{[...notesOf(m, s), ...facts(s)].map((f) => <li key={f}>{f}</li>)}</ul>
                    </div>
                </div>
                <div className="hx-row hx-act"><Actions m={m} s={s} open />{then && then !== s && !m.solved.has(s.id) && <StepLink id={then.id} within=".hx-insp" className="hx-lk hx-nxl">{thenIs}: {then.title}</StepLink>}</div>
            </div>
        </aside>
    );
}

/** The same on a phone: a small sheet above the dock. `small`: its byte is out of sight, and `onBack` goes there. */
function Sheet({ m, s, open, small, onMove, onClose, onBack }: { m: Model; s: Step; open: boolean; small: boolean; onMove: (by: number) => void; onClose: () => void; onBack: () => void }) {
    return (
        <section className={`hx-sheet${open ? " on" : ""}`} style={tone(s.topic)} inert={!open} aria-label="The chosen byte" onKeyDown={(e) => e.key === "Escape" && onClose()}>
            <div className={`hx-s1${small ? " min" : ""}`}>
                {small ? (
                    <>
                        <button type="button" className="bk" onClick={onBack} aria-label={`${s.title}, back to its byte`}><b>{byteOf(s)}</b><strong>{s.title}</strong></button>
                        <StepLink id={s.id} within=".hx-sheet" className={`hx-btn${m.solved.has(s.id) ? " hx-quiet" : ""}`}>Open</StepLink>
                    </>
                ) : <StepLink id={s.id} within=".hx-sheet"><b>{byteOf(s)}</b><span><small className="wh">{label(m, s).slice(s.title.length + 2)}</small><strong>{s.title}</strong><small><Txt>{s.new}</Txt></small></span></StepLink>}
                <button type="button" className="hx-ib" onClick={onClose} aria-label="Close"><Close /></button>
            </div>
            {!small && <div className="hx-s2"><Actions m={m} s={s} open small /><span><MoveButtons onMove={onMove} /></span></div>}
        </section>
    );
}

/** Names whatever byte is under the pointer. */
function ByteTip({ m, tip }: { m: Model; tip: Tip | null }) {
    const el = useRef<HTMLDivElement>(null);
    const [shown, setShown] = useState<Tip | null>(null);
    if (tip && tip !== shown) setShown(tip);
    useLayoutEffect(() => {
        const e = el.current;
        if (!e || !tip) return;
        const over = tip.y - e.offsetHeight - 12;
        if (tip.at) {
            const hdr = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")) || 0;
            const below = tip.at.end + 10;
            const y = over > hdr ? over + 4 : below + e.offsetHeight < innerHeight ? below : tip.at.y - e.offsetHeight - 12;
            e.style.transform = `translate(${Math.max(8, Math.min(innerWidth - e.offsetWidth - 8, tip.x - e.offsetWidth / 2))}px,${y}px)`;
            return;
        }
        e.style.transform = `translate(${Math.max(8, Math.min(innerWidth - e.offsetWidth - 8, tip.x - e.offsetWidth / 2))}px,${over < 4 ? tip.y + 22 : over}px)`;
    }, [tip]);
    return <>{tip?.at && <i className="hx-tipb" aria-hidden="true" style={{ width: tip.at.size, height: tip.at.size, transform: `translate(${tip.at.x}px,${tip.at.y}px)` }} />}<div ref={el} className={`hx-tip${tip ? " on" : ""}`} role="tooltip">{shown && <><b>{shown.s.title}</b><span>{label(m, shown.s).slice(shown.s.title.length + 2)}</span></>}</div></>;
}

/** Three ways to start tonight. */
function Tonight({ m }: { m: Model }) {
    const { next, change, lesson, due, other } = tonight(m);
    return (
        <nav className="hx-picks" aria-label="Tonight">
            {next && <PickStep s={next} why="Next on the path" cls=" nx1" />}
            {change && <PickStep s={change} why="A change of topic" />}
            {lesson ? <PickLesson l={lesson} why={due ? "Read first" : "Read next"} /> : other && <PickStep s={other} why="Something else" />}
        </nav>
    );
}

function HowMany({ m, topic, onClear }: { m: Model; topic: number; onClear: () => void }) {
    const n = (...kinds: Group["kind"][]) => ofKind(m, ...kinds).reduce((a, g) => a + g.steps.filter((s) => s.topic === topic && (g.kind === "level" || !s.level)).length, 0);
    // the tracks by job share the challenges of the others, so these are the ones that are nowhere else
    const parts = ([["on the path", n("level")], ["only in a track", n("track")], ["in libraries and contests", n("library", "contest")]] as const).filter(([, k]) => k);
    return (
        <>
            <span><b>{m.topics[topic]}</b>: {parts.map(([where, k]) => `${count(k)} ${where}`).join(", ")}.</span>
            <button type="button" className="hx-lk" onClick={onClear}>Show every topic</button>
        </>
    );
}
