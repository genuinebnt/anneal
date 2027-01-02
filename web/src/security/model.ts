// The Security section in memory (docs/SECURITY.md): the guide as the API sends it, indexed, with what is solved, and the few rules the
// pages share. A step is a byte: its first hex digit is the topic, its second the difficulty.
import type { SecGroup, SecLessonRow, SecOverview, SecPriority, SecRole, SecRoute, SecSkill, SecStep, SecStepFull } from "../api";

export interface Step extends SecStep {
    /** Where it comes from: a level, a track, a library or a contest. */
    group: Group;
    /** The level of the path it is on, if it is. */
    level: number | undefined;
    skill: Skill | undefined;
    /** What a search looks in, best place first: the title; what it teaches and is; its topic and where it belongs. */
    hay: [string, string, string];
}
export interface Group extends Omit<SecGroup, "steps"> {
    /** A level's are its walk, which borrows from every other group, and then its own. */
    steps: Step[];
    /** How many of a level's steps are the walk. */
    walk: number;
}
export interface Skill extends Omit<SecSkill, "steps"> {
    steps: Step[];
    /** Without the repeats of a task that is met elsewhere: what is counted. */
    once: Step[];
    /** The level of the path that first asks for it, which is where it starts; the guide's own level for a skill the path never asks for. */
    level: number;
    /** The skills that need this one. */
    opens: string[];
}
/** Why a step is in a track by job: it counts, it is more of the same, or a later one needs it. */
export type Mark = "core" | "extra" | "first";
export const MARK: Record<Mark, string> = { core: "Core", extra: "Extra", first: "Groundwork" };
/** A track by job. The steps are the guide's own, so one that is solved is solved in every track that holds it. */
export interface Role extends SecRole {
    /** In the order of its page. */
    steps: Step[];
    /** Without the extras: what the track counts. */
    core: Step[];
    mark: Map<string, Mark>;
    /** What it is made of: its counted steps by topic, the largest part first. */
    mix: [topic: number, steps: Step[]][];
}
/** What never changes while the page is open. */
export interface Guide {
    topics: string[];
    groups: Group[];
    steps: Step[];
    step: Map<string, Step>;
    group: Map<string, Group>;
    /** Topic by topic. */
    skills: Skill[];
    skill: Map<string, Skill>;
    /** In the order of the lessons page. */
    lessons: SecLessonRow[];
    lesson: Map<string, SecLessonRow>;
    routes: Record<string, SecRoute>;
    roles: Role[];
    /** The tracks by job a step is in. */
    inRoles: Map<string, Role[]>;
    path: SecOverview["path"];
    /** What the challenges are written in, with how many there are, the most first. */
    languages: [name: string, n: number][];
}
export interface Model extends Guide {
    solved: Set<string>;
    /** Your own notes, by step. */
    notes: Map<string, string>;
    read: Set<string>;
    passed: Set<number>;
}

export const DIFFICULTY = ["", "Very easy", "Easy", "Medium", "Hard", "Very hard"];
export const PRIORITY: Record<SecPriority, string> = { must: "Must learn", practice: "Practice", optional: "Optional" };
export const PLATFORM: Record<string, string> = {
    lin64: "Linux x64", lin32: "Linux x86", linux: "Linux", win: "Windows", winold: "Windows XP to 11", winlin: "Windows and Linux", winkern: "Windows kernel", kern: "Linux kernel", macho: "macOS",
    arm32: "ARM32", arm64: "ARM64", multi: "Several processors", web: "Browser", py: "Python", fw: "Firmware", mal: "Malware lab", any: "Any system", read: "Reading",
};
/** What a challenge gives to reversing; "Core" is what a track by job calls a step that counts. */
export const RELEVANCE = { core: "Directly", support: "Indirectly", separate: "No, a separate skill" };
/** Challenges whose full version is still to come and whose exercise is on their page. */
const HERE: readonly string[] = ["hello", "threechips"];
/** What there is to do for now is another challenge that stands in for it. */
export const standIn = (s: { id: string; own: boolean }) => s.own && !HERE.includes(s.id);
/** The libraries by what they are, in the order of the tracks page. One that is in no list is a book when it goes chapter by chapter, and else a topic. */
const SHELVES: [name: string, ids: string][] = [
    ["Practice sites and contests", "247ctf cm codeengn college cryptohack cryptopals ctflearn expedu flareon hacker101 hackucf htb kdojo linked microcorruption mtwister otw pico picoctf picofor pro pwn pwnkr pwntw pwnxyz reversingkr ringzer0 rootme rop tuts4you w3challs web webhackingkr wechall"],
    ["Courses", "lo pmat portswigger pwncollege rpisec z2a"],
    ["Cases to investigate", "cyberdef dfircases hackropole pcaps sherlocks"],
    ["Books", "amf apt avhh cano evasive ghidra grayhat idabook lma pba pma rebooks rkarsenal rkb rksubvert taomm wininternals wkp wsi"],
    ["By topic", ""],
];
export function libraries(m: Model): [name: string, groups: Group[]][] {
    const on = (g: Group) => SHELVES.find(([, ids]) => ids.split(" ").includes(g.id.replace("lib-", "")))?.[0] ?? (g.name.includes("chapter by chapter") ? "Books" : "By topic");
    /** The ones to go on with first, and those that are finished last. */
    const begun = (g: Group) => {
        const all = listed(m, g);
        const n = done(m, all);
        return n === all.length ? -1 : Number(n > 0);
    };
    const all = ofKind(m, "library").sort((a, b) => begun(b) - begun(a) || a.name.replace(/^The /, "").localeCompare(b.name.replace(/^The /, ""), "en", { sensitivity: "base" }));
    return SHELVES.map(([name]): [string, Group[]] => [name, all.filter((g) => on(g) === name)]).filter(([, l]) => l.length);
}

