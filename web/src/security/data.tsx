// The Security section's data and everything that changes it. A change shows at once and is saved behind it, one save at a time for
// each thing, in the order made; a save that fails puts the page back to what the server has and says so.
import { useMemo } from "react";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api, type SecOverview, type SecStepView } from "../api";
import { dismissToast, toast } from "../components/toasts";
import { byteOf, guideOf, levelOf, mastered, tone, type Guide, type Model, type Step } from "./model";
import { dropDraft } from "./drafts";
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
    const q = useQuery({ queryKey: KEY, queryFn: api.security, staleTime: 5 * 60_000 });
    const model = useMemo(() => (q.data ? modelOf(q.data) : undefined), [q.data]);
    return { model, failed: q.isError && !q.data, retry: () => void q.refetch() };
}

export const useStep = (id: string) => useQuery({ queryKey: stepKey(id), queryFn: () => api.securityStep(id), staleTime: 60_000, retry: false });
export const useLesson = (id: string) => useQuery({ queryKey: ["security-lesson", id], queryFn: () => api.securityLesson(id), staleTime: Infinity, retry: false });
/** How many steps are solved, for the header: a few bytes instead of the whole guide. */
export const useSecurityCount = () => useQuery({ queryKey: COUNT, queryFn: api.securityCount, staleTime: 60_000 });

const queues = new Map<string, Promise<unknown>>();
/** Runs `job` after the earlier saves of the same thing. */
function queued<T>(key: string, job: () => Promise<T>): Promise<T> {
    const next = (queues.get(key) ?? Promise.resolve()).then(job, job);
    queues.set(key, next.catch(() => undefined));
    return next;
}

function patch(qc: QueryClient, change: (p: SecOverview["progress"]) => SecOverview["progress"]) {
    qc.setQueryData<SecOverview>(KEY, (o) => o && { ...o, progress: change(o.progress) });
}

/** The steps whose solved mark is on its way, and the message last shown for a step. */
const saving = new Set<string>();
const said = new Map<string, number>();

const toggled = <T,>(list: T[], item: T, on: boolean) => (on ? [...new Set([...list, item])] : list.filter((x) => x !== item));

export function useProgress() {
    const qc = useQueryClient();
    return useMemo(() => {
        const failed = (ids: string[]) => {
            toast("er", "That was not saved", "The page shows what the server has. Try again in a moment.");
            void qc.invalidateQueries({ queryKey: KEY });
            void qc.invalidateQueries({ queryKey: COUNT });
            for (const id of ids) void qc.invalidateQueries({ queryKey: stepKey(id) });
        };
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
                    void qc.invalidateQueries({ queryKey: COUNT });
                    return true;
                },
                () => {
                    failed([id]);
                    return false;
                },
            );
        };
        return {
            /** Marks a step solved or not. Once it is saved, a message says so, with an Undo: one message for each step, the newest.
             *  A second press while the first is being saved (a double click) does nothing. */
            async solve(s: Step, on: boolean) {
                if (saving.has(s.id)) return;
                saving.add(s.id);
                const old = said.get(s.id);
                if (old !== undefined) dismissToast(old);
                const ok = await mark(s.id, on).finally(() => saving.delete(s.id));
                if (!ok) return;
                const o = qc.getQueryData<SecOverview>(KEY);
                const m = o && modelOf(o);
                const at = m && levelOf(m, m.step.get(s.id)!);
                const level = on && s.priority === "must" && at && mastered(m, at) && at.number;
                const what = s.own ? (on ? "stand-in done" : "marked not done") : on ? "solved" : "marked unsolved";
                // the byte lights up in the message too, because on a long page the one that changed may be out of sight
                const byte = on ? <i className="hx-b hx-lit" style={tone(s.topic)} aria-hidden="true"><Digits code={byteOf(s)} lit from={false} /></i> : undefined;
                const id = toast(on ? "ok" : "in", level ? `Level ${level} must-learns done` : `${s.title} ${what}`, undefined, { label: "Undo", run: () => void mark(s.id, !on) }, undefined, byte);
                said.set(s.id, id);
            },
            read(id: string, on: boolean) {
                patch(qc, (p) => ({ ...p, read: toggled(p.read, id, on) }));
                void queued(`lesson ${id}`, () => api.saveSecurityLesson(id, on)).catch(() => failed([]));
            },
            pass(level: number, on: boolean) {
                patch(qc, (p) => ({ ...p, passed: toggled(p.passed, level, on) }));
                void queued(`check ${level}`, () => api.saveSecurityCheck(level, on)).catch(() => failed([]));
            },
            tasks(id: string, tasks: boolean[]) {
                qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, tasks } });
                void queued(`step ${id}`, () => api.saveSecurityStep(id, { tasks })).catch(() => failed([id]));
            },
            /** Saves a note; resolves to whether it was saved. The text stays on the page either way. */
            note(id: string, note: string): Promise<boolean> {
                return queued(`step ${id}`, () => api.saveSecurityStep(id, { note })).then(
                    () => {
                        qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, note } });
                        dropDraft(id, note);
                        return true;
                    },
                    () => false,
                );
            },
        };
    }, [qc]);
}
