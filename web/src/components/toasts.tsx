// The mockup's toast stack (docs/mockups/course-motion.html, ".tstack" / ".tt"): a card slides in at the top right, a line runs down along its
// bottom edge for how long it stays, and it can be closed. `toast()` can be called from anywhere.

import { useEffect, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";

export type ToastKind = "ok" | "in" | "er";
export interface ToastItem {
    id: number;
    kind: ToastKind;
    title: string;
    text?: string;
    action?: { label: string; run: () => void };
    /** More inside the toast: a link, a few choices. It can be set later with `updateToast`. */
    extra?: ReactNode;
    /** Drawn in place of the kind's own mark. */
    icon?: ReactNode;
    /** What had the focus when it was shown: the focus goes back there when the toast closes with the focus in it. */
    from?: Element | null;
    leaving?: boolean;
    /** It stays until `dismissToast`, so no line runs down. */
    stays?: boolean;
}

/** What was said, newest first, kept in this browser so the notification panel can show it after the toast is gone. */
export interface Note {
    id: number;
    kind: ToastKind;
    title: string;
    text?: string;
    at: number;
}
const NOTES = "anneal:notes";
const readNotes = (): Note[] => {
    try {
        return JSON.parse(localStorage.getItem(NOTES) ?? "[]") as Note[];
    } catch {
        return [];
    }
};
let notes: Note[] = readNotes();
const noteListeners = new Set<() => void>();
const saveNotes = () => {
    try {
        localStorage.setItem(NOTES, JSON.stringify(notes));
    } catch {
        // not remembered; the panel still shows this visit's
    }
    noteListeners.forEach((l) => l());
};
/** Adds a line to the notification panel without showing a toast. */
export function record(kind: ToastKind, title: string, text?: string) {
    notes = [{ id: Date.now() + Math.random(), kind, title, text, at: Date.now() }, ...notes].slice(0, 30);
    saveNotes();
}
export function clearNotes() {
    notes = [];
    saveNotes();
}
export function useNotes(): Note[] {
    return useSyncExternalStore(
        (l) => {
            noteListeners.add(l);
            return () => noteListeners.delete(l);
        },
        () => notes,
    );
}

let items: ToastItem[] = [];
let next = 1;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
/** With something to press in it. */
const LONG = 9000;
const ICON: Record<ToastKind, string> = { ok: "✓", in: "i", er: "×" };

/** How long each toast still has, and since when its time runs. It stops while the pointer or the keyboard is on the toast. */
const clocks = new Map<number, { left: number; since: number; timer: ReturnType<typeof setTimeout> | undefined }>();
function run(id: number, left: number) {
    clocks.set(id, { left, since: Date.now(), timer: setTimeout(() => remove(id), left) });
}
function hold(id: number) {
    const c = clocks.get(id);
    if (!c?.timer) return;
    clearTimeout(c.timer);
    clocks.set(id, { left: Math.max(0, c.left - (Date.now() - c.since)), since: 0, timer: undefined });
}
/** At least long enough to see that it is about to go. */
function letGo(id: number) {
    const c = clocks.get(id);
    if (c && !c.timer) run(id, Math.max(c.left, 1500));
}
const mouse = () => matchMedia("(hover:hover)").matches;

function remove(id: number) {
    clearTimeout(clocks.get(id)?.timer);
    clocks.delete(id);
    const held = document.activeElement;
    const from = items.find((t) => t.id === id)?.from;
    if (held?.closest(`[data-toast="${id}"]`) && from instanceof HTMLElement && from.isConnected) from.focus({ preventScroll: !held.matches(":focus-visible") });
    items = items.map((t) => (t.id === id ? { ...t, leaving: true } : t));
    emit();
    setTimeout(() => {
        items = items.filter((t) => t.id !== id);
        emit();
    }, 300);
}

/** Shows a toast. It stays four seconds (longer with an action or extra content), unless it is closed first. Returns its id. */
export function toast(kind: ToastKind, title: string, text?: string, action?: ToastItem["action"], extra?: ReactNode, icon?: ReactNode) {
    const id = next++;
    record(kind, title, text);
    items = [...items.slice(-3), { id, kind, title, text, action, extra, icon, from: document.activeElement }];
    emit();
    run(id, action || extra ? LONG : 4000);
    return id;
}

/** Shows that something is going on. It stays until `dismissToast`, and the notification panel doesn't keep it. */
export function notice(title: string, text: string) {
    const id = next++;
    items = [...items.slice(-3), { id, kind: "in", title, text, stays: true, from: document.activeElement }];
    emit();
    return id;
}

/** Changes a toast that is still showing (the next problem, once it is known). */
export function updateToast(id: number, patch: Partial<Pick<ToastItem, "extra" | "text" | "action">>) {
    if (!items.some((t) => t.id === id)) return;
    items = items.map((t) => (t.id === id ? { ...t, ...patch } : t));
    emit();
}

/** Closes a toast. */
export function dismissToast(id: number) {
    remove(id);
}

/** Mounted once, near the root of the app. */
export function ToastHost() {
    const list = useSyncExternalStore(
        (cb) => (listeners.add(cb), () => listeners.delete(cb)),
        () => items,
    );
    useEffect(() => () => void (items = []), []);
    return (
        <div className="k-root">
            <div className="k-tstack" role="region" aria-label="Notifications" aria-live="polite">
                {list.map((t) => (
                    <div key={t.id} data-toast={t.id} className={`k-tt k-${t.kind}${t.leaving ? " k-out" : ""}${t.stays ? " k-stays" : ""}${(t.action?.label.length ?? 0) > 6 ? " k-long" : ""}`} role="status" style={t.action || t.extra ? ({ "--stay": `${LONG}ms` } as CSSProperties) : undefined} 
                        onPointerEnter={() => mouse() && hold(t.id)}
                        onPointerLeave={(e) => !e.currentTarget.contains(document.activeElement) && letGo(t.id)}
                        onFocus={() => hold(t.id)}
                        onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && !(mouse() && e.currentTarget.matches(":hover")) && letGo(t.id)}
                    >
                        {t.icon ?? <span className="k-i" aria-hidden="true">{ICON[t.kind]}</span>}
                        <div>
                            <b>{t.title}</b>
                            {t.text && <span>{t.text}</span>}
                            {t.extra}
                            {t.action && (
                                <button className="k-tact" onClick={() => (t.action?.run(), remove(t.id))}>
                                    {t.action.label}
                                </button>
                            )}
                        </div>
                        <button className="k-q" aria-label="Dismiss" onClick={() => remove(t.id)}>
                            ×
                        </button>
                    </div>
                ))}
            </div>
        </div>
    );
}
