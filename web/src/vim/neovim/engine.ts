// The drill editor on real Neovim (compiled to WebAssembly, tools/nvim-wasm): one rep at a time on the page's one
// running Neovim, set up as tools/vim/run_reps.lua sets up a rep for the checker, so a rep ends here exactly as it
// does in `nvim --clean`. Keys go to Neovim as typed (after the good-habit rules stop or mark the slow ones); Neovim
// reports back each time it is idle again, with the checks tools/vim/verify.py makes.
import { MOVE_KEYS, vimKey } from "../keys.ts";
import type { Typed } from "../score.ts";
import type { DrillEngine, DrillOptions, RepSpec } from "../engine.ts";
import { neovim, type NeovimHost } from "./host.ts";
import { Grid } from "./grid.ts";
import { GridCanvas } from "./render.ts";
import { drillColors } from "./theme.ts";
import { bufferText, gridFor, inputNotation, setupFor } from "./rep.ts";

/** What Neovim reports when it is idle (drill.lua, M.state). */
export type NvimState = { mode: string; pending: string; cursor: [number, number]; text: string; idle: boolean; done: boolean };

const MODES: Record<string, string> = { v: "visual", V: "visual line", "\x16": "visual block", i: "insert", R: "replace", c: "command" };

let colorsSent = "";

export class NeovimEngine implements DrillEngine {
    private readonly host: NeovimHost;
    private readonly box: HTMLDivElement;
    private readonly canvas: GridCanvas;
    /** The buffer's text for screen readers (the canvas is only pixels). */
    private readonly words: HTMLPreElement;
    private rep: RepSpec | null = null;
    private st: NvimState | null = null;
    private keys: Typed[] = [];
    private sent = 0;
    private reported = 0;
    private queue: string[] | null = null;
    private gen = 0;
    private frozen = false;
    private finished = false;
    private readonly off: (() => void)[] = [];

    constructor(
        private readonly parent: HTMLElement,
        private opts: DrillOptions,
    ) {
        this.host = neovim();
        this.box = document.createElement("div");
        this.box.className = "vd-nvim";
        this.box.tabIndex = 0;
        this.box.setAttribute("role", "textbox");
        this.box.setAttribute("aria-label", "Neovim");
        this.box.setAttribute("aria-readonly", "false");
        parent.appendChild(this.box);
        this.canvas = new GridCanvas(this.box);
        this.words = document.createElement("pre");
        this.words.className = "vd-text";
        this.words.setAttribute("aria-live", "off");
        this.box.appendChild(this.words);
        const listen = <K extends keyof HTMLElementEventMap>(t: EventTarget, name: K, fn: (e: HTMLElementEventMap[K]) => void, capture = true) => {
            t.addEventListener(name, fn as EventListener, capture);
            this.off.push(() => t.removeEventListener(name, fn as EventListener, capture));
        };
        listen(parent, "keydown", (e) => this.key(e));
        listen(parent, "mousedown", (e) => this.mouse(e));
        listen(parent, "dblclick", (e) => this.mouse(e));
        listen(this.box, "focus", () => this.repaint(true), false);
        listen(this.box, "blur", () => this.repaint(false), false);
        listen(window, "anneal:editor-font" as keyof HTMLElementEventMap, () => this.layout(), false);
        const ro = new ResizeObserver(() => this.layout());
        ro.observe(parent);
        this.off.push(() => ro.disconnect());
        this.off.push(this.host.onFlush(() => this.canvas.paint(this.host.grid)));
        this.off.push(this.host.onNotify("drill", (args) => this.report(args)));
    }

    setOptions(opts: Partial<DrillOptions>) {
        const relative = opts.relative !== undefined && opts.relative !== this.opts.relative;
        this.opts = { ...this.opts, ...opts };
        if (relative) void this.host.ready.then(() => this.host.lua("Drill.relative(...)", this.opts.relative));
    }