export const platformOf = (s: SecStep) => PLATFORM[s.platform] ?? s.platform;
export const subjectOf = (l: SecLessonRow) => l.topic.split(" / ")[0]!;
/** A long topic name in two: what a tight row shows of it, and the rest. */
export const split = (name: string): [string, string] => (name.length > 14 && name.includes(" and ") ? [name.slice(0, name.indexOf(" and ")), name.slice(name.indexOf(" and "))] : [name, ""]);
/** The topic a subject of the lessons is, -1 for Setup and Lectures. */
export const topicOf = (topics: string[], subject: string) => topics.findIndex((t) => t === subject || t.startsWith(`${subject} and `));
/** `t-gdb` is 12: topic 1, difficulty 2. */
export const byteOf = (s: SecStep) => `${s.topic.toString(16)}${s.difficulty}`;
/** The topic's colour, as the style that sets `--t`. */
export const tone = (topic: number) => ({ "--t": `var(--tp${topic})` }) as React.CSSProperties;
/** A name as a heading; not for names like b01lers. */
export const capital = (s: string) => (/^[a-z]\w*[\dA-Z]/.test(s) ? s : s.charAt(0).toUpperCase() + s.slice(1));
/** The site an address is on. */
export const host = (url: string) => (URL.canParse(url) ? new URL(url).hostname.replace(/^www\./, "") : "");
export const count = (n: number) => n.toLocaleString("en");

export function guideOf(o: SecOverview): Guide {
    const step = new Map<string, Step>();
    const group = new Map<string, Group>();
    const skill = new Map<string, Skill>();
    const of = new Map<string, Skill>();
    // the guide's own name for the sets that fit nowhere else
    const topics = o.topics.map((t) => (t === "Full CTF sets" ? "Side skills" : t));
    for (const k of o.skills) {
        const K: Skill = { ...k, steps: [], once: [], opens: [] };
        skill.set(k.id, K);
        k.steps.forEach((id) => of.set(id, K));
    }
    for (const k of skill.values()) k.needs.forEach((n) => skill.get(n)?.opens.push(k.id));
    for (const g of o.groups) {
        const G: Group = { ...g, steps: [], walk: g.path.length };
        for (const s of g.steps) {
            const hay = [s.title, `${s.new} ${s.subtopic} ${s.kind} ${s.format ?? ""} ${s.language ?? ""} ${platformOf(s)} ${PRIORITY[s.priority]}`, `${topics[s.topic]} ${g.name}`].map(simple) as Step["hay"];
            const S: Step = { ...s, group: G, level: undefined, skill: of.get(s.id), hay };
            G.steps.push(S);
            step.set(s.id, S);
        }
        // a list nobody put in an order goes from the easiest up, a must-learn before the rest
        if ((g.kind === "contest" || g.kind === "library") && !o.routes[g.id]) G.steps.sort((a, b) => a.difficulty - b.difficulty || Number(b.priority === "must") - Number(a.priority === "must"));
        group.set(g.id, G);
    }
    for (const k of o.skills) skill.get(k.id)!.steps = k.steps.flatMap((id) => step.get(id) ?? []);
    // a level's own step that the walk of another level borrows is met there, and only there
    const walked = new Set(o.groups.flatMap((g) => g.path));
    for (const g of group.values()) {
        if (g.kind !== "level") continue;
        g.steps = [...g.path.flatMap((id) => step.get(id) ?? []), ...g.steps.filter((s) => !walked.has(s.id))];
        g.steps.forEach((s) => (s.level = g.number ?? undefined));
    }
    for (const k of skill.values()) {
        // from the easiest up, as the page says. Equals keep the order the guide gives them
        k.once = k.steps.filter((s) => !s.repeats).sort((a, b) => a.difficulty - b.difficulty);
        const met = k.once.flatMap((s) => (s.priority === "must" && s.level ? [s.level] : []));
        if (met.length) k.level = Math.min(...met);
    }
    // what everything needs comes first, then the topics as they are numbered, and what goes across them last
    const place = (l: SecLessonRow) => {
        const t = topicOf(o.topics, subjectOf(l));
        return t >= 0 ? t : subjectOf(l) === "Setup" ? -1 : o.topics.length;
    };
    const lessons = [...o.lessons].sort((a, b) => place(a) - place(b));
    const roles = o.roles.map((r): Role => {
        const mark = new Map(r.stages.flatMap((s) => s.items.map((i) => [i, s.extra.includes(i) ? "extra" : s.first.includes(i) ? "first" : "core"] as const)));
        const all = [...mark.keys()].flatMap((i) => step.get(i) ?? []);
        const core = all.filter((s) => mark.get(s.id) !== "extra");
        const mix = topics.map((_, t): Role["mix"][number] => [t, core.filter((s) => s.topic === t)]).filter(([, l]) => l.length);
        return { ...r, steps: all, core, mark, mix: mix.sort((a, b) => b[1].length - a[1].length) };
    });
    const inRoles = new Map<string, Role[]>();
    for (const r of roles) for (const s of r.steps) inRoles.set(s.id, [...(inRoles.get(s.id) ?? []), r]);
    // the path first, as it is walked, and then the rest as the guide has it
    const steps = [...new Set([...[...group.values()].filter((g) => g.kind === "level").flatMap((g) => g.steps), ...step.values()])];
    const written = new Map<string, number>();
    for (const s of steps) if (s.language) written.set(s.language, (written.get(s.language) ?? 0) + 1);
    const languages = [...written].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    return { topics, groups: [...group.values()], steps, languages, step, group, skills: [...skill.values()], skill, lessons, lesson: new Map(lessons.map((l) => [l.id, l])), routes: o.routes, roles, inRoles, path: o.path };
}

