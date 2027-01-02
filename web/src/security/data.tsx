// The Security section's data and everything that changes it. A change shows at once and is saved behind it, one save at a time for
// each thing, in the order made; a save that fails puts the page back to what the server has and says so.
import { useEffect, useMemo } from "react";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { ApiError, api, type SecOverview, type SecStepView } from "../api";
import { dismissToast, toast } from "../components/toasts";
import { byteOf, guideOf, levelOf, mastered, tone, type Guide, type Model, type Step } from "./model";
import { dropDraft, withDraft } from "./drafts";
import { Digits } from "./digits";

const KEY = ["security"];
const stepKey = (id: string) => ["security-step", id];
const COUNT = ["security-count"];

// the guide is indexed once, however many pages and headers ask for it
const guides = new WeakMap<SecOverview["groups"], Guide>();
function modelOf(o: SecOverview): Model {
    let g = guides.get(o.groups);
    if (!g) guides.set(o.groups, (g = guideOf(o)));
    return { ...g, solved: new Set(Object.keys(o.progress.solved)), read: new Set(o.progress.read), passed: new Set(o.progress.passed) };
}

export function useSecurity() {
    const qc = useQueryClient();
    const q = useQuery({ queryKey: KEY, queryFn: api.security, staleTime: 5 * 60_000 });
    const model = useMemo(() => (q.data ? modelOf(q.data) : undefined), [q.data]);
    return { model, failed: q.isError && !q.data, retry: () => restart(qc, KEY) };
}

/** Loads again at once, also while an earlier try is waiting for its next turn. */
export const restart = (qc: QueryClient, key: readonly unknown[]) => void qc.cancelQueries({ queryKey: key }).then(() => qc.refetchQueries({ queryKey: key }));

export const stepQuery = (id: string) => ({
    queryKey: stepKey(id),
    queryFn: () => settled(() => api.securityStep(id)),
    staleTime: 5_000,
    retry: false,
});
export const useStep = (id: string) => useQuery(stepQuery(id));
export const useLesson = (id: string) => useQuery({ queryKey: ["security-lesson", id], queryFn: () => api.securityLesson(id), staleTime: Infinity, retry: false });
/** How many steps are solved, for the header: a few bytes instead of the whole guide. */
export const useSecurityCount = () => useQuery({ queryKey: COUNT, queryFn: api.securityCount, staleTime: 60_000 });

const queues = new Map<string, Promise<unknown>>();
/** Counts what was changed on this page. */
let edits = 0;
/** Asks the server once every save has reached it, and again when something was changed meanwhile: an older answer would undo it here. */
async function settled<T>(ask: () => Promise<T>): Promise<T> {
    for (;;) {
        await Promise.all(queues.values());
        const before = edits;
        const answer = await ask();
        if (before === edits) return answer;
    }
}

let asked = 0;
/** On opening a page and on coming back to it: shows what another tab or device marked since. */
export function useFreshMarks() {
    const qc = useQueryClient();
    useEffect(() => {
        const look = () => {
            if (!document.hidden) void qc.refetchQueries({ queryKey: ["security-step"], type: "active", stale: true });
            const loaded = qc.getQueryState(KEY)?.dataUpdatedAt ?? 0;
            if (document.hidden || !loaded || Date.now() - Math.max(asked, loaded) < 5_000) return;
            asked = Date.now();
            void settled(api.securityProgress).then((now) => patch(qc, (p) => (JSON.stringify(p) === JSON.stringify(now) ? p : now)), () => undefined);
        };
        look();
        addEventListener("focus", look);
        document.addEventListener("visibilitychange", look);
        return () => {
            removeEventListener("focus", look);
            document.removeEventListener("visibilitychange", look);
        };
    }, [qc]);
}

/** Runs `job` after the earlier saves of the same thing. */
function queued<T>(key: string, job: () => Promise<T>): Promise<T> {
    edits++;
    const next = (queues.get(key) ?? Promise.resolve()).then(job, job);
    queues.set(key, next.catch(() => undefined));
    return next;
}

function patch(qc: QueryClient, change: (p: SecOverview["progress"]) => SecOverview["progress"]) {
    qc.setQueryData<SecOverview>(KEY, (o) => o && { ...o, progress: change(o.progress) });
}

/** When a step's box was last pressed, how often, and the message last shown for it. */
const pressed = new Map<string, { at: number; times: number }>();
/** The one message about solving that is showing, and what was solved while it was. */
let said: { id: number; until: number; steps: Set<string> } | undefined;

/** The messages that something was not saved, by what it was: they go once it is. */
const unsaved = new Map<string, number>();
function saved(key: string) {
    const id = unsaved.get(key);
    if (id !== undefined) dismissToast(id);
    unsaved.delete(key);
}

const toggled = <T,>(list: T[], item: T, on: boolean) => (on ? [...new Set([...list, item])] : list.filter((x) => x !== item));