    load(rep: RepSpec) {
        this.rep = rep;
        this.frozen = false;
        this.finished = false;
        this.keys = [];
        this.sent = 0;
        this.reported = 0;
        this.st = { mode: "n", pending: "", cursor: rep.cursor, text: bufferText(rep.start), idle: true, done: false };
        this.queue = [];
        delete this.box.dataset.ready;
        if (rep.target) this.box.dataset.target = rep.target.join(":");
        else delete this.box.dataset.target;
        this.show();
        // the first drill of a visit, while Neovim still starts: the rep's text at once, and keys wait for Neovim
        if (!this.host.boot) this.preview(rep);
        const gen = ++this.gen;
        const { spec, want } = setupFor(rep, this.opts.relative);
        void this.host.ready
            .then(async () => {
                await this.size();
                const colors = drillColors(this.parent);
                const key = JSON.stringify(colors);
                if (key !== colorsSent) {
                    colorsSent = key;
                    await this.host.lua("Drill.colors(...)", colors);
                }
                const st = await this.host.lua<NvimState>("return Drill.setup(...)", spec, want);
                if (gen !== this.gen) return;
                this.st = st;
                const queued = this.queue ?? [];
                this.queue = null;
                this.box.dataset.ready = "";
                this.show();
                for (const k of queued) this.send(k);
                this.opts.onChange?.();
            })
            .catch((e) => {
                // shown in the editor, where the rep would be: the page still works, only the drill does not
                this.words.textContent = `Neovim could not start in this browser (${String((e as Error)?.message ?? e)}).`;
                this.words.className = "vd-error";
                console.error("drill:", e);
            });
        this.box.focus();
        this.opts.onChange?.();
    }

    /** The space the grid may take, in pixels. */
    private area(): [number, number] {
        const pad = getComputedStyle(this.box);
        return [this.box.clientWidth - parseFloat(pad.paddingLeft) - parseFloat(pad.paddingRight), this.box.clientHeight - parseFloat(pad.paddingTop) - parseFloat(pad.paddingBottom)];
    }

    /** The rep's start as Neovim will show it (numbered lines, the cursor), painted before Neovim is there. */
    private preview(rep: RepSpec) {
        this.applyFont();
        const [w, h] = this.area();
        const [cols, rows] = gridFor(rep, this.canvas.fits(w, h));
        this.canvas.layout(cols, rows, w, h);
        const colors = drillColors(this.parent);
        const num = (c: string | undefined) => (c ? parseInt(c.slice(1), 16) : undefined);
        const g = new Grid();
        g.resize(cols, rows);
        g.fg = num(colors.Normal?.fg) ?? g.fg;
        g.bg = num(colors.Normal?.bg) ?? g.bg;
        g.hl.set(1, { foreground: num(colors.LineNr?.fg) });
        g.hl.set(2, { foreground: num(colors.EndOfBuffer?.fg) });
        const lines = bufferText(rep.start).split("\n");
        const width = Math.max(3, String(lines.length).length) + 1;
        for (let r = 0; r < rows - 2; r++) {
            const row = g.cells[r]!;
            const line = lines[r];
            const cells: [string, number][] = line === undefined ? [["~", 2]] : [...`${String(r + 1).padStart(width - 1)} `].map((c) => [c, 1] as [string, number]).concat([...line].map((c) => [c, 0] as [string, number]));
            cells.slice(0, cols).forEach((c, i) => (row[i] = c));
        }
        g.cursor = { row: rep.cursor[0] - 1, col: width + rep.cursor[1] - 1 };
        this.canvas.paint(g);
    }

    /** The grid for the rep, and the canvas for the grid. */
    private async size() {
        if (!this.rep) return;
        this.applyFont();
        const [w, h] = this.area();
        const [cols, rows] = gridFor(this.rep, this.canvas.fits(w, h));
        await this.host.resize(cols, rows);
        this.canvas.layout(cols, rows, w, h);
        this.host.grid.all = true;
        this.canvas.paint(this.host.grid);
    }

    private layout() {
        if (this.rep) void this.host.ready.then(() => this.size());
    }

    private applyFont() {
        const cs = getComputedStyle(this.parent);
        const size = parseFloat(cs.getPropertyValue("--vd-size")) || 19;
        const line = parseFloat(cs.getPropertyValue("--vd-line")) || 1.55;
        const family = cs.getPropertyValue("--editor-font").trim() || cs.getPropertyValue("--mono").trim() || "monospace";
        this.canvas.setFont({ family, size, lineHeight: line, ligatures: cs.getPropertyValue("--editor-ligatures").trim() === "normal" });
    }

    private repaint(focused: boolean) {
        this.canvas.focused = focused;
        this.host.grid.dirty.add(this.host.grid.cursor.row);
        this.canvas.paint(this.host.grid);
    }

