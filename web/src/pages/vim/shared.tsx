// What the Vim tutor's pages share: the data, the drill settings, stars, key caps, icons, sound, and the settings popover.
import { useEffect, useRef, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type EditorSettings, type Settings, type VimSettings } from "../../api";
import { fontLabel, loadFont, useEditorSettings } from "../../settings";
import { useDialog } from "../../components/useDialog";
import { keyLabel } from "../../vim/par";
import { neovim, neovimSupported } from "../../vim/engine";

export const DEFAULT_VIM: VimSettings = {
    drill_size: null,
    relative_numbers: true,
    keyboard: "learning",
    finger_guide: true,
    sound: "quiet",
    haptics: false,
    habits_lessons: "coach",
    habits_practice: "strict",
    block_arrows: true,
    block_mouse: true,
    limit_repeats: true,
    slow_hints: true,
};

let saving: Promise<unknown> = Promise.resolve();

/** Starts the drills' Neovim in the background when the Vim area opens, so a drill opens without waiting. */
function usePreloadNeovim() {
    useEffect(() => {
        if (neovimSupported()) neovim().warm();
    }, []);
}

export const useVim = () => {
    usePreloadNeovim();
    return useQuery({ queryKey: ["vim"], queryFn: api.vim, staleTime: 30_000 });
};

/** The drill settings and the editor's text settings they share, with setters that save them. */
export function useDrillSettings() {
    usePreloadNeovim();
    const qc = useQueryClient();
    const settings = useQuery({ queryKey: ["settings"], queryFn: api.settings, staleTime: Infinity });
    const ed = useEditorSettings();
    const vim = { ...DEFAULT_VIM, ...settings.data?.vim };
    const save = useMutation({
        // one save at a time, in the order made, so a quick second change cannot be overtaken by the first
        mutationFn: (v: VimSettings) => (saving = saving.then(() => api.saveVim(v), () => api.saveVim(v))),
        onMutate: (next) => {
            const prev = qc.getQueryData<Settings>(["settings"]);
            if (prev) qc.setQueryData<Settings>(["settings"], { ...prev, vim: next });
            return prev;
        },
        onError: (_e, _n, prev) => prev && qc.setQueryData(["settings"], prev),
    });
    const size = vim.drill_size ?? Math.min(36, ed.editor.font_size + 3);
    // changes merge into what is cached now, not what this render saw
    const latest = () => qc.getQueryData<Settings>(["settings"]);
    return {
        ready: !!settings.data,
        vim,
        editor: ed.editor,
        families: ed.families,
        size,
        setVim: (next: Partial<VimSettings>) => save.mutate({ ...DEFAULT_VIM, ...latest()?.vim, ...next }),
        setEditor: (next: Partial<EditorSettings>) => ed.set({ ...ed.editor, ...latest()?.editor, ...next }),
    };
}

export function StarRow({ n, of = 5, big = false, label }: { n: number; of?: number; big?: boolean; label?: string }) {
    return (
        <span className="vm-stars" role="img" aria-label={label ?? `${n} of ${of} stars`}>
            {Array.from({ length: of }, (_, i) => (
                <svg key={i} className={`vm-st ${i < n ? "on" : "off"}`} viewBox="0 0 24 24" strokeWidth={big ? 1.4 : 1.6} aria-hidden="true">
                    <path d="M12 2.5l2.9 6 6.6.9-4.8 4.6 1.2 6.5L12 17.4l-5.9 3.1 1.2-6.5L2.5 9.4l6.6-.9z" />
                </svg>
            ))}
        </span>
    );
}

export function Kc({ k, cls = "", n }: { k: string; cls?: string; n?: number }) {
    return (
        <span className={`vm-kc ${cls}`}>
            {keyLabel(k)}
            {n && n > 1 ? ` ×${n}` : ""}
        </span>
    );
}

const PATHS: Record<string, ReactNode> = {
    back: <path d="M15 5l-7 7 7 7" />,
    info: <><circle cx="12" cy="12" r="9" /><path d="M12 11v5M12 8h.01" /></>,
    restart: <path d="M4 12a8 8 0 1 0 2.3-5.7M4 4v4h4" />,
    keyboard: <><rect x="2.5" y="6" width="19" height="12" rx="2" /><path d="M6 10h.01M9 10h.01M12 10h.01M15 10h.01M18 10h.01M7.5 14h9" /></>,
    sound: <path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4zM16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11" />,
    mute: <path d="M4 9.5h3.5L12 5v14l-4.5-4.5H4zM16 9.5l5 5M21 9.5l-5 5" />,
    gear: <><circle cx="12" cy="12" r="3" /><path d="M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M18.7 5.3l-2.1 2.1M7.4 16.6l-2.1 2.1" /></>,
    lock: <><rect x="5" y="11" width="14" height="10" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></>,
};