export function useProgress() {
    const qc = useQueryClient();
    return useMemo(() => {
        const failed = (key: string, what: string, ids: string[] = []) => {
            saved(key);
            unsaved.set(key, toast("er", `${what} was not saved`, "The page shows what the server has. Try again in a moment."));
            void qc.invalidateQueries({ queryKey: KEY });
            void qc.invalidateQueries({ queryKey: COUNT });
            for (const id of ids) void qc.invalidateQueries({ queryKey: stepKey(id) });
        };
        const titled = (id: string) => qc.getQueryData<SecStepView>(stepKey(id))?.step.title ?? (qc.getQueryData<SecOverview>(KEY)?.groups.flatMap((g) => g.steps).find((s) => s.id === id)?.title || "That");
        /** Shows the change at once. Resolves to whether the server took it. */
        const mark = (id: string, on: boolean): Promise<boolean> => {
            const at = new Date().toISOString();
            patch(qc, (p) => {
                const solved = { ...p.solved };
                if (on) solved[id] ??= at;
                else delete solved[id];
                return { ...p, solved };
            });
            qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, solved_at: on ? (v.state.solved_at ?? at) : null } });
            return queued(`step ${id}`, () => api.saveSecurityStep(id, { solved: on })).then(
                () => {
                    saved(`step ${id}`);
                    void qc.invalidateQueries({ queryKey: COUNT });
                    return true;
                },
                () => {
                    failed(`step ${id}`, titled(id), [id]);
                    return false;
                },
            );
        };
        return {
            /** Marks a step solved or not. Once it is saved, a message says so, with an Undo. There is one such message at a time, for the newest.
             *  The second press of a double click does nothing. A later one counts, also while the first is still being saved: then only
             *  the last is spoken of. */
            async solve(s: Step, on: boolean) {
                const last = pressed.get(s.id);
                if (last && Date.now() - last.at < 500) return;
                const mine = { at: Date.now(), times: (last?.times ?? 0) + 1 };
                pressed.set(s.id, mine);
                const ok = await mark(s.id, on);
                // after a failed save the next press is a new try, however soon it comes
                if (!ok && pressed.get(s.id) === mine) pressed.delete(s.id);
                if (!ok || pressed.get(s.id) !== mine) return;
                const o = qc.getQueryData<SecOverview>(KEY);
                const m = o && modelOf(o);
                const at = m && levelOf(m, m.step.get(s.id)!);
                const level = on && s.priority === "must" && at && mastered(m, at) && at.number;
                const what = s.own ? (on ? "stand-in done" : "marked not done") : on ? "solved" : "marked unsolved";
                // the byte lights up in the message too, because on a long page the one that changed may be out of sight
                const byte = on ? <i className="hx-b hx-lit" style={tone(s.topic)} aria-hidden="true"><Digits code={byteOf(s)} lit from={false} /></i> : undefined;
                const showing = said && Date.now() < said.until ? said : undefined;
                if (showing) dismissToast(showing.id);
                const steps = new Set(showing?.steps);
                if (on) steps.add(s.id);
                else steps.delete(s.id);
                const id = toast(on ? "ok" : "in", level ? `Level ${level} must-learns done` : `${s.title} ${what}`, on && steps.size > 1 ? `${steps.size} solved just now` : undefined, { label: "Undo", run: () => void mark(s.id, !on) }, undefined, byte);
                said = { id, until: Date.now() + 9000, steps };
            },
            read(id: string, on: boolean) {
                patch(qc, (p) => ({ ...p, read: toggled(p.read, id, on) }));
                const key = `lesson ${id}`;
                void queued(key, () => api.saveSecurityLesson(id, on)).then(() => saved(key), () => failed(key, qc.getQueryData<SecOverview>(KEY)?.lessons.find((l) => l.id === id)?.title ?? "That"));
            },
            pass(level: number, on: boolean) {
                patch(qc, (p) => ({ ...p, passed: toggled(p.passed, level, on) }));
                const key = `check ${level}`;
                void queued(key, () => api.saveSecurityCheck(level, on)).then(() => saved(key), () => failed(key, `The check before level ${level}`));
            },
            /** Ticks one task. `tasks` is how all of them look afterwards. */
            task(id: string, at: number, tasks: boolean[]) {
                qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, tasks } });
                const key = `task ${at} ${id}`;
                void queued(`step ${id}`, () => api.saveSecurityStep(id, { task: { at, done: tasks[at]! } })).then(() => saved(key), () => failed(key, `Task ${at + 1}`, [id]));
            },
            /** Saves a note that was written from `from`. Resolves to the note the server has now, or to nothing when it was not saved; the
             *  text stays on the page either way. When another tab or device changed it meanwhile, both texts are kept. */
            async note(id: string, note: string, from: string): Promise<string | undefined> {
                const save = (text: string, was: string) => queued(`step ${id}`, () => api.saveSecurityStep(id, { note: text, note_from: was }));
                try {
                    let now = note;
                    await save(note, from).catch(async (e: unknown) => {
                        if (!(e instanceof ApiError) || e.code !== "changed") throw e;
                        const theirs = (await api.securityStep(id)).state.note;
                        now = withDraft(theirs, { text: note, from });
                        await save(now, theirs);
                    });
                    qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, note: now } });
                    dropDraft(id, note);
                    return now;
                } catch {
                    return undefined;
                }
            },
        };
    }, [qc]);
}
