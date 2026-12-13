// Paints Neovim's grid on a canvas in the page's editor font: dirty rows only, each run of cells in one highlight
// drawn at once when ligatures are on (a monospace ligature keeps the cells' width) and cell by cell when they are
// off, so the text sits exactly on Neovim's columns. Only what the drill needs is shown: the text rows; the status
// line when there is more than one window (one window's name is already the drill's own tab); and the command line
// in a strip at the bottom, only while it holds something (a command being typed, a message). Neovim still has every
// row, so a rep whose result depends on the screen sees the checker's screen.
import type { Grid, HlAttr } from "./grid.ts";

export type Font = { family: string; size: number; lineHeight: number; ligatures: boolean };

const hex = (n: number) => `#${(n >>> 0).toString(16).padStart(6, "0").slice(-6)}`;

export class GridCanvas {
    readonly canvas: HTMLCanvasElement;
    /** The command line, shown only while it holds something. */
    readonly cmd: HTMLCanvasElement;
    private readonly ctx: CanvasRenderingContext2D;
    private readonly cctx: CanvasRenderingContext2D;
    private font: Font = { family: "monospace", size: 16, lineHeight: 1.5, ligatures: false };
    /** The font size actually drawn (smaller than the setting when a fixed-size screen must fit). */
    drawSize = 16;
    cellW = 9.6;
    cellH = 24;
    private dpr = 1;
    private cols = 0;
    private rows = 0;
    /** The status line row is shown (more than one window, or tabs). */
    private chrome = false;
    focused = false;

    constructor(parent: HTMLElement) {
        this.canvas = document.createElement("canvas");
        this.canvas.className = "vd-canvas";
        this.canvas.setAttribute("aria-hidden", "true");
        this.canvas.style.display = "block";
        parent.appendChild(this.canvas);
        this.cmd = document.createElement("canvas");
        this.cmd.className = "vd-cmd";
        this.cmd.setAttribute("aria-hidden", "true");
        this.cmd.hidden = true;
        parent.appendChild(this.cmd);
        this.ctx = this.canvas.getContext("2d", { alpha: false })!;
        this.cctx = this.cmd.getContext("2d", { alpha: false })!;
    }

    setFont(font: Font) {
        this.font = font;
        this.measure(font.size);
    }

    private measure(size: number) {
        this.drawSize = size;
        this.ctx.font = this.fontCss(false, false);
        this.cellW = this.ctx.measureText("M".repeat(20)).width / 20;
        this.cellH = Math.round(size * this.font.lineHeight);
    }

    private fontCss(bold: boolean, italic: boolean) {
        return `${italic ? "italic " : ""}${bold ? "600 " : ""}${this.drawSize}px ${this.font.family}`;
    }

    /** The grid that fits `w` by `h` pixels at the set font: [columns, rows] (the status and command lines, hidden
     *  in a one-window rep, come on top of the rows that fit). */
    fits(w: number, h: number): [number, number] {
        this.measure(this.font.size);
        return [Math.max(20, Math.floor(w / this.cellW)), Math.max(5, Math.floor(h / this.cellH)) + 2];
    }

    /** The rows painted on the main canvas: all but the command line, and but the status line unless `chrome`. */
    private shown() {
        return Math.max(1, this.rows - (this.chrome ? 1 : 2));
    }

    /** Sizes the canvas for a `cols` by `rows` grid inside `w` by `h` pixels, shrinking the font if it must. */
    layout(cols: number, rows: number, w: number, h: number, chrome: boolean) {
        this.cols = cols;
        this.rows = rows;
        this.chrome = chrome;
        this.measure(this.font.size);
        const scale = Math.min(1, w / (cols * this.cellW), h / (this.shown() * this.cellH));
        if (scale < 1) this.measure(Math.max(6, Math.floor(this.font.size * scale * 10) / 10));
        this.dpr = window.devicePixelRatio || 1;
        const cw = Math.ceil(cols * this.cellW);
        const ch = this.shown() * this.cellH;
        this.canvas.style.width = `${cw}px`;
        this.canvas.style.height = `${ch}px`;
        this.canvas.width = Math.ceil(cw * this.dpr);
        this.canvas.height = Math.ceil(ch * this.dpr);
        this.cmd.style.width = `${cw}px`;
        this.cmd.style.height = `${this.cellH}px`;
        this.cmd.width = Math.ceil(cw * this.dpr);
        this.cmd.height = Math.ceil(this.cellH * this.dpr);
    }