export function Icon({ name, size }: { name: keyof typeof PATHS; size?: number }) {
    return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={name === "back" || name === "lock" ? 2 : 1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            {PATHS[name]}
        </svg>
    );
}

let audio: AudioContext | null = null;
/** A short tone: a rep done (`ok`), over par (`over`), or a key stopped (`stop`), at the sound setting's volume. */
export function beep(kind: "ok" | "over" | "stop", sound: VimSettings["sound"]) {
    if (sound === "off") return;
    try {
        audio ??= new AudioContext();
        const o = audio.createOscillator();
        const g = audio.createGain();
        o.frequency.value = kind === "ok" ? 880 : kind === "over" ? 520 : 180;
        o.type = kind === "stop" ? "square" : "sine";
        const vol = sound === "loud" ? 0.12 : 0.035;
        g.gain.setValueAtTime(vol, audio.currentTime);
        g.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + 0.14);
        o.connect(g).connect(audio.destination);
        o.start();
        o.stop(audio.currentTime + 0.15);
    } catch {
        // no sound where audio is refused
    }
}

export const ANDROID = typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);

/** A short buzz on a stopped key, on Android phones with haptics on. */
export function buzz(on: boolean) {
    if (on && ANDROID) navigator.vibrate?.(30);
}

/** `1:58`. */
export const mmss = (ms: number) => {
    const s = Math.max(0, Math.round(ms / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

function Seg<T extends string | number>({ label, value, options, onChange }: { label: string; value: T; options: { v: T; t: string }[]; onChange: (v: T) => void }) {
    return (
        <span className="vm-seg" role="group" aria-label={label}>
            {options.map((o) => (
                <button key={String(o.v)} type="button" className={o.v === value ? "on" : ""} aria-pressed={o.v === value} onClick={() => onChange(o.v)}>
                    {o.t}
                </button>
            ))}
        </span>
    );
}

function Toggle({ label, on, onChange, disabled }: { label: string; on: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
    return <button type="button" className={`vm-toggle${on ? " on" : ""}`} role="switch" aria-checked={on} aria-label={label} disabled={disabled} onClick={() => onChange(!on)} />;
}

const LINE_HEIGHTS = [1.4, 1.55, 1.8, 2.0];

/** The gear's popover: the text (shared with anneal's editor), the drill options and good habits. */
export function SettingsPopover({ onClose, anchor }: { onClose: () => void; anchor: React.RefObject<HTMLElement | null> }) {
    const { ready, vim, editor, families, size, setVim, setEditor } = useDrillSettings();
    const box = useRef<HTMLDivElement>(null);
    useDialog(box, true, onClose);
    useEffect(() => {
        families.forEach(loadFont);
        const out = (e: MouseEvent) => !box.current?.contains(e.target as Node) && !anchor.current?.contains(e.target as Node) && onClose();
        document.addEventListener("mousedown", out);
        return () => document.removeEventListener("mousedown", out);
    }, [families, onClose, anchor]);
    const step = (d: number) => setVim({ drill_size: Math.max(12, Math.min(36, size + d)) });
    // the switches show the saved settings, never the defaults while they load
    if (!ready)
        return (
            <div className="vm-pop" ref={box} role="dialog" aria-label="Drill settings" aria-busy="true">
                <div className="vm-skel"><i /></div>
            </div>
        );
    return (
        <div className="vm-pop" ref={box} role="dialog" aria-label="Drill settings">
            <div className="sec">
                <h4>Text <small>family, spacing and ligatures are shared with anneal's editor</small></h4>
                <div className="vm-fonts" role="radiogroup" aria-label="Font family">
                    {families.map((f) => (
                        <button key={f} type="button" role="radio" aria-checked={editor.font_family === f} className={editor.font_family === f ? "on" : ""} style={{ fontFamily: f === "system" ? "ui-monospace, monospace" : `'${f}', monospace` }} onClick={() => setEditor({ font_family: f })}>
                            {f === "system" ? "System" : fontLabel(f)}
                        </button>
                    ))}
                </div>
                <div className="vm-row">
                    <span>Size in drills<small>the editor uses {editor.font_size}; drills start 3 larger</small></span>
                    <span className="vm-step2">
                        <button type="button" aria-label="Smaller" onClick={() => step(-1)}>−</button>
                        <output aria-live="polite">{size}</output>
                        <button type="button" aria-label="Larger" onClick={() => step(1)}>+</button>
                    </span>
                </div>
                <div className="vm-row">
                    <span>Line spacing<small>the editor uses it too</small></span>
                    <Seg label="Line spacing" value={LINE_HEIGHTS.reduce((a, b) => (Math.abs(b - editor.line_height) < Math.abs(a - editor.line_height) ? b : a))} options={LINE_HEIGHTS.map((v) => ({ v, t: String(v) }))} onChange={(v) => setEditor({ line_height: v })} />
                </div>
                <div className="vm-row">
                    <span>Ligatures<small>off draws -&gt; and || as you type them</small></span>
                    <Toggle label="Ligatures" on={editor.ligatures} onChange={(v) => setEditor({ ligatures: v })} />
                </div>
                <div className="vm-row">
                    <span>Relative line numbers</span>
                    <Toggle label="Relative line numbers" on={vim.relative_numbers} onChange={(v) => setVim({ relative_numbers: v })} />
                </div>
                <div className="vm-prev" aria-label="Preview" style={{ fontFamily: "var(--editor-font)", fontSize: Math.min(size, 20), lineHeight: editor.line_height, fontVariantLigatures: editor.ligatures ? "normal" : "none" }}>
                    {"let x = it.map(|v| v + 1)?;"}
                </div>
            </div>
            <div className="sec">
                <h4>Drills</h4>
                <div className="vm-row">
                    <span>Keyboard guide</span>
                    <Seg label="Keyboard guide" value={vim.keyboard} options={[{ v: "learning", t: "While learning" }, { v: "always", t: "Always" }, { v: "never", t: "Never" }]} onChange={(v) => setVim({ keyboard: v })} />
                </div>
                <div className="vm-row">
                    <span>Finger guide</span>
                    <Toggle label="Finger guide" on={vim.finger_guide} onChange={(v) => setVim({ finger_guide: v })} />
                </div>
                <div className="vm-row">
                    <span>Sound</span>
                    <Seg label="Sound" value={vim.sound} options={[{ v: "off", t: "Off" }, { v: "quiet", t: "Quiet" }, { v: "loud", t: "Loud" }]} onChange={(v) => setVim({ sound: v })} />
                </div>
                <div className="vm-row">
                    <span>Haptics<small>Android phones only</small></span>
                    <Toggle label="Haptics" on={vim.haptics} disabled={!ANDROID} onChange={(v) => setVim({ haptics: v })} />
                </div>
            </div>
            <div className="sec">
                <h4>Good habits <small>coach lets a slow key through and shows a better way after the rep</small></h4>
                <div className="vm-row">
                    <span>In lessons</span>
                    <Seg label="Good habits in lessons" value={vim.habits_lessons} options={[{ v: "coach", t: "Coach" }, { v: "strict", t: "Strict" }]} onChange={(v) => setVim({ habits_lessons: v })} />
                </div>
                <div className="vm-row">
                    <span>In practice<small>levels and infinite practice</small></span>
                    <Seg label="Good habits in practice" value={vim.habits_practice} options={[{ v: "coach", t: "Coach" }, { v: "strict", t: "Strict" }]} onChange={(v) => setVim({ habits_practice: v })} />
                </div>
                <div className="vm-row">
                    <span>Arrow keys, Home, End, paging<small>do nothing in drills</small></span>
                    <Toggle label="Block arrow keys" on={vim.block_arrows} onChange={(v) => setVim({ block_arrows: v })} />
                </div>
                <div className="vm-row">
                    <span>The mouse and held-down keys<small>clicks do not move the cursor; auto-repeat is ignored</small></span>
                    <Toggle label="Block mouse and held keys" on={vim.block_mouse} onChange={(v) => setVim({ block_mouse: v })} />
                </div>
                <div className="vm-row">
                    <span>A motion more than 3 times in a second<small>h j k l, w b e, x; only once counts are learned</small></span>
                    <Toggle label="Limit repeated motions" on={vim.limit_repeats} onChange={(v) => setVim({ limit_repeats: v })} />
                </div>
                <div className="vm-row">
                    <span>Hints for slow patterns<small>$a to A, d$ to D, ddO to cc, a Backspace run to Ctrl-w</small></span>
                    <Toggle label="Hints for slow patterns" on={vim.slow_hints} onChange={(v) => setVim({ slow_hints: v })} />
                </div>
            </div>
            <p className="vm-dim" style={{ margin: 0, fontFamily: "var(--mono)", fontSize: 11.5 }}>⌘+ and ⌘− zoom the whole page · F5 restarts a rep, F6 skips it</p>
        </div>
    );
}
