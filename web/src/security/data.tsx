// The Security section's data and everything that changes it. A change shows at once and is saved behind it, one save at a time for
// each thing, in the order made; a save that fails puts the page back to what the server has and says so.
import { Fragment, useEffect, useMemo } from "react";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ApiError, api, type SecOverview, type SecStepView } from "../api";
import { dismissToast, notice, toast, updateToast } from "../components/toasts";
import { markUndone } from "../connection";
import { byteOf, guideOf, learned, levelOf, mastered, named, standIn, tone, type Guide, type Model, type Step } from "./model";
import { dropDraft, withDraft } from "./drafts";
import { Digits } from "./digits";
import { uncover } from "./sight";

const KEY = ["security"];
const stepKey = (id: string) => ["security-step", id];
const COUNT = ["security-count"];

// the guide is indexed once, however many pages and headers ask for it
const guides = new WeakMap<SecOverview["groups"], Guide>();
function modelOf(o: SecOverview): Model {
    let g = guides.get(o.groups);
    if (!g) guides.set(o.groups, (g = guideOf(o)));
    return { ...g, solved: new Set(Object.keys(o.progress.solved)), notes: new Map(Object.entries(o.progress.notes)), read: new Set(o.progress.read), passed: new Set(o.progress.passed) };
}

export function useSecurity() {
    const qc = useQueryClient();
    const q = useQuery({ queryKey: KEY, queryFn: api.security, staleTime: 5 * 60_000 });
    const model = useMemo(() => (q.data ? modelOf(q.data) : undefined), [q.data]);
    return { model, failed: q.data ? null : q.error, retry: () => restart(qc, KEY) };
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
export const lessonKey = (id: string) => ["security-lesson", id];
export const useLesson = (id: string) => useQuery({ queryKey: lessonKey(id), queryFn: () => api.securityLesson(id), staleTime: Infinity, retry: false });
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

/** What is taking long to save, by what it is, and the one message about it. The page shows a change before the server has it, so a
 *  slow connection must not make it look finished. */
const slow = new Map<string, string>();
let telling: number | undefined;
function tell() {
    if (!slow.size) {
        if (telling !== undefined) dismissToast(telling);
        telling = undefined;
        return;
    }
    const text = slow.size > 1 ? `${slow.size} changes` : [...slow.values()][0]!;
    if (telling === undefined) telling = notice("Saving…", text);
    else updateToast(telling, { text });
}

/** What the server had before a change that is still being saved, and how many such changes there are to the same thing. */
const before = new Map<string, { was: unknown; left: number }>();
/** Shows a change at once and saves it. When it can't be saved, what the server has is shown again, also without a connection to ask it.
 *  `what` is its name, for when that takes long. Resolves to whether it was saved. */
function change<V>(key: string, what: string, queue: string, now: V, next: V, show: (v: V) => void, save: () => Promise<unknown>): Promise<boolean> {
    const b = before.get(key) ?? { was: now, left: 0 };
    before.set(key, b);
    b.left++;
    show(next);
    const late = setTimeout(() => (slow.set(key, what), tell()), 2000);
    return queued(queue, save).then(
        () => ((b.was = next), true),
        () => false,
    ).then((ok) => {
        clearTimeout(late);
        if (b.left === 1 && slow.delete(key)) tell();
        if (--b.left) return ok; // a later change is on its way, and what it says is shown
        before.delete(key);
        if (!ok) show(b.was as V);
        return ok;
    });
}

const toggled = <T,>(list: T[], item: T, on: boolean) => (on ? [...new Set([...list, item])] : list.filter((x) => x !== item));

export function useProgress() {
    const qc = useQueryClient();
    return useMemo(() => {
        const failed = (key: string, what: string, again: () => void, ids: string[] = []) => {
            saved(key);
            markUndone();
            unsaved.set(key, toast("er", "Not saved", what, { label: "Try again", run: again }, <span className="hx-tl">It is back to how it was.</span>));
            void qc.invalidateQueries({ queryKey: KEY });
            void qc.invalidateQueries({ queryKey: COUNT });
            for (const id of ids) void qc.invalidateQueries({ queryKey: stepKey(id) });
        };
        const titled = (id: string) => qc.getQueryData<SecStepView>(stepKey(id))?.step.title ?? (qc.getQueryData<SecOverview>(KEY)?.groups.flatMap((g) => g.steps).find((s) => s.id === id)?.title || "That");
        /** Shows the change at once. Resolves to whether the server took it. */
        const mark = async (id: string, on: boolean, again: () => void = () => void mark(id, on)): Promise<boolean> => {
            const key = `step ${id}`;
            const was = qc.getQueryData<SecOverview>(KEY)?.progress.solved[id] ?? null;
            const show = (at: string | null) => {
                patch(qc, (p) => {
                    const solved = { ...p.solved };
                    if (at) solved[id] = at;
                    else delete solved[id];
                    return { ...p, solved };
                });
                qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, solved_at: at } });
            };
            const ok = await change(key, titled(id), key, was, on ? (was ?? new Date().toISOString()) : null, show, () => api.saveSecurityStep(id, { solved: on }));
            if (ok) {
                saved(key);
                void qc.invalidateQueries({ queryKey: COUNT });
            } else failed(key, titled(id), again, [id]);
            return ok;
        };
        const act = {
            /** Marks a step solved or not. Once it is saved, a message says so, with an Undo. There is one such message at a time, for the newest.
             *  The second press of a double click does nothing. A later one counts, also while the first is still being saved: then only
             *  the last is spoken of. */
            async solve(s: Step, on: boolean) {
                const last = pressed.get(s.id);
                if (last && Date.now() - last.at < 500) return;
                const mine = { at: Date.now(), times: (last?.times ?? 0) + 1 };
                pressed.set(s.id, mine);
                const ok = await mark(s.id, on, () => void act.solve(s, on));
                // after a failed save the next press is a new try, however soon it comes
                if (!ok && pressed.get(s.id) === mine) pressed.delete(s.id);
                if (!ok || pressed.get(s.id) !== mine) return;
                const o = qc.getQueryData<SecOverview>(KEY);
                const m = o && modelOf(o);
                const at = m && levelOf(m, m.step.get(s.id)!);
                const level = on && s.priority === "must" && at && mastered(m, at) && at.number;
                // the last must-learn of a skill, and the skills that were waiting for it
                const skill = on && s.priority === "must" ? m?.step.get(s.id)?.skill : undefined;
                const done = m && skill && skill.kind !== "list" && skill.once.some((x) => x.id === s.id) && learned(m, skill) ? skill : undefined;
                const ready = done ? done.opens.flatMap((k) => m!.skill.get(k) ?? []).filter((k) => !learned(m!, k) && k.needs.every((n) => mastered(m!, m!.skill.get(n)!))) : [];
                const opens = ready.length > 0 && <span className="hx-opn">Opens the way to {ready.slice(0, 2).map((k, i) => <Fragment key={k.id}>{i > 0 && (ready.length > 2 ? ", " : " and ")}<Link to="/security/skills/$id" params={{ id: k.id }} onClick={() => dismissToast(id)}>{k.name}</Link></Fragment>)}{ready.length > 2 && ` and ${ready.length - 2} more`}</span>;
                // the state is a label of its own: many titles hold a colon or end in a verb
                const what = s.own ? (on ? (standIn(s) ? "Stand-in done" : "Done") : "Marked not done") : on ? "Solved" : "Marked unsolved";
                // the byte lights up in the message too, because on a long page the one that changed may be out of sight
                const byte = on ? <i className="hx-b hx-lit" style={tone(s.topic)} aria-hidden="true"><Digits code={byteOf(s)} lit from={false} /></i> : undefined;
                const showing = said && Date.now() < said.until ? said : undefined;
                if (showing) dismissToast(showing.id);
                const steps = new Set(showing?.steps);
                if (on) steps.add(s.id);
                else steps.delete(s.id);
                // where else it is ticked now
                const roles = on ? (m?.inRoles.get(s.id) ?? []) : [];
                const shared = roles.length > 1 ? `Ticked in ${roles.length} tracks${matchMedia("(max-width:720px)").matches ? "" : `: ${named(roles)}`}` : undefined;
                const more = on && steps.size > 1 ? `${steps.size} solved just now` : shared;
                const id = toast(on ? "ok" : "in", level ? `Level ${level} must-learns done` : done ? "Skill learned" : what, done ? done.name : s.title, { label: on && steps.size > 1 ? `Undo all ${steps.size}` : "Undo", run: () => { said = undefined; for (const x of on ? steps : [s.id]) void mark(x, !on); } }, opens || (more && !done ? <span className="hx-tl">{more}</span> : undefined), byte);
                said = { id, until: Date.now() + 9000, steps };
                requestAnimationFrame(() => uncover(id));
            },
            read(id: string, on: boolean) {
                const key = `lesson ${id}`;
                const what = qc.getQueryData<SecOverview>(KEY)?.lessons.find((l) => l.id === id)?.title ?? "That";
                void change(key, what, key, qc.getQueryData<SecOverview>(KEY)?.progress.read.includes(id) ?? !on, on, (v) => patch(qc, (p) => ({ ...p, read: toggled(p.read, id, v) })), () => api.saveSecurityLesson(id, on)).then((ok) => ok ? saved(key) : failed(key, what, () => act.read(id, on)));
            },
            pass(level: number, on: boolean) {
                const key = `check ${level}`;
                const what = `The check before level ${level}`;
                void change(key, what, key, qc.getQueryData<SecOverview>(KEY)?.progress.passed.includes(level) ?? !on, on, (v) => patch(qc, (p) => ({ ...p, passed: toggled(p.passed, level, v) })), () => api.saveSecurityCheck(level, on)).then((ok) => ok ? saved(key) : failed(key, what, () => act.pass(level, on)));
            },
            /** Ticks one task. `tasks` is how all of them look afterwards. */
            task(id: string, at: number, tasks: boolean[]) {
                const key = `task ${at} ${id}`;
                const show = (on: boolean) => qc.setQueryData<SecStepView>(stepKey(id), (v) => v && { ...v, state: { ...v.state, tasks: tasks.map((t, i) => (i === at ? on : (v.state.tasks[i] ?? t))) } });
                void change(key, `Task ${at + 1}`, `step ${id}`, !tasks[at], tasks[at]!, show, () => api.saveSecurityStep(id, { task: { at, done: tasks[at]! } })).then((ok) => ok ? saved(key) : failed(key, `Task ${at + 1}`, () => act.task(id, at, tasks), [id]));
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
                    // the lists find it from now on
                    patch(qc, (p) => {
                        const { [id]: _, ...notes } = p.notes;
                        return { ...p, notes: now.trim() ? { ...notes, [id]: now } : notes };
                    });
                    dropDraft(id, note);
                    return now;
                } catch {
                    return undefined;
                }
            },
        };
        return act;
    }, [qc]);
}