export const levels = (g: Guide) => g.groups.filter((x) => x.kind === "level");
export const ofKind = (g: Guide, ...kinds: Group["kind"][]) => g.groups.filter((x) => kinds.includes(x.kind));
/** The level a step is met at on the path. */
export const levelOf = (g: Guide, s: Step) => (s.level === undefined ? undefined : g.groups.find((x) => x.kind === "level" && x.number === s.level));
/** What a list and a challenge's page say beside its priority: a step of a level's walk that can be left out, or a task met elsewhere. */
export const notesOf = (g: Guide, s: Step): string[] => {
    const level = levelOf(g, s);
    const warm = s.priority !== "must" && !!level && level.steps.indexOf(s) < level.walk;
    return [...(warm ? ["Warm-up"] : []), ...(s.repeats ? ["Repeat"] : [])];
};
export const done = (m: Model, l: readonly { id: string }[]) => l.reduce((n, s) => n + (m.solved.has(s.id) ? 1 : 0), 0);
/** Lessons with something to run in them. */
export const INTERACTIVE = ["keygen", "asm", "defences"] as const;
export const isInteractive = (id: string) => (INTERACTIVE as readonly string[]).includes(id);

/** Every must-learn of a level or a skill is solved. */
export const mastered = (m: Model, g: { steps: Step[]; once?: Step[] }) => (g.once ?? g.steps).every((s) => s.priority !== "must" || m.solved.has(s.id));

/** Whether a skill has must-learns and all of them are solved. */
export const learned = (m: Model, k: Skill) => k.once.some((s) => s.priority === "must") && mastered(m, k);

/** The next thing on the path: its first must-learn that is not solved, then whatever else is left. Nothing once it is all done. */
export function nextUp(m: Model): Step | undefined {
    const left = levels(m).flatMap((g) => g.steps.filter((s) => !m.solved.has(s.id)));
    return left.find((s) => s.priority === "must") ?? left[0];
}

/** The same inside one topic: its first must-learn on the path, then practice, then the optional ones, and only then what the path leaves out,
 *  the easiest first. */
export function nextAbout(m: Model, topic: number): Step | undefined {
    const left = m.steps.filter((s) => s.topic === topic && !m.solved.has(s.id));
    const path = levels(m).flatMap((g) => g.steps.filter((s) => s.topic === topic && !m.solved.has(s.id)));
    const first = (l: Step[]) => (["must", "practice", "optional"] as const).map((p) => l.find((s) => s.priority === p)).find(Boolean);
    return first(path) ?? first(left.sort((a, b) => a.difficulty - b.difficulty));
}

/** The steps with nothing left to solve first; all of them when each has something. */
export const free = (m: Model, steps: Step[]) => {
    const l = steps.filter((s) => !s.needs?.some((n) => m.step.has(n) && !m.solved.has(n)));
    return l.length ? l : steps;
};

/** What "Pick one for me" draws from: things to start tonight. On the path that is the level reached and the one after it, elsewhere what is
 *  no harder than those are; the skills whose basis is done come first. When all that is left is harder, the easiest of it. */
export function within(m: Model, all: Step[]): Step[] {
    const from = free(m, all);
    const now = nextUp(m)?.level ?? 8;
    const hard = Math.min(5, 1 + Math.ceil(now / 2));
    const near = from.filter((s) => (s.level ? s.level <= now + 1 : s.difficulty <= hard));
    if (!near.length) {
        // a few to draw from, so the same one doesn't come every time
        const easy = [...from].sort((a, b) => a.difficulty - b.difficulty);
        return easy.filter((s) => s.difficulty <= easy[Math.min(2, easy.length - 1)]!.difficulty);
    }
    const ready = near.filter((s) => s.skill && s.skill.level <= now + 1 && s.skill.needs.every((n) => mastered(m, m.skill.get(n)!)));
    return ready.length ? ready : near;
}

/** What "Pick one for me" leaves out when nothing was asked for: tasks met elsewhere, those whose server may be gone, and the optional ones. */
export const worth = (all: Step[]) => {
    const l = all.filter((s) => !s.repeats && !s.server);
    const main = l.filter((s) => s.priority !== "optional");
    return main.length ? main : l.length ? l : all;
};

/** A track with the steps its route borrows from the path and other tracks. */
export function listed(g: Guide, group: Group): Step[] {
    const route = g.routes[group.id];
    if (!route) return group.steps;
    const all = new Set(route.stages.flatMap((s) => s.items.flatMap((i) => g.step.get(i) ?? [])));
    group.steps.forEach((s) => all.add(s));
    return [...all];
}

/** What comes next in a track by job: the first step that counts and is not solved, leaving out `but`. */
export const nextInRole = (m: Model, r: Role, but?: Step): Step | undefined => r.core.find((s) => s !== but && !m.solved.has(s.id));
/** What the next step leads to, when that is groundwork many tracks share: the first unsolved step of the topic the track leans on most. */
export function aimOf(m: Model, r: Role): Step | undefined {
    const main = r.mix[0]?.[0];
    const next = nextInRole(m, r);
    return next && next.topic !== main ? r.core.find((s) => s.topic === main && !m.solved.has(s.id)) : undefined;
}
/** `Web tester, Cryptographer and 2 more` */
export const named = (roles: readonly Role[], most = 3) => {
    const names = roles.map((r) => r.name);
    const rest = names.length > most + 1 ? names.splice(most).length : 0;
    return rest ? `${names.join(", ")} and ${rest} more` : names.join(", ").replace(/, ([^,]*)$/, " and $1");
};

/** The parts a library or a contest is shown in, each from the easiest up: a contest by topic as they are numbered, a library by skill as
 *  they are learned. One part without a name when it is short. */
export function shelves(g: Guide, group: Group, steps: Step[]): [string, Step[]][] {
    const by = new Map<string, Step[]>();
    for (const s of steps) {
        const kind = group.kind === "contest" ? g.topics[s.topic]! : s.subtopic;
        by.set(kind, [...(by.get(kind) ?? []), s]);
    }
    if (steps.length < 10 || by.size < 2) return [["", steps]];
    const place = (l: Step[]) => (group.kind === "contest" ? l[0]!.topic : Math.min(...l.map((s) => (s.skill ? g.skills.indexOf(s.skill) : g.skills.length))));
    return [...by].sort((a, b) => place(a[1]) - place(b[1]));
}