    /** Paints what changed since the last paint (everything after a resize or a colour change). */
    paint(g: Grid) {
        for (const c of [this.ctx, this.cctx]) {
            c.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
            c.textBaseline = "middle";
        }
        const rows = g.all ? [...Array(g.height).keys()] : [...g.dirty];
        g.all = false;
        g.dirty.clear();
        const last = g.height - 1;
        for (const r of rows) {
            if (r === last) this.row(this.cctx, g, r, 0);
            else if (r < this.shown()) this.row(this.ctx, g, r, r * this.cellH);
        }
        // the command line while it is in use: a command typed, a search, a message
        const text = g.rowText(last).trim();
        this.cmd.hidden = !(g.mode.startsWith("cmdline") || text !== "");
        this.cursor(g);
    }

    private colors(g: Grid, id: number): { fg: number; bg: number; sp: number; a: HlAttr } {
        const a = g.hl.get(id) ?? {};
        let fg = a.foreground ?? g.fg;
        let bg = a.background ?? g.bg;
        if (a.reverse) [fg, bg] = [bg, fg];
        return { fg, bg, sp: a.special ?? (a.undercurl ? g.sp : fg), a };
    }

    private row(ctx: CanvasRenderingContext2D, g: Grid, r: number, y: number) {
        const cells = g.cells[r];
        if (!cells) return;
        let c = 0;
        while (c < g.width) {
            const id = cells[c]![1];
            let end = c + 1;
            while (end < g.width && cells[end]![1] === id) end++;
            const { fg, bg, sp, a } = this.colors(g, id);
            const x = c * this.cellW;
            const w = (end - c) * this.cellW;
            ctx.fillStyle = hex(bg);
            ctx.fillRect(Math.floor(x), y, Math.ceil(w) + 1, this.cellH);
            ctx.fillStyle = hex(fg);
            ctx.font = this.fontCss(!!a.bold, !!a.italic);
            const mid = y + this.cellH / 2;
            if (this.font.ligatures) {
                const text = cells.slice(c, end).map(([t]) => t).join("");
                if (text.trim()) ctx.fillText(text, x, mid);
            } else {
                for (let i = c; i < end; i++) {
                    const t = cells[i]![0];
                    if (t && t !== " ") ctx.fillText(t, i * this.cellW, mid);
                }
            }
            if (a.underline || a.undercurl || a.strikethrough) {
                ctx.strokeStyle = hex(a.strikethrough ? fg : sp);
                ctx.lineWidth = a.undercurl ? 1.5 : 1;
                ctx.beginPath();
                const base = a.strikethrough ? mid : y + this.cellH - 3;
                if (a.undercurl) {
                    for (let px = x; px <= x + w; px += 2) ctx.lineTo(px, base + Math.sin((px - x) / 2) * 1.5);
                } else {
                    ctx.moveTo(x, base);
                    ctx.lineTo(x + w, base);
                }
                ctx.stroke();
            }
            c = end;
        }
    }

    private cursor(g: Grid) {
        const { row, col } = g.cursor;
        const cell = g.cells[row]?.[col];
        if (!cell) return;
        const onCmd = row === g.height - 1;
        if (!onCmd && row >= this.shown()) return;
        const ctx = onCmd ? this.cctx : this.ctx;
        const x = col * this.cellW;
        const y = onCmd ? 0 : row * this.cellH;
        const { shape, percent, attr } = g.cursorShape();
        // the mode's cursor colour (Neovim's Cursor group), else the text's colours swapped
        const under = this.colors(g, cell[1]);
        const own = attr ? g.hl.get(attr) : undefined;
        const fill = own?.background ?? under.fg;
        const text = own?.foreground ?? under.bg;
        ctx.fillStyle = hex(fill);
        if (!this.focused) {
            ctx.strokeStyle = hex(fill);
            ctx.lineWidth = 1;
            ctx.strokeRect(x + 0.5, y + 0.5, this.cellW - 1, this.cellH - 1);
            return;
        }
        if (shape === "vertical") {
            ctx.fillRect(x, y, Math.max(2, (this.cellW * percent) / 100), this.cellH);
        } else if (shape === "horizontal") {
            const h = Math.max(2, (this.cellH * percent) / 100);
            ctx.fillRect(x, y + this.cellH - h, this.cellW, h);
        } else {
            ctx.fillRect(x, y, this.cellW, this.cellH);
            ctx.fillStyle = hex(text);
            ctx.font = this.fontCss(false, false);
            if (cell[0] && cell[0] !== " ") ctx.fillText(cell[0], x, y + this.cellH / 2);
        }
    }

    /** The cell under a point in the canvas, for clicks. */
    cellAt(clientX: number, clientY: number): [number, number] {
        const r = this.canvas.getBoundingClientRect();
        return [Math.floor((clientY - r.top) / this.cellH), Math.floor((clientX - r.left) / this.cellW)];
    }

    /** The size the grid has now: [columns, rows]. */
    size(): [number, number] {
        return [this.cols, this.rows];
    }

    destroy() {
        this.canvas.remove();
        this.cmd.remove();
    }
}
