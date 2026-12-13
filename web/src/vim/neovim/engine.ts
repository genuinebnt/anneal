// The drill editor on real Neovim (compiled to WebAssembly, tools/nvim-wasm). Every rep gets a fresh Neovim, booted
// while the rep before ran, set up by rep.lua as the checker sets a rep up, so a rep ends here exactly as it does
// in `nvim --clean` and nothing of one rep (a mode, a register, `.`, an option) reaches the next. Keys go to Neovim
// as typed (after the good-habit rules stop or mark the slow ones); Neovim reports back each time it is idle again,
// with the checks tools/vim/verify.py makes, stamped with how much of the input it had read, so the page knows which
// keys (and clicks) a report covers.
import { MOVE_KEYS, vimKey } from "../keys.ts";
import { RepeatLimiter } from "../habits.ts";
import type { Typed } from "../score.ts";
import type { DrillEngine, DrillOptions, RepSpec } from "../engine.ts";
import { neovim, neovimSupported, type NeovimHost } from "./host.ts";
import { Grid } from "./grid.ts";
import { GridCanvas } from "./render.ts";
import { drillColors } from "./theme.ts";
import { bufferText, gridFor, inputNotation, numberWidth, setupFor } from "./rep.ts";

/** What Neovim reports when it is idle (drill.lua, M.state). */
export type NvimState = { mode: string; pending: string; cursor: [number, number]; text: string; idle: boolean; done: boolean; wins?: number; tabs?: number };

const MODES: Record<string, string> = { v: "visual", V: "visual line", "\x16": "visual block", i: "insert", R: "replace", c: "command" };

/** The drills say this, in the editor, where the page cannot run Neovim. */
export const NO_ISOLATION = "The drills run real Neovim, which this browser cannot run here: it needs a cross-origin isolated page. Open anneal in Chrome, Edge or Firefox for the drills.";

export class NeovimEngine implements DrillEngine {
    private host: NeovimHost | null = null;
    private readonly box: HTMLDivElement;
    /** Takes the keyboard (and an input method's text) for the editor. */
    private readonly input: HTMLTextAreaElement;
    private readonly canvas: GridCanvas;
    /** The buffer's text for screen readers (the canvas is only pixels), or why the drill cannot run. */
    private readonly words: HTMLPreElement;
    private readonly notice: HTMLDivElement;
    private rep: RepSpec | null = null;
    private st: NvimState | null = null;
    private keys: Typed[] = [];
    private readonly limiter = new RepeatLimiter();
    /** For each key, the input total once it was written; and the total after the last input (a key or a click). */
    private ends: number[] = [];
    private last = 0;
    /** The input Neovim had read at its last report, and how many keys that covers. */
    private read = 0;
    private covered = 0;
    private queue: string[] | null = null;
    private gen = 0;
    private frozen = false;
    private finished = false;
    private chrome = false;
    private readonly off: (() => void)[] = [];
    private hostOff: (() => void)[] = [];

