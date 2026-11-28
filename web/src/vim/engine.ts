// The drill editor: CodeMirror with the Vim engine (@replit/codemirror-vim) in stock Vim, one rep at a time. It loads a rep's
// file and cursor, records every key with its time and the mode it was typed in, stops the keys good habits forbid, and says
// when the rep is done: the text equals `expect` (or the cursor is on `target`) with Vim idle in Normal mode.
// tools/vim/verify_cm.mjs drives this same engine to find the reps the browser runs differently from Neovim.
import { CodeMirror, Vim, getCM, vim } from "@replit/codemirror-vim";
import { EditorState, RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, GutterMarker, drawSelection, gutter, keymap, type DecorationSet } from "@codemirror/view";
import { history, insertNewlineKeepIndent, insertTab, isolateHistory } from "@codemirror/commands";
import { HighlightStyle, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { rust } from "@codemirror/lang-rust";
import { python } from "@codemirror/lang-python";
import { tags as t } from "@lezer/highlight";
import { MOVE_KEYS, vimKey } from "./keys.ts";
import { guessLanguage } from "./lang.ts";
import { drillMaps } from "./maps.ts";
import type { Typed } from "./score.ts";

export type RepSpec = { start: string; cursor: [number, number]; expect: string | null; target: [number, number] | null };

export type DrillOptions = {
    relative: boolean;
    /** Arrow keys, Home, End and paging are slow habits. */
    blockArrows: boolean;
    /** Clicks and a held-down key's repeats are slow habits. */
    blockMouse: boolean;
    /** What a slow habit does: `strict` stops the key; `coach` lets it through and reports it. */
    habits: "strict" | "coach";
    /** Every key typed (not the stopped ones), as it was typed. */
    onKey?: (k: Typed) => void;
    /** A slow habit: stopped (`strict`), or let through and marked (`coach`, `passed`). */
    onStopped?: (key: string, why: "move" | "repeat" | "mouse", passed: boolean) => void;
    /** The rep is done. */
    onDone?: () => void;
    /** Anything changed: mode, text, cursor, pending keys. */
    onChange?: () => void;
    /** Keys after the rep is done are ignored (true unless a checker wants the end state of a whole key sequence). */
    freezeOnDone?: boolean;
};

type VimState = {
    insertMode?: boolean;
    visualMode?: boolean;
    mode?: string;
    inputState?: { keyBuffer: string[]; operator: unknown; prefixRepeat: string[]; motionRepeat: string[]; registerName?: string };
};
type CM = { state: { vim?: VimState; dialog?: HTMLElement | null; overwrite?: boolean }; getCursor: () => { line: number; ch: number }; cm6?: EditorView };

/** Drill editors, and whether `o` or `O` last opened a line in each (Vim opens both, and repeats them, through one command). */
const drills = new WeakMap<EditorView, { open: string }>();

// Neovim's autoindent: a line opened with `o` takes the indent of the cursor's line, one opened with `O` that of the line it
// goes above. The Vim engine opens both through this command; other editors keep CodeMirror's own indentation.
const commands = (CodeMirror as unknown as { commands: Record<string, ((cm: CM) => void) | undefined> }).commands;
commands.newlineAndIndentContinueComment = (cm: CM) => {
    const view = cm.cm6;
    const drill = view && drills.get(view);
    if (!view || !drill) return commands.newlineAndIndent?.(cm);
    const { state } = view;
    const head = state.selection.main.head;
    const line = state.doc.lineAt(head);
    const from = drill.open === "O" && line.number < state.doc.lines ? state.doc.line(line.number + 1) : line;
    const indent = /^[ \t]*/.exec(from.text)![0];
    view.dispatch({ changes: { from: head, insert: "\n" + indent }, selection: { anchor: head + 1 + indent.length }, userEvent: "input" });
};

// Neovim with `startofline` off (its default): G, gg and {n}G keep the column instead of going to the first non-blank. Other
// editors keep the engine's own motion.
type Pos = { line: number; ch: number };
type MotionArgs = { forward: boolean; repeat: number; repeatIsExplicit?: boolean };
type MotionCM = CM & { lastLine: () => number; firstLine: () => number; getLine: (n: number) => string; getOption: (name: string) => number };
const PosClass = (CodeMirror as unknown as { Pos: new (line: number, ch: number) => Pos }).Pos;
(Vim as unknown as { defineMotion: (name: string, fn: (cm: MotionCM, head: Pos, args: MotionArgs) => Pos) => void }).defineMotion("moveToLineOrEdgeOfDocument", (cm, head, args) => {
    let line = args.forward ? cm.lastLine() : cm.firstLine();
    if (args.repeatIsExplicit) line = args.repeat - cm.getOption("firstLineNumber");
    line = Math.max(cm.firstLine(), Math.min(cm.lastLine(), line));
    const text = cm.getLine(line);
    const keep = cm.cm6 && drills.has(cm.cm6);
    const ch = keep ? Math.max(0, Math.min(head.ch, text.length - 1)) : Math.max(0, text.search(/\S/) === -1 ? text.length : text.search(/\S/));
    return new PosClass(line, ch);
});

/** The lines of a file without its final newline: the buffer Neovim makes of it, and what a rep is compared with. */
export const bufferText = (text: string) => (text.endsWith("\n") ? text.slice(0, -1) : text);

const enc = new TextEncoder();
/** A 1-based byte column on a line as a character offset in it (Neovim counts bytes, CodeMirror characters). */
export function charOffset(line: string, byteCol: number): number {
    let bytes = 0;
    let i = 0;
    for (const ch of line) {
        if (bytes >= byteCol - 1) break;
        bytes += enc.encode(ch).length;
        i += ch.length;
    }
    return i;
}
const byteCol = (line: string, chars: number) => enc.encode(line.slice(0, chars)).length + 1;

const highlight = HighlightStyle.define([
    { tag: [t.keyword, t.self, t.modifier, t.controlKeyword, t.definitionKeyword, t.moduleKeyword], color: "var(--kw)" },
    { tag: [t.typeName, t.className, t.namespace, t.standard(t.typeName)], color: "var(--ty)" },
    { tag: [t.function(t.variableName), t.function(t.propertyName), t.function(t.definition(t.variableName))], color: "var(--fn)" },
    { tag: [t.string, t.character, t.special(t.string)], color: "var(--str)" },
    { tag: [t.number, t.bool, t.atom], color: "var(--num)" },
    { tag: t.macroName, color: "var(--mac)" },
    { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: "var(--com)", fontStyle: "italic" },
]);

/** Colours for the text's language: Rust or Python, else none. */
function language(text: string): Extension {
    const lang = guessLanguage(text);
    return lang === "rust" ? rust() : lang === "python" ? python() : [];
}

class Num extends GutterMarker {
    constructor(readonly text: string, readonly current: boolean) {
        super();
    }
    eq(o: Num) {
        return o.text === this.text && o.current === this.current;
    }
    toDOM() {
        const el = document.createElement("span");
        el.textContent = this.text;
        if (this.current) el.className = "vd-cur";
        return el;
    }
}

/** Line numbers as Neovim shows them with `number` and `relativenumber`: the cursor's line absolute, the others by distance. */
function numbers(relative: boolean): Extension {
    return gutter({
        class: "vd-nums",
        lineMarker(view, line) {
            const n = view.state.doc.lineAt(line.from).number;
            const cur = view.state.doc.lineAt(view.state.selection.main.head).number;
            return new Num(String(relative && n !== cur ? Math.abs(n - cur) : n), n === cur);
        },
        lineMarkerChange: (u) => u.selectionSet || u.docChanged,
        initialSpacer: (view) => new Num(String(view.state.doc.lines), false),
    });
}

const marks = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update: (deco, tr) => {
        for (const e of tr.effects) if (e.is(setMarks)) return e.value;
        return deco.map(tr.changes);
    },
    provide: (f) => EditorView.decorations.from(f),
});
const setMarks = StateEffect.define<DecorationSet>();