/** A skill that still has must-learns and is under way: one of them is solved, or the path asks for it next. */
export const isStarted = (m: Model, k: Skill) => k.kind !== "list" && !mastered(m, k) && (nextUp(m)?.skill === k || k.once.some((s) => s.priority === "must" && m.solved.has(s.id)));
/** A skill to start or carry on with now: it is under way, or what it needs is done and its level is reached. */
export function isOpen(m: Model, k: Skill): boolean {
    const now = nextUp(m)?.level ?? 8;
    return isStarted(m, k) || (k.kind !== "list" && k.level <= now && !mastered(m, k) && k.needs.every((n) => mastered(m, m.skill.get(n)!)));
}
/** The first must-learn of a skill that is not solved, then whatever else is left. */
export function nextOf(m: Model, k: Skill): Step | undefined {
    const left = k.once.filter((s) => !m.solved.has(s.id));
    return left.find((s) => s.priority === "must") ?? left[0];
}

/** The next step of a track, library or contest: in the first stage that isn't finished, its first must-learn that is not solved, then
 *  whatever else is left there. Where there are no stages that is the easiest one. The track's page says "you are here" at the same stage. */
export function nextIn(m: Model, g: Group): Step | undefined {
    const open = (l: Step[]) => l.filter((s) => !m.solved.has(s.id));
    const stages = m.routes[g.id]?.stages.map((s) => open(s.items.flatMap((i) => m.step.get(i) ?? []))) ?? [];
    const left = stages.find((l) => l.length) ?? open(g.steps);
    return left.find((s) => s.priority === "must") ?? left[0];
}

/** What to open after a step: the next unsolved one of the list it was opened from (`ids`), of its track, or of the path; nothing when
 *  those are all solved. */
export function after(m: Model, s: Step, ids?: readonly string[]): { step: Step; label: string } | null {
    const list = ids ? ids.flatMap((i) => m.step.get(i) ?? []) : s.level ? null : s.group.steps;
    const open = (x: Step) => !m.solved.has(x.id);
    const next = list && (list.slice(list.indexOf(s) + 1).find(open) ?? list.find(open));
    if (next) return { step: next, label: "Next unsolved" };
    const up = nextUp(m);
    return up ? { step: up, label: up.priority === "must" ? "Next must-learn" : "Next on the path" } : null;
}

export const label = (m: Model, s: Step) => `${s.title}. ${m.topics[s.topic]}, ${DIFFICULTY[s.difficulty]!.toLowerCase()}${m.solved.has(s.id) ? ", solved" : ""}`;
/** What a list says a step belongs to. */
export const home = (s: Step) => (s.level ? `Level ${s.level}` : capital(s.group.name));
/** Platform, kind and format, each once. */
export const facts = (s: SecStep) => [...new Set([platformOf(s), s.language, s.kind, s.format && s.format !== "Any" ? s.format : ""])].filter((f): f is string => !!f);

/** Things for tonight: the next step, a change of topic, another one, and the lesson that helps most. Any of them runs out. */
export function tonight(m: Model): { next: Step | undefined; change: Step | undefined; lesson: SecLessonRow | undefined; due: boolean; other: Step | undefined } {
    const next = nextUp(m);
    const todo = m.steps.filter((s) => !m.solved.has(s.id) && s !== next);
    // what is next in the other topics, the earliest level first; a game if this level has one
    const ahead = m.topics.flatMap((_, i) => (i === next?.topic ? [] : (nextAbout(m, i) ?? []))).filter((s) => s.level && s.priority === "must" && !s.own && !s.estimated);
    const from = ahead.length ? ahead.sort((a, b) => a.level! - b.level!) : todo.filter((s) => s.topic !== next?.topic);
    const change = from.find((s) => s.topic === 9 && (s.level ?? 9) <= (next?.level ?? 0)) ?? from[0] ?? todo[0];
    const unread = (l: SecLessonRow | undefined) => l && !m.read.has(l.id);
    const due = next && (next.lessons.map((l) => m.lesson.get(l)).find(unread) ?? m.lessons.find((l) => unread(l) && l.next.includes(next.id)));
    const lesson = due ?? [m.lesson.get("asm"), m.lesson.get("method"), ...m.lessons].find(unread);
    return { next, change, lesson, due: !!due, other: from.find((s) => s !== change && s.topic !== change?.topic) };
}

// ---- search and filters on the Challenges page ----
export type From = "level" | "track" | "library" | "contest" | "more" | "own";
export const FROM: Record<From, string> = { level: "The path", track: "Tracks", library: "Libraries", contest: "Contests", own: "Our custom ones", more: "Libraries and contests" };
/** In the address, so Back and a reload bring the same list. */
export interface Filters {
    q?: string;
    topic?: number;
    /** `13`: difficulties 1 and 3. */
    diff?: string;
    priority?: SecPriority;
    platform?: string;
    /** As the guide writes it: `Go`. */
    language?: string;
    from?: From;
    state?: "todo" | "done" | "note";
    sort?: "easy" | "hard";
}

type Link = [label: string, url: string];
/** A challenge's links, apart: where to get it, and what solves it for you. The guide lists some walkthroughs among the first. When nothing
 *  else is known and the challenge doesn't ask to be solved without them, they stay where they were.
 *  `both`: the page that has the challenge also has its solution. */
export function sources(s: Pick<SecStepFull, "links" | "writeups" | "done_when">): { open: Link[]; solutions: Link[]; both: boolean } {
    const at = (u: string) => u.replace(/\/$/, "");
    const named = new Map(s.writeups.map((w) => [at(w[1]), w]));
    const alone = /without a write-?up/i.test(s.done_when ?? "");
    const has = ([label]: Link) => /^(open the challenge|get the )/i.test(label);
    const solves = (l: Link) => !has(l) && (named.has(at(l[1])) || /\b(write-?ups?|solutions?|walkthrough)\b/i.test(l[0]) || (alone && /(^|\.)(rosetta\.to|youtube\.com|youtu\.be)$/.test(host(l[1]))));
    const moved = s.links.filter(solves);
    if (moved.length === s.links.length && !s.writeups.length && !alone) return { open: s.links, solutions: [], both: false };
    const taken = new Set(moved.map((l) => at(l[1])));
    return {
        open: s.links.filter((l) => !solves(l)),
        // in the order of the links, which has the parts of a series in turn, under the names the write-ups have
        solutions: [...moved.map((l) => named.get(at(l[1])) ?? l), ...s.writeups.filter((w) => !taken.has(at(w[1])))],
        both: s.links.some((l) => /^get the /i.test(l[0]) && named.has(at(l[1]))),
    };
}