    constructor(
        private readonly parent: HTMLElement,
        private opts: DrillOptions,
    ) {
        this.box = document.createElement("div");
        this.box.className = "vd-nvim";
        parent.appendChild(this.box);
        this.input = document.createElement("textarea");
        this.input.className = "vd-input";
        this.input.setAttribute("aria-label", "Neovim");
        this.input.setAttribute("autocapitalize", "off");
        this.input.setAttribute("autocomplete", "off");
        this.input.setAttribute("spellcheck", "false");
        this.box.appendChild(this.input);
        this.canvas = new GridCanvas(this.box);
        this.words = document.createElement("pre");
        this.words.className = "vd-text";
        this.box.appendChild(this.words);
        this.notice = document.createElement("div");
        this.notice.className = "vd-notice";
        this.notice.setAttribute("role", "status");
        this.notice.hidden = true;
        this.box.appendChild(this.notice);
        const listen = <K extends keyof HTMLElementEventMap>(t: EventTarget, name: K, fn: (e: HTMLElementEventMap[K]) => void, capture = true) => {
            t.addEventListener(name, fn as EventListener, capture);
            this.off.push(() => t.removeEventListener(name, fn as EventListener, capture));
        };
        listen(parent, "keydown", (e) => this.key(e));
        listen(parent, "mousedown", (e) => this.mouse(e));
        listen(parent, "dblclick", (e) => this.mouse(e));
        // what an input method (or a paste) types without a keydown of its own
        listen(this.input, "input", (e) => this.typedText(e as InputEvent), false);
        listen(this.input, "compositionend", (e) => this.composed(e as CompositionEvent), false);
        listen(this.input, "focus", () => this.repaint(true), false);
        listen(this.input, "blur", () => this.repaint(false), false);
        listen(window, "anneal:editor-font" as keyof HTMLElementEventMap, () => this.layout(), false);
        const ro = new ResizeObserver(() => this.layout());
        ro.observe(parent);
        this.off.push(() => ro.disconnect());
        // a window moved to a screen of another pixel density: sharp again
        let dpr: MediaQueryList | null = null;
        const watchDpr = () => {
            dpr = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
            dpr.addEventListener("change", onDpr, { once: true });
        };
        const onDpr = () => {
            this.layout();
            watchDpr();
        };
        watchDpr();
        this.off.push(() => dpr?.removeEventListener("change", onDpr));
        // light and dark, at once
        const scheme = matchMedia("(prefers-color-scheme: dark)");
        const recolor = () => void this.recolor();
        scheme.addEventListener("change", recolor);
        this.off.push(() => scheme.removeEventListener("change", recolor));
        const mo = new MutationObserver(recolor);
        mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "class", "style"] });
        this.off.push(() => mo.disconnect());
        if (!neovimSupported()) this.unsupported(NO_ISOLATION);
    }

    setOptions(opts: Partial<DrillOptions>) {
        const relative = opts.relative !== undefined && opts.relative !== this.opts.relative;
        this.opts = { ...this.opts, ...opts };
        if (relative && this.host && this.queue === null) this.host.lua("Drill.relative(...)", this.opts.relative).catch(() => undefined);
    }

    load(rep: RepSpec) {
        this.rep = rep;
        this.frozen = false;
        this.finished = false;
        this.limiter.reset();
        this.keys = [];
        this.ends = [];
        this.last = 0;
        this.read = 0;
        this.covered = 0;
        this.st = { mode: "n", pending: "", cursor: rep.cursor, text: bufferText(rep.start), idle: true, done: false };
        this.queue = [];
        delete this.box.dataset.ready;
        if (rep.target) this.box.dataset.target = rep.target.join(":");
        else delete this.box.dataset.target;
        this.show();
        // the previous rep's Neovim goes; the next comes from the spare
        this.dropHost();
        if (!neovimSupported()) return this.unsupported(NO_ISOLATION);
        this.preview(rep);
        const gen = ++this.gen;
        const { spec, want } = setupFor(rep, this.opts.relative);
        const colors = drillColors(this.parent);
        void neovim()
            .take()
            .then(async (host) => {
                if (gen !== this.gen) return host.dispose();
                this.useHost(host);
                await this.size();
                await host.lua("Drill.colors(...)", colors);
                const st = await host.lua<NvimState>("return Drill.setup(...)", spec, want);
                if (gen !== this.gen) return;
                this.st = st;
                this.chromeFor(st);
                const queued = this.queue ?? [];
                this.queue = null;
                this.box.dataset.ready = "";
                this.show();
                for (const k of queued) this.send(k);
                this.opts.onChange?.();
            })
            .catch((e) => {
                if (gen !== this.gen) return;
                this.unsupported(`Neovim could not start (${String((e as Error)?.message ?? e)}). Press F5 to try again.`);
                console.error("drill:", e);
            });
        this.input.focus();
        this.opts.onChange?.();
    }

    /** Uses `host` for the rep: its screen, its reports, and what to do if it stops. */
    private useHost(host: NeovimHost) {
        this.host = host;
        this.hostOff = [
            host.onFlush(() => {
                this.canvas.paint(host.grid);
                this.box.dataset.mode = host.grid.mode;
            }),
            host.onNotify("drill", (args, read) => this.report(args[0] as NvimState, read)),
        ];
        host.onGone = (why) => this.lost(why);
    }

    private dropHost() {
        for (const f of this.hostOff) f();
        this.hostOff = [];
        this.host?.dispose();
        this.host = null;
    }

    /** Neovim stopped mid-rep (`:q`, `ZZ`, a crash): say so in a line, and start the rep again on a fresh one. */
    private lost(why: string) {
        if (!this.rep) return;
        this.notice.textContent = why === "Neovim quit" ? "Neovim quit (:q), so the rep starts again." : `Neovim stopped (${why}), so the rep starts again.`;
        this.notice.hidden = false;
        setTimeout(() => (this.notice.hidden = true), 4000);
        if (this.opts.onLost) this.opts.onLost();
        else this.load(this.rep);
    }

    /** Says in the editor why the drill cannot run. */
    private unsupported(text: string) {
        this.words.textContent = text;
        this.words.className = "vd-error";
        this.box.dataset.error = "";
    }

    /** The space the grid may take, in pixels. */
    private area(): [number, number] {
        const pad = getComputedStyle(this.box);
        return [this.box.clientWidth - parseFloat(pad.paddingLeft) - parseFloat(pad.paddingRight), this.box.clientHeight - parseFloat(pad.paddingTop) - parseFloat(pad.paddingBottom)];
    }

    /** The rep's start as Neovim will show it (numbered lines, the cursor), painted until Neovim draws. */
    private preview(rep: RepSpec) {
        this.applyFont();
        const [w, h] = this.area();
        const [cols, rows] = gridFor(rep, this.canvas.fits(w, h));
        this.chrome = false;
        this.canvas.layout(cols, rows, w, h, false);
        const colors = drillColors(this.parent);
        const num = (c: string | undefined) => (c ? parseInt(c.slice(1), 16) : undefined);
        const g = new Grid();
        g.resize(cols, rows);
        g.fg = num(colors.Normal?.fg) ?? g.fg;
        g.bg = num(colors.Normal?.bg) ?? g.bg;
        g.hl.set(1, { foreground: num(colors.LineNr?.fg) });
        g.hl.set(2, { foreground: num(colors.EndOfBuffer?.fg) });
        const lines = bufferText(rep.start).split("\n");
        const width = numberWidth(lines.length);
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
        const host = this.host;
        if (!this.rep || !host) return;
        this.applyFont();
        const [w, h] = this.area();
        const [cols, rows] = gridFor(this.rep, this.canvas.fits(w, h));
        await host.resize(cols, rows);
        this.canvas.layout(cols, rows, w, h, this.chrome);
        this.box.dataset.fontSize = String(this.canvas.drawSize);
        this.box.dataset.grid = `${cols}x${rows}`;
        this.box.dataset.cell = `${this.canvas.cellW},${this.canvas.cellH}`;
        host.grid.all = true;
        this.canvas.paint(host.grid);
    }

    private layout() {
        if (this.rep && this.host && this.queue === null) this.size().catch(() => undefined);
    }

    /** The status line shows once there is more than one window (or tab). */
    private chromeFor(st: NvimState) {
        const chrome = (st.wins ?? 1) > 1 || (st.tabs ?? 1) > 1;
        if (chrome === this.chrome) return;
        this.chrome = chrome;
        this.layout();
    }

    /** The page's theme changed: Neovim's colours follow. */
    private async recolor() {
        const host = this.host;
        if (!host || this.queue !== null) return;
        await host.lua("Drill.colors(...)", drillColors(this.parent)).catch(() => undefined);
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
        if (!this.host) return;
        this.host.grid.dirty.add(this.host.grid.cursor.row);
        this.canvas.paint(this.host.grid);
    }

    /** A report from Neovim, idle again, having read `read` bytes of input. */
    private report(st: NvimState, read: number) {
        if (this.queue !== null || !this.rep) return;
        this.st = st;
        this.read = read;
        let n = 0;
        while (n < this.ends.length && this.ends[n]! <= read) n++;
        this.covered = n;
        const k = this.keys[n - 1];
        if (k) k.idle = st.idle;
        this.show();
        this.chromeFor(st);
        this.opts.onChange?.();
        if (!this.finished && !this.frozen && st.done && this.settled()) {
            this.finished = true;
            this.frozen = this.opts.freezeOnDone !== false;
            this.opts.onDone?.();
        }
    }

    private show() {
        if (this.box.dataset.error !== undefined) return;
        const text = this.st?.text ?? "";
        if (this.words.textContent !== text) this.words.textContent = text;
    }

    private send(k: string) {
        if (this.queue) {
            this.queue.push(k);
            return;
        }
        if (!this.host) return;
        this.last = this.host.input(inputNotation(k));
        this.ends.push(this.last);
    }

    private key(e: KeyboardEvent) {
        if (e.isComposing || e.key === "Process") return; // an input method's keys: its text comes with compositionend
        const k = vimKey(e);
        if (k === null) return;
        e.preventDefault();
        if (this.frozen) {
            e.stopPropagation();
            return;
        }
        let slow: "repeat" | "move" | "limit" | null = e.repeat && this.opts.blockMouse ? "repeat" : this.opts.blockArrows && MOVE_KEYS.has(k.replace(/^<C-/, "<")) ? "move" : null;
        if (!slow && this.tooOften(k)) slow = "limit";
        if (slow) {
            const coach = this.opts.habits === "coach";
            this.opts.onStopped?.(k, slow, coach);
            if (!coach) {
                e.stopPropagation();
                return;
            }
        }
        this.typed(k);
    }

    /** The repeat limit, where keys are commands: not in Insert or Replace mode or on the command line. */
    private tooOften(k: string): boolean {
        const mode = this.mode();
        if (!this.opts.limitRepeats || mode === "insert" || mode === "replace" || mode === "command" || this.rep?.repeats?.includes(k)) {
            this.limiter.reset();
            return false;
        }
        return this.limiter.over(k, performance.now());
    }

    private typed(k: string) {
        const mode = this.mode();
        const t: Typed = { key: k, t: performance.now(), text: mode === "insert" || mode === "replace" || mode === "command", idle: false };
        this.keys.push(t);
        this.opts.onKey?.(t);
        this.send(k);
    }

    /** Text that came without keydowns (an input method's, a paste): each character is a key. */
    private typedText(e: InputEvent) {
        if (e.isComposing) return;
        const text = this.input.value;
        this.input.value = "";
        if (!text || this.frozen) return;
        for (const ch of text) this.typed(ch === "\n" ? "<CR>" : ch);
    }

    private composed(e: CompositionEvent) {
        this.input.value = "";
        if (!e.data || this.frozen) return;
        for (const ch of e.data) this.typed(ch);
    }

    private mouse(e: MouseEvent) {
        if (this.frozen || !this.box.contains(e.target as Node)) return;
        e.preventDefault();
        this.input.focus();
        if (!this.opts.blockMouse) return this.click(e);
        // strict: the click focuses the editor but does not move its cursor; coach: it does, and is marked
        const coach = this.opts.habits === "coach";
        if (e.type === "mousedown") this.opts.onStopped?.("click", "mouse", coach);
        if (coach) this.click(e);
    }

    private click(e: MouseEvent) {
        if (e.type !== "mousedown" || this.queue || !this.host) return;
        const [row, col] = this.canvas.cellAt(e.clientX, e.clientY);
        this.last = this.host.click(row, col);
    }

    /** `normal`, `insert`, `visual`, `visual line`, `visual block`, `replace`; `command` on the command line. */
    mode(): string {
        const ui = this.host?.grid.mode ?? "normal";
        if (ui.startsWith("cmdline")) return "command";
        if (ui === "insert") return "insert";
        if (ui === "replace") return "replace";
        if (ui === "visual" || ui === "visual_select") return MODES[this.st?.mode?.[0] ?? "v"] ?? "visual";
        return "normal";
    }

    /** The rep is set up and Neovim has reported after all the input sent (it may be waiting mid-command). */
    settled(): boolean {
        return this.queue === null && this.read >= this.last && this.covered === this.ends.length;
    }

    /** Normal mode with nothing pending, after every key sent. */
    idle(): boolean {
        return !!this.st?.idle && this.settled();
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

    ready(): boolean {
        return this.queue === null && !!this.host;
    }

    feed(key: string) {
        this.send(key);
    }

    freeze(on = true) {
        this.frozen = on;
        if (on) this.input.blur();
    }

    focus() {
        if (!this.frozen) this.input.focus();
    }

    /** The Neovim of the rep in view (for checks and measuring). */
    neovim(): NeovimHost | null {
        return this.host;
    }

    destroy() {
        this.gen++;
        for (const f of this.off) f();
        this.dropHost();
        this.canvas.destroy();
        this.box.remove();
    }
}