const theme = EditorView.theme({
    "&": { height: "100%", backgroundColor: "transparent", color: "var(--fg)", fontSize: "var(--vd-size, 19px)" },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": { fontFamily: "var(--editor-font, var(--mono))", fontVariantLigatures: "var(--editor-ligatures, none)", fontFeatureSettings: "var(--editor-features, '\"liga\" 0, \"calt\" 0')", lineHeight: "var(--vd-line, 1.55)" },
    ".cm-content": { padding: "10px 0" },
    ".cm-gutters": { backgroundColor: "transparent", border: "none", color: "color-mix(in oklab, var(--dim) 75%, transparent)" },
    ".vd-nums .cm-gutterElement": { padding: "0 20px 0 12px", minWidth: "56px", textAlign: "right" },
    ".vd-cur": { color: "var(--warn)", fontWeight: "600" },
    ".cm-activeLine": { backgroundColor: "color-mix(in oklab, var(--fg) 6%, transparent)" },
    ".vd-target": { textDecoration: "underline wavy var(--bad)", textDecorationThickness: "2px", textUnderlineOffset: "6px" },
    ".vd-goal": { background: "linear-gradient(90deg, color-mix(in oklab, var(--vc) 10%, transparent), transparent 70%)" },
    ".cm-panels": { backgroundColor: "var(--panel)", color: "var(--mut)", borderTop: "1px solid var(--line2)" },
    ".cm-vim-panel": { padding: "4px 14px", font: "500 13px var(--mono)", minHeight: "26px" },
    ".cm-vim-panel input": { background: "transparent", border: "none", outline: "none", color: "var(--fg)", font: "inherit" },
    ".cm-fat-cursor": { background: "var(--fg) !important", color: "var(--ed, var(--bg)) !important", borderRadius: "2px" },
    "&:not(.cm-focused) .cm-fat-cursor": { background: "none !important", outline: "1px solid var(--fg)" },
    ".cm-cursor": { borderLeftColor: "var(--fg)", borderLeftWidth: "2px" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": { backgroundColor: "color-mix(in oklch, var(--vc) 28%, transparent) !important" },
});

/** What the drill pages need from an editor that runs Vim. The CodeMirror engine below is one; another (Neovim compiled to
 *  WebAssembly, say) can take its place behind `createDrill`. */
export interface DrillEngine {
    /** Starts a rep (from `text` and the cursor kept, when given). */
    load(rep: RepSpec, text?: string): void;
    setOptions(opts: Partial<DrillOptions>): void;
    mode(): string;
    idle(): boolean;
    pending(): string;
    text(): string;
    cursor(): [number, number];
    reached(): boolean;
    freeze(on?: boolean): void;
    /** Gives the editor the keyboard. */
    focus(): void;
    destroy(): void;
}

/** A drill editor in `parent`. */
export const createDrill = (parent: HTMLElement, opts: DrillOptions): DrillEngine => new Drill(parent, opts);

/** One drill editor in `parent`. Call `load` for each rep; it starts a fresh editor, so marks, undo and registers start empty. */
export class Drill implements DrillEngine {
    view: EditorView | null = null;
    private rep: RepSpec | null = null;
    private frozen = false;
    private finished = false;
    private pendingKeys = 0;
    private readonly listen: (e: KeyboardEvent) => void;
    private readonly mouse: (e: MouseEvent) => void;
    private readonly release = drillMaps();

    constructor(
        private readonly parent: HTMLElement,
        private opts: DrillOptions,
    ) {
        this.listen = (e) => this.key(e);
        this.mouse = (e) => {
            if (!this.opts.blockMouse || !this.view || this.frozen) return;
            if (this.view.dom.contains(e.target as Node) && !(e.target as HTMLElement).closest("input")) {
                // strict: the click focuses the editor but does not move its cursor or select; coach: it does, and is marked
                const coach = this.opts.habits === "coach";
                if (!coach) {
                    e.preventDefault();
                    this.view.focus();
                }
                if (e.type === "mousedown") this.opts.onStopped?.("click", "mouse", coach);
            }
        };
        parent.addEventListener("keydown", this.listen, true);
        parent.addEventListener("mousedown", this.mouse, true);
        parent.addEventListener("dblclick", this.mouse, true);
    }

    setOptions(opts: Partial<DrillOptions>) {
        this.opts = { ...this.opts, ...opts };
        if (opts.relative !== undefined && this.rep && this.view) this.load(this.rep, this.view.state.doc.toString());
    }

    /** Starts `rep` in a new editor (from `text` and the cursor kept, when given: a setting changed mid-rep). */
    load(rep: RepSpec, text?: string) {
        const keep = text !== undefined && this.view ? this.view.state.selection.main.head : null;
        this.view?.destroy();
        this.rep = rep;
        this.frozen = false;
        this.finished = false;
        // registers, the last search and f/t, the jump list and macros start empty in every rep, as in tools/vim/run_reps.lua
        (Vim as unknown as { resetVimGlobalState_: () => void }).resetVimGlobalState_();
        const doc = text ?? bufferText(rep.start);
        const lines = doc.split("\n");
        const [l, c] = rep.cursor;
        const lineFrom = lines.slice(0, l - 1).reduce((n, s) => n + s.length + 1, 0);
        // past the end of the line is the last character, as in Neovim
        const lineText = lines[l - 1] ?? "";
        const at = keep ?? Math.min(doc.length, lineFrom + Math.min(charOffset(lineText, c), Math.max(0, lineText.length - 1)));
        const state = EditorState.create({
            doc,
            selection: { anchor: at },
            extensions: [
                vim({ status: true }),
                // one undo step a command, as in Vim: changes merge until a command ends (see `key`)
                history({ newGroupDelay: 1e9 }),
                // Visual block mode edits every line of the block through one cursor a line
                EditorState.allowMultipleSelections.of(true),
                drawSelection(),
                // stock Neovim: tabs of 8 for `>>` and Ctrl-t, and Enter keeps the line's indent (autoindent)
                indentUnit.of("\t"),
                EditorState.tabSize.of(8),
                // Enter keeps the line's indent; Tab types a tab in Insert mode and never takes the focus out of the drill
                keymap.of([
                    { key: "Enter", run: insertNewlineKeepIndent },
                    { key: "Tab", run: (v) => ((getCM(v) as unknown as CM | null)?.state.vim?.insertMode ? insertTab(v) : true) },
                ]),
                numbers(this.opts.relative),
                language(doc),
                syntaxHighlighting(highlight),
                marks,
                theme,
                EditorView.updateListener.of(() => this.opts.onChange?.()),
            ],
        });
        this.view = new EditorView({ state, parent: this.parent });
        drills.set(this.view, { open: "" });
        this.view.dispatch({ effects: setMarks.of(this.decorations(rep, doc)) });
        this.view.focus();
        this.opts.onChange?.();
    }

    /** The target, underlined, or the lines the edit changes, tinted. */
    private decorations(rep: RepSpec, doc: string): DecorationSet {
        const b = new RangeSetBuilder<Decoration>();
        const lines = doc.split("\n");
        const from = (n: number) => lines.slice(0, n - 1).reduce((x, s) => x + s.length + 1, 0);
        if (rep.target) {
            const [l, c] = rep.target;
            const line = lines[l - 1] ?? "";
            const at = from(l) + charOffset(line, c);
            if (line.length) b.add(at, at + 1, Decoration.mark({ class: "vd-target" }));
        } else if (rep.expect !== null) {
            const want = bufferText(rep.expect).split("\n");
            lines.forEach((line, i) => {
                if (want.length === lines.length ? want[i] !== line : i === lines.findIndex((x, j) => x !== want[j])) {
                    const pos = from(i + 1);
                    b.add(pos, pos, Decoration.line({ class: "vd-goal" }));
                }
            });
        }
        return b.finish();
    }

    private cm(): CM | null {
        return this.view ? (getCM(this.view) as unknown as CM | null) : null;
    }

    /** `normal`, `insert`, `visual`, `visual line`, `visual block`, `replace`; `command` while the command line is open. */
    mode(): string {
        const cm = this.cm();
        const v = cm?.state.vim;
        if (!v) return "normal";
        // the command line is a dialog with an input; a message ("3 lines yanked") is one without
        if (cm.state.dialog?.querySelector("input")) return "command";
        if (v.insertMode) return cm.state.overwrite ? "replace" : "insert";
        if (v.visualMode) return v.mode ?? "visual";
        return "normal";
    }

    /** Normal mode with nothing pending: no operator, count, register or half-typed command. */
    idle(): boolean {
        const cm = this.cm();
        const v = cm?.state.vim;
        if (!cm || !v) return true;
        const i = v.inputState;
        return this.mode() === "normal" && (!i || (!i.keyBuffer.length && !i.operator && !i.prefixRepeat.length && !i.motionRepeat.length && !i.registerName));
    }

    /** The half-typed command, as Vim shows it. */
    pending(): string {
        const i = this.cm()?.state.vim?.inputState;
        return i ? [...(i.prefixRepeat ?? []), ...(i.keyBuffer ?? [])].join("") : "";
    }

    text(): string {
        return this.view?.state.doc.toString() ?? "";
    }

    /** The cursor as Neovim reports it: line and byte column, from 1. */
    cursor(): [number, number] {
        const cm = this.cm();
        if (!cm || !this.view) return [1, 1];
        const { line, ch } = cm.getCursor();
        return [line + 1, byteCol(this.view.state.doc.line(line + 1).text, ch)];
    }

    /** The rep's end is reached, in Normal mode, with nothing pending. */
    reached(): boolean {
        if (!this.rep || !this.idle()) return false;
        if (this.rep.expect !== null) return this.text() === bufferText(this.rep.expect);
        if (this.rep.target) {
            const [l, c] = this.cursor();
            return l === this.rep.target[0] && c === this.rep.target[1];
        }
        return false;
    }

    /** Stops taking keys (the rep is over), or takes them again. */
    freeze(on = true) {
        this.frozen = on;
        if (on) this.view?.contentDOM.blur();
    }

    /** After each key: the rep may be done. */
    focus() {
        if (!this.frozen) this.view?.focus();
    }

    private changed() {
        this.opts.onChange?.();
        if (!this.finished && !this.frozen && this.reached()) {
            this.finished = true;
            this.frozen = this.opts.freezeOnDone !== false;
            this.opts.onDone?.();
        }
    }

    private key(e: KeyboardEvent) {
        const k = vimKey(e);
        if (k === null) return;
        if (this.frozen) {
            e.preventDefault();
            e.stopPropagation();
            return;
        }
        const slow = e.repeat && this.opts.blockMouse ? "repeat" : this.opts.blockArrows && MOVE_KEYS.has(k.replace(/^<C-/, "<")) ? "move" : null;
        if (slow) {
            const coach = this.opts.habits === "coach";
            this.opts.onStopped?.(k, slow, coach);
            if (!coach) {
                e.preventDefault();
                e.stopPropagation();
                return;
            }
        }
        const mode = this.mode();
        const text = mode === "insert" || mode === "replace" || mode === "command";
        const d = this.view && drills.get(this.view);
        if (d && !text && (k === "o" || k === "O")) d.open = k;
        // the key counts now; whether Vim is idle after it is known once Vim has handled it (in this same event) and its text
        // has arrived (with the input event after it)
        const typed: Typed = { key: k, t: performance.now(), text, idle: false };
        this.opts.onKey?.(typed);
        this.pendingKeys++;
        setTimeout(() => {
            this.pendingKeys--;
            if (!this.view) return;
            typed.idle = this.idle();
            if (typed.idle) this.view.dispatch({ annotations: isolateHistory.of("after") });
            // keys typed faster than this check runs are all counted before the rep can end
            if (this.pendingKeys === 0) this.changed();
        }, 0);
    }

    destroy() {
        this.parent.removeEventListener("keydown", this.listen, true);
        this.parent.removeEventListener("mousedown", this.mouse, true);
        this.parent.removeEventListener("dblclick", this.mouse, true);
        this.view?.destroy();
        this.view = null;
        this.release();
    }
}