/** The filters as the address holds them: a number stands there as it is, where the router would write `"3"` as `%223%22`. */
export const writeFilters = (f: Filters) => Object.fromEntries(Object.entries(f).map(([k, v]) => [k, typeof v === "string" && String(Number(v)) === v ? Number(v) : v])) as { [K in keyof Filters]: K extends "q" | "diff" ? string | number : Filters[K] };

export function readFilters(s: Record<string, unknown>): Filters {
    const one = <T extends string>(v: unknown, of: readonly T[]) => of.find((x) => x === v);
    const topic = Number(s.topic);
    const f: Filters = {
        q: typeof s.q === "string" || typeof s.q === "number" ? String(s.q) : undefined,
        topic: s.topic !== undefined && Number.isInteger(topic) && topic >= 0 && topic < 16 ? topic : undefined,
        diff: [..."12345"].filter((d) => String(s.diff ?? "").includes(d)).join("") || undefined,
        priority: one(s.priority, ["must", "practice", "optional"]),
        platform: one(s.platform, Object.keys(PLATFORM)),
        language: typeof s.language === "string" ? s.language : undefined,
        from: one(s.from, Object.keys(FROM) as From[]),
        state: one(s.state, ["todo", "done", "note"]),
        sort: one(s.sort, ["easy", "hard"]),
    };
    return Object.fromEntries(Object.entries(f).filter(([, v]) => v !== undefined)) as Filters;
}

/** Text as the search reads it: small letters and words, so `rootme`, `Root-Me` and `root me` can meet. A text of signs
 *  alone stays as it is: one challenge is called 🌌. The dot of `.NET` is part of its name. */
