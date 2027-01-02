// Where a page was when it was reloaded, or dropped by a phone and opened again. The router puts a page back where it was too, but before
// the challenges are there, when the page is still too short for it.
import { useEffect } from "react";

const KEY = "anneal.security.left";
interface Left {
    /** The entry of the history, so the same address opened anew starts at its top. */
    key: string;
    path: string;
    y: number;
    more: Record<string, unknown>;
}
const entry = () => (history.state as { __TSR_key?: string } | null)?.__TSR_key;

let left: Left | null = null;
try {
    left = JSON.parse(sessionStorage.getItem(KEY) ?? "null") as Left | null;
    if (!left || left.key !== entry() || left.path !== location.pathname) left = null;
} catch {
    left = null;
}

let placed = false;
let more: Record<string, unknown> = {};
/** Keeps something about the page that its address does not say. */
export const keep = (name: string, value: unknown) => void (more[name] = value);
/** What was kept under this name when this page was reloaded. */
export const kept = <T>(name: string) => (left && left.path === location.pathname ? (left.more[name] as T | undefined) : undefined);

/** Notes where the page is when it goes away, and puts it back there once what it shows has come. */
export function useReload() {
    useEffect(() => {
        const note = () => {
            const key = entry();
            if (!key) return;
            try {
                sessionStorage.setItem(KEY, JSON.stringify({ key, path: location.pathname, y: Math.round(scrollY), more } satisfies Left));
            } catch {
                // a full or closed storage only costs the place
            }
        };
        const hidden = () => document.visibilityState === "hidden" && note();
        addEventListener("pagehide", note);
        document.addEventListener("visibilitychange", hidden);
        return () => {
            removeEventListener("pagehide", note);
            document.removeEventListener("visibilitychange", hidden);
            more = {};
            left = null;
        };
    }, []);
    useEffect(() => {
        const was = left;
        if (placed || !was || was.path !== location.pathname) return;
        placed = true;
        const go = () => scrollTo({ top: was.y, behavior: "instant" });
        const grown = () => document.documentElement.scrollHeight - innerHeight >= was.y - 1 && go();
        const ro = new ResizeObserver(grown);
        // what comes late above it may still move it for a while, unless it is scrolled by hand
        const kinds = ["wheel", "touchstart", "pointerdown", "keydown"];
        const stop = () => {
            ro.disconnect();
            clearTimeout(t);
            kinds.forEach((k) => removeEventListener(k, stop));
        };
        const t = setTimeout(() => (go(), stop()), 4000);
        kinds.forEach((k) => addEventListener(k, stop, { passive: true }));
        ro.observe(document.body);
        return stop;
    }, []);
}