    private report(args: unknown[]) {
        const [count, st] = args as [number, NvimState];
        if (this.queue !== null || !this.rep) return;
        this.st = st;
        this.reported = count;
        this.show();
        const k = this.keys[count - 1];
        if (k) k.idle = st.idle;
        this.opts.onChange?.();
        if (!this.finished && !this.frozen && st.done && count === this.sent) {
            this.finished = true;
            this.frozen = this.opts.freezeOnDone !== false;
            this.opts.onDone?.();
        }
    }

    private show() {
        const text = this.st?.text ?? "";
        if (this.words.textContent !== text) this.words.textContent = text;
    }

    private send(k: string) {
        if (this.queue) {
            this.queue.push(k);
            return;
        }
        this.sent++;
        this.host.input(inputNotation(k));
    }

    private key(e: KeyboardEvent) {
        const k = vimKey(e);
        if (k === null) return;
        e.preventDefault();
        if (this.frozen) {
            e.stopPropagation();
            return;
        }
        const slow = e.repeat && this.opts.blockMouse ? "repeat" : this.opts.blockArrows && MOVE_KEYS.has(k.replace(/^<C-/, "<")) ? "move" : null;
        if (slow) {
            const coach = this.opts.habits === "coach";
            this.opts.onStopped?.(k, slow, coach);
            if (!coach) {
                e.stopPropagation();
                return;
            }
        }
        const mode = this.mode();
        const typed: Typed = { key: k, t: performance.now(), text: mode === "insert" || mode === "replace" || mode === "command", idle: false };
        this.keys.push(typed);
        this.opts.onKey?.(typed);
        this.send(k);
    }

    private mouse(e: MouseEvent) {
        if (this.frozen || !this.box.contains(e.target as Node)) return;
        e.preventDefault();
        this.box.focus();
        if (!this.opts.blockMouse) return this.click(e);
        // strict: the click focuses the editor but does not move its cursor; coach: it does, and is marked
        const coach = this.opts.habits === "coach";
        if (e.type === "mousedown") this.opts.onStopped?.("click", "mouse", coach);
        if (coach) this.click(e);
    }

    private click(e: MouseEvent) {
        if (e.type !== "mousedown" || this.queue) return;
        const [row, col] = this.canvas.cellAt(e.clientX, e.clientY);
        this.host.notify("nvim_input_mouse", ["left", "press", "", 0, row, col]);
        this.host.notify("nvim_input_mouse", ["left", "release", "", 0, row, col]);
    }

    /** `normal`, `insert`, `visual`, `visual line`, `visual block`, `replace`; `command` on the command line. */
    mode(): string {
        const ui = this.host.grid.mode;
        if (ui.startsWith("cmdline")) return "command";
        if (ui === "insert") return "insert";
        if (ui === "replace") return "replace";
        if (ui === "visual" || ui === "visual_select") return MODES[this.st?.mode?.[0] ?? "v"] ?? "visual";
        return "normal";
    }

    /** The rep is set up and Neovim has reported after the last key sent (it may be waiting mid-command). */
    settled(): boolean {
        return this.queue === null && this.reported === this.sent;
    }

    /** Normal mode with nothing pending, after every key sent. */
    idle(): boolean {
        return !!this.st?.idle && this.reported === this.sent && this.queue === null;
    }

    /** The keys of the command being typed. */
    pending(): string {
        if (this.idle() || this.mode() !== "normal") return "";
        let i = this.keys.length;
        while (i > 0 && !this.keys[i - 1]!.idle) i--;
        return this.keys.slice(i).map((k) => k.key).join("");
    }

    text(): string {
        return this.st?.text ?? "";
    }

    /** The cursor as Neovim reports it: line and byte column, from 1. */
    cursor(): [number, number] {
        return this.st?.cursor ?? [1, 1];
    }

    reached(): boolean {
        return this.idle() && !!this.st?.done;
    }

    freeze(on = true) {
        this.frozen = on;
        if (on) this.box.blur();
    }

    focus() {
        if (!this.frozen) this.box.focus();
    }

    destroy() {
        for (const f of this.off) f();
        void this.host.ready.then(() => this.host.lua("Drill.stop()")).catch(() => undefined);
        this.canvas.destroy();
        this.box.remove();
    }
}