export const simple = (t: string) => t.toLowerCase().replace(/(?<![\p{L}\p{N}])(asp)?\.net(?![\p{L}\p{N}])/gu, "$1 dotnet").replace(/[^\p{L}\p{N}+#]+/gu, " ").trim() || t.trim();
const literal = (c: string) => c.replace(/[\\^$.*+?()[\]{}|/]/g, "\\$&");
/** A word to look for in a text. `root me` answers `rootme`: a longer word may be written in parts. */
const searched = new Map<string, RegExp>();
const closed = new Map<string, string>();
/** A text without its spaces. */
function joined(text: string): string {
    let t = closed.get(text);
    if (t === undefined) closed.set(text, (t = text.replaceAll(" ", "")));
    return t;
}
/** How well a text answers one word of a search: 0 as a word of its own, also with a number after it (`heap0`), 1 as the start of one, 2 inside one (`rsa` in `universal`).
 *  A letter or digit alone has to be a whole word, a number the start of one. */
function how(text: string, w: string): 0 | 1 | 2 | null {
    // most texts do not have it at all, which is quick to say
    if (!(w.length > 4 ? joined(text) : text).includes(w)) return null;
    let re = searched.get(w);
    if (!re) {
        if (searched.size > 200) searched.clear();
        searched.set(w, (re = new RegExp(`(?<= )${[...w].map(literal).join(w.length > 4 ? " ?" : "")}(?= |(.))`, "gu")));
    }
    let best: 0 | 1 | null = null;
    for (const m of ` ${text} `.matchAll(re)) {
        if (m[1] === undefined || (w.length > 1 && /\d/.test(m[1]) && !/\d$/.test(w))) return 0;
        best = 1;
    }
    if (w.length === 1) return null;
    return best ?? (/^\d+$/.test(w) ? null : 2);
}
/** Whether a text has a word of a search. Inside another word counts from four letters on. */
const has = (text: string, w: string) => (how(text, w) ?? 9) < (w.length > 3 ? 3 : 2);

/** One thing a search asks for: how well a step answers it (0 is best), or null for not at all. A word of its own comes before the start
 *  of a word, that before the inside of one, and a title before what a step teaches and the topic it is in. */
type Ask = (s: Step, note?: string) => number | null;
/** After everything the guide itself says. */
const IN_NOTE = 12;
/** `stack 0` also finds Stack Zero. */
const SPELLED = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
/** `inside`: whether the inside of another word counts. */
const inText = (s: Step, w: string, inside = w.length > 3): number | null => {
    const word = w.length === 1 ? SPELLED[Number(w)] : undefined;
    let best: number | null = null;
    s.hay.forEach((h, at) => {
        const t = how(h, w) ?? (word ? how(h, word) : null);
        if (t === null || (t === 2 && !inside)) return;
        // the start of a word in a title says more than the word itself elsewhere, unless it is so short that it starts many
        const r = t === 0 ? (at ? at + 1 : 0) : t === 1 ? (at ? at + 4 : w.length > 3 ? 1 : 4) : at + 7;
        best = Math.min(best ?? r, r);
    });
    return best;
};
/** Something the page itself shows, or the same words in a text. */
const either = (test: (s: Step) => boolean, words: string): Ask => (s) => (test(s) ? 0 : words.split(" ").every((w) => inText(s, w) !== null) ? 1 : null);
/** What the page itself shows can be typed: `level 3`, `topic 6`, `difficulty 3`, `must learn`, `very easy`. */
const PHRASES: [RegExp, (m: RegExpMatchArray) => Ask][] = [
    [/ level ([1-8]) /, (m) => either((s) => s.level === Number(m[1]), m[0].trim())],
    [/ very (easy|hard) /, (m) => either((s) => s.difficulty === (m[1] === "easy" ? 1 : 5), m[0].trim())],
    [/ topic (?:0x)?([0-9a-f]) /, (m) => either((s) => s.topic === parseInt(m[1]!, 16), m[0].trim())],
    [/ difficulty ([1-5]) /, (m) => either((s) => s.difficulty === Number(m[1]), m[0].trim())],
    [/ must learn /, (m) => either((s) => s.priority === "must", m[0].trim())],
];
const STATES = / (not solved|unsolved|solved) /;
/** What people write for short, and the words the challenges use. */
const SHORT: Record<string, string> = {
    uaf: "use after free", bof: "buffer overflow", oob: "out of bounds", fmt: "format string", fsb: "format string", rop: "return oriented",
    sqli: "sql injection", xss: "cross site", csrf: "cross site request", lpe: "privilege escalation", privesc: "privilege escalation",
    vm: "virtual machine", deobf: "deobfuscation", antidebug: "anti debug", sbox: "s box", idor: "access control", bola: "access control",
    lfi: "file inclusion", rfi: "file inclusion", ssti: "template injection", rce: "code execution", toctou: "race condition", ecc: "elliptic",
    dlp: "discrete log", prng: "random number", rng: "random number", kaslr: "aslr", cfg: "control flow", ret2libc: "libc",
};
/** Other names of the languages. */
const CALLED: Record<string, string[]> = {
    golang: ["Go"], dotnet: ["C#", "F#", "Visual Basic"], csharp: ["C#"], "c sharp": ["C#"], vb: ["Visual Basic 6", "Visual Basic"], vb6: ["Visual Basic 6"], "vb dotnet": ["Visual Basic"],
    js: ["JavaScript"], ts: ["TypeScript"], py: ["Python"], cpp: ["C++"], "c plus plus": ["C++"], objc: ["Objective-C"], asm: ["Assembly"],
};
/** Other words for the skills about a language, which a search finds them by. */
const SKILL_WORDS: Record<string, string> = { "lang-go": "golang", "lang-dotnet": "c# csharp vb", "lang-vb": "vb6", "lang-jvm": "kotlin dalvik", "lang-js": "js typescript wasm", "lang-swift": "objc" };
/** A skill as a search reads it. */
export const nameOf = (k: Pick<Skill, "id" | "name">) => (SKILL_WORDS[k.id] ? `${k.name} ${SKILL_WORDS[k.id]}` : k.name);
/** Whether a text has a language as words of its own: `java` is not in `javascript`, and `c` not in `objective c`. */
const isCalled = (text: string, word: string) => how(word === "c" ? text.replaceAll("objective c", "objc") : text, word) === 0;
const LANG = "(?:programming )?lang(?:uage)?";
/** The language a search asks for. `c` alone is a topic, and a name that is a plain word (`shell`) or that hardly any challenge has is one only
 *  beside the word itself: `shell language`. */
function spoken(g: Guide, text: string): { phrase: string; word: string; names: string[]; told: boolean } | undefined {
    const all = [...Object.entries(CALLED), ...g.languages.map(([l]): [string, string[]] => [simple(l), [l]])].sort((a, b) => b[0].length - a[0].length);
    for (const [word, of] of all) {
        const names = of.filter((l) => g.languages.some(([x]) => x === l));
        const m = names.length ? new RegExp(` (${LANG} )?${literal(word)}( ${LANG})? `).exec(` ${text} `) : null;
        if (!m) continue;
        const told = !!(m[1] || m[2]);
        const many = g.languages.reduce((n, [l, x]) => n + (names.includes(l) ? x : 0), 0);
        if (told || (many > 2 && word !== "shell" && text !== "c")) return { phrase: m[0].trim(), word, names, told };
    }
    return undefined;
}
const DIFFICULTY_WORD: Record<string, number> = { easy: 2, medium: 3, hard: 4 };

/** A word of a search, and what it is short for, in a text as the page shows it: `rootme` in `Root-Me`. */
const marking = (w: string, inside: boolean) => {
    const edge = "[\\p{L}\\p{N}+#]";
    const form = (t: string) => t.split(" ").map((p) => p === "dotnet" ? "\\.?net" : [...p].map(literal).join(p.length > 4 ? "[^\\p{L}\\p{N}+#]?" : "")).join("[^\\p{L}\\p{N}+#]+");
    const word = w.length === 1 ? `(?<!${edge})(?:${[w, SPELLED[Number(w)]].flatMap((x) => (x ? [form(x)] : [])).join("|")})(?!${edge})` : `${inside && !/^\d+$/.test(w) ? "" : `(?<!${edge})`}${form(w)}`;
    return new RegExp(`(${[word, ...(SHORT[w] ? [form(SHORT[w]!)] : [])].join("|")})`, "giu");
};
/** Why a step is among the results, for each word that its row does not show: the first thing that has it. `row` is what the row shows. */
export function because(g: Guide, s: Step, marks: readonly RegExp[], row: string): string[] {
    const more: [string, string | null][] = [["Skill", s.subtopic], ["Kind", s.kind], ["Language", s.language], ["Format", s.format], ["Topic", g.topics[s.topic]!], ["From", capital(s.group.name)]];
    const found = marks.filter((re) => row.search(re) < 0).flatMap((re) => more.filter(([, t]) => t && t.search(re) >= 0).slice(0, 1).map(([k, t]) => `${k}: ${t}`));
    return [...new Set(found)];
}

/** Reads a search. `codes` are its words that mean a topic (`6`, on its own) or a byte of the map (`63`); `level` is set when a level
 *  (`level 3`) is all that was typed. `marks` find each word in a text as it is written.
 *  `state`: solved or unsolved was typed among them. `language`: one is all that was typed, by any of its names. */
export function readSearch(g: Guide, q = ""): { text: string; asks: Ask[]; codes: string[]; marks: RegExp[]; level?: number; state?: Filters["state"]; language?: string[] } {
    const all = simple(q);
    // the two choices of Progress can be typed too, unless the words are from the name of a challenge
    const state = STATES.exec(` ${all} `);
    if (state && (state[0].trim() === all || !g.steps.some((s) => s.hay[0].includes(all)))) return { ...readSearch(g, ` ${all} `.replace(state[0], " ")), state: state[1] === "solved" ? "done" : "todo" };
    const text = all;
    const level = Number(/^level ([1-8])$/.exec(text)?.[1]);
    if (level) return { text, asks: [(s) => (s.level === level ? 0 : has(s.hay[0], text) ? 1 : null)], codes: [], marks: [], level };
    const topic = /^(?:0x|#|topic (?:0x)?)?([0-9a-f])$/.exec(text)?.[1];
    if (topic && parseInt(topic, 16) < g.topics.length) return { text, asks: [(s) => (s.topic === parseInt(topic, 16) ? 0 : null)], codes: [topic], marks: [] };
    const asks: Ask[] = [];
    const codes = new Set<string>();
    const marks: RegExp[] = [];
    let rest = ` ${text} `;
    for (const [phrase, ask] of PHRASES) {
        const m = rest.match(phrase);
        if (!m) continue;
        asks.push(ask(m));
        if (m[0].startsWith(" topic") && parseInt(m[1]!, 16) < g.topics.length) codes.add(m[1]!);
        rest = rest.replace(m[0], " ");
    }
    const lang = spoken(g, rest.trim());
    if (lang) {
        rest = rest.replace(` ${lang.phrase} `, " ");
        // `go` is a word in many a sentence: there, what the challenge is written in, its title and its skill are what counts
        const plain = lang.told || lang.word.length < 3;
        const named = (t: string) => isCalled(t, lang.word);
        const edge = "[\\p{L}\\p{N}+#]";
        marks.push(new RegExp(`((?<!${edge})(?:${[...new Set([lang.word === "dotnet" ? ".net" : lang.word, ...lang.names])].map(literal).join("|")})(?!${edge}))`, "giu"));
        asks.push((s, note) => {
            if (s.language && lang.names.includes(s.language)) return 0;
            const at = plain ? -1 : s.hay.findIndex(named);
            return named(s.hay[0]) ? 1 : named(simple(s.subtopic)) ? 2 : at > 0 ? at + 2 : note && named(note) ? IN_NOTE : null;
        });
    }
    for (const w of rest.split(" ").filter(Boolean)) {
        const code = w.replace(/^(0x|#)/, "");
        const byte = /^[0-9a-f][1-5]$/.test(code) && g.steps.some((s) => byteOf(s) === code);
        if (byte) codes.add(code);
        // `rsa` inside `universal` is not meant, unless there is nothing else
        const inside = w.length > 3 || (w.length > 1 && !g.steps.some((s) => inText(s, w) !== null));
        marks.push(marking(w, inside));
        asks.push((s, note) => {
            if (byte && byteOf(s) === code) return 0;
            const long = SHORT[w] ? s.hay.findIndex((h) => h.includes(SHORT[w]!)) : -1;
            const r = Math.min(inText(s, w, inside) ?? 9, long < 0 ? 9 : long + 1, DIFFICULTY_WORD[w] === s.difficulty ? 2 : 9);
            if (r < 9 || inText(s, w, inside) !== null) return r;
            const t = note ? how(note, w) : null;
            return t === null || (t === 2 && !inside) ? null : IN_NOTE;
        });
    }
    return { text, asks, codes: [...codes], marks, ...(lang && asks.length === 1 ? { language: lang.names } : {}) };
}

/** Whether a step is among those that a choice of Progress shows. */
export const isIn = (m: Model, s: Step, state: NonNullable<Filters["state"]>) => (state === "note" ? m.notes.has(s.id) : (state === "done") === m.solved.has(s.id));

/** The line of a note to show under its step: the one with a word of the search that the row does not show, or the first when `any`. */
export function noteLine(note: string, marks: readonly RegExp[], row: string, any: boolean): string | undefined {
    const lines = note.split("\n").map((l) => l.trim()).filter(Boolean);
    const sought = marks.filter((re) => row.search(re) < 0);
    const line = lines.find((l) => sought.some((re) => l.search(re) >= 0)) ?? (any ? lines[0] : undefined);
    if (!line || line.length <= 120) return line;
    // a long line is cut around what was searched for
    const at = Math.max(0, Math.min(...sought.map((re) => line.search(re)).filter((i) => i >= 0), line.length) % line.length - 40);
    const from = at ? line.indexOf(" ", at) + 1 || at : 0;
    const to = line.length - from > 120 ? line.lastIndexOf(" ", from + 120) : line.length;
    return `${from ? "… " : ""}${line.slice(from, to > from ? to : from + 120)}${(to > from ? to : from + 120) < line.length ? " …" : ""}`;
}

/** The steps that pass every filter, those that answer the search best first. `keep`: steps that stay although their state no longer
 *  fits, because they were just ticked. */
export function find(m: Model, f: Filters, keep: ReadonlySet<string> = new Set()): Step[] {
    const { text, asks, codes, marks, level, state } = readSearch(m, f.q);
    const from = (s: Step) => !f.from || (f.from === "own" ? s.own : f.from === "level" ? !!s.level : f.from === "more" ? !s.level && (s.group.kind === "library" || s.group.kind === "contest") : s.group.kind === f.from);
    const rank = new Map<Step, number>();
    for (const s of m.steps) {
        if (
            (f.topic !== undefined && s.topic !== f.topic) ||
            (f.diff && !f.diff.includes(String(s.difficulty))) ||
            (f.priority && s.priority !== f.priority) ||
            (f.platform && s.platform !== f.platform) ||
            (f.language && s.language !== f.language) ||
            [f.state, state].some((x) => x && !keep.has(s.id) && !isIn(m, s, x)) ||
            !from(s)
        )
            continue;
        let sum: number | null = 0;
        const note = asks.length ? m.notes.get(s.id) : undefined;
        const noted = note && simple(note);
        for (const ask of asks) {
            const r = ask(s, noted);
            sum = r === null ? null : sum + r;
            if (sum === null) break;
        }
        if (sum !== null && level) rank.set(s, sum);
        // the whole search in a title, and above all as the title, is what was meant
        else if (sum !== null) rank.set(s, text && s.hay[0] === text ? -2 : text.includes(" ") && ` ${s.hay[0]}`.includes(` ${text}`) ? -1 : sum);
    }
    const found = [...rank.keys()];
    if (f.sort) return found.sort((a, b) => (f.sort === "easy" ? a.difficulty - b.difficulty : b.difficulty - a.difficulty));
    // of those that answer words equally well, the ones to begin with come first
    const first = marks.length && !codes.length ? (a: Step, b: Step) => Number(b.priority === "must") - Number(a.priority === "must") || a.difficulty - b.difficulty : () => 0;
    return asks.length ? found.sort((a, b) => rank.get(a)! - rank.get(b)! || first(a, b)) : found;
}

/** How many letters to change, add, drop or swap to get from one word to the other; anything over 2 is 3. */
function apart(a: string, b: string): number {
    if (Math.abs(a.length - b.length) > 2) return 3;
    let two: number[] = [];
    let one = Array.from({ length: b.length + 1 }, (_, j) => j);
    for (let i = 1; i <= a.length; i++) {
        const row = [i];
        for (let j = 1; j <= b.length; j++) {
            row[j] = Math.min(one[j]! + 1, row[j - 1]! + 1, one[j - 1]! + Number(a[i - 1] !== b[j - 1]));
            if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) row[j] = Math.min(row[j]!, two[j - 2]! + 1);
        }
        [two, one] = [one, row];
    }
    return Math.min(3, one[b.length]!);
}

/** The words of titles and of what a step teaches, with how often each is there. */
const vocabularies = new WeakMap<Step[], Map<string, number>>();
/** A search that finds nothing, with its unknown words replaced by the closest ones the challenges use; nothing when none is close. */
export function meant(m: Model, q: string): string | undefined {
    let words = vocabularies.get(m.steps);
    if (!words) {
        words = new Map();
        for (const s of m.steps) for (const w of new Set(s.hay.join(" ").split(" "))) if (w.length > 2) words.set(w, (words.get(w) ?? 0) + 1);
        vocabularies.set(m.steps, words);
    }
    const fixed = simple(q).split(" ").map((w) => {
        if (w.length < 4 || m.steps.some((s) => inText(s, w) !== null)) return w;
        const near = [...words].map(([x, n]) => ({ x, n, d: apart(w, x) })).filter((c) => c.d <= (w.length > 5 ? 2 : 1));
        return near.sort((a, b) => a.d - b.d || b.n - a.n)[0]?.x ?? w;
    }).join(" ");
    return fixed !== simple(q) && find(m, { q: fixed }).length ? fixed : undefined;
}

/** A search in parts: what it asks for in a phrase (`level 3` is one thing to ask for, and so is `must learn`), and all its parts. */
function askedFor(q: string): [string[], string[]] {
    let rest = ` ${simple(q)} `;
    const phrases = [...PHRASES.map(([p]) => p), STATES].flatMap((p) => {
        const found = rest.match(p)?.[0];
        if (found) rest = rest.replace(found, " ");
        return found ? [found.trim()] : [];
    });
    return [phrases, [...new Set([...phrases, ...rest.split(" ").filter((w) => w.length > 1)])]];
}
/** How far a name is from a search, null when a word of it is missing. 0 is every word as it was typed. From `LOOSE` on a word is only the
 *  start of a longer one that is short enough to start many (`pe` in `persistence`), or the inside of one. */
export function away(name: string, q: string): number | null {
    const text = simple(name);
    let sum = 0;
    for (const w of simple(q).split(" ")) {
        const r = SHORT[w] && text.includes(SHORT[w]!) ? 0 : how(text, w);
        if (r === null || (r === 2 && w.length < 4)) return null;
        sum += r === 0 ? 0 : r === 1 && w.length > 3 ? 1 : LOOSE;
    }
    return sum;
}
export const LOOSE = 20;
const inName = (name: string, w: string) => has(simple(name), w) || (!!SHORT[w] && simple(name).includes(SHORT[w]!));

/** The skills a search names with every word of it: their own pages have the same subject in order. */
export function skillsFor(m: Model, q: string): Skill[] {
    const [phrases, all] = askedFor(q);
    const lang = spoken(m, simple(q));
    const words = (lang ? [lang.word, ...askedFor(` ${simple(q)} `.replace(` ${lang.phrase} `, " "))[1]] : all).filter((w) => !phrases.includes(w));
    if (!lang && !words.some((w) => w.length > 2)) return [];
    const fits = (k: Skill) => words.every((w) => (w === lang?.word ? isCalled(simple(nameOf(k)), w) : inName(nameOf(k), w)));
    return m.skills.filter((k) => k.kind !== "list" && fits(k)).slice(0, 2);
}

/** For a search that finds nothing: its words that do find something, put right where they are misspelt, the rarest first, and the skills and lessons named after one of them. */
export function instead(m: Model, f: Filters): { words: [string, number][]; skills: Skill[]; lessons: SecLessonRow[] } {
    const [phrases, all] = askedFor(f.q ?? "");
    const words = all.length < 2 ? [] : all.map((w) => (phrases.includes(w) ? w : (meant(m, w) ?? w))).map((w): [string, number] => [w, find(m, { ...f, q: w }).length]).filter(([, n]) => n).sort((a, b) => a[1] - b[1]).slice(0, 4);
    const named = (t: string) => all.some((w) => w.length > 2 && !phrases.includes(w) && inName(t, w));
    return { words, skills: m.skills.filter((k) => k.kind !== "list" && named(k.name)).slice(0, 3), lessons: m.lessons.filter((l) => named(l.title)).slice(0, 2) };
}

/** Unsolved steps of the same skill, close in difficulty and from somewhere else. */
export const alike = (m: Model, s: Step) =>
    m.steps
        .filter((x) => x !== s && x.subtopic === s.subtopic && x.group !== s.group && !m.solved.has(x.id) && Math.abs(x.difficulty - s.difficulty) < 2)
        .sort((a, b) => Number(a.estimated) - Number(b.estimated) || a.difficulty - b.difficulty)
        .slice(0, 4);
