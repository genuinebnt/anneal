// Paints Neovim's grid on a canvas in the page's editor font: dirty rows only, each run of cells in one highlight
// drawn at once when ligatures are on (a monospace ligature keeps the cells' width) and cell by cell when they are
// off, so the text sits exactly on Neovim's columns.
import type { Grid, HlAttr } from "./grid.ts";

export type Font = { family: string; size: number; lineHeight: number; ligatures: boolean };

const hex = (n: number) => `#${(n >>> 0).toString(16).padStart(6, "0").slice(-6)}`;

export class GridCanvas {
    readonly canvas: HTMLCanvasElement;
    private readonly ctx: CanvasRenderingContext2D;
    private font: Font = { family: "monospace", size: 16, lineHeight: 1.5, ligatures: false };
    /** The font size actually drawn (smaller than the setting when a fixed-size screen must fit). */
    private drawSize = 16;
    cellW = 9.6;
    cellH = 24;
    private dpr = 1;
    focused = false;

    constructor(parent: HTMLElement) {
        this.canvas = document.createElement("canvas");
        this.canvas.className = "vd-canvas";
        this.canvas.setAttribute("aria-hidden", "true");
        this.canvas.style.display = "block";
        parent.appendChild(this.canvas);
        this.ctx = this.canvas.getContext("2d", { alpha: false })!;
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

    /** The grid that fits `w` by `h` pixels at the set font: [columns, rows]. */
    fits(w: number, h: number): [number, number] {
        this.measure(this.font.size);
        return [Math.max(20, Math.floor(w / this.cellW)), Math.max(5, Math.floor(h / this.cellH))];
    }

    /** Sizes the canvas for a `cols` by `rows` grid inside `w` by `h` pixels, shrinking the font if it must. */
    layout(cols: number, rows: number, w: number, h: number) {
        this.measure(this.font.size);
        const scale = Math.min(1, w / (cols * this.cellW), h / (rows * this.cellH));
        if (scale < 1) this.measure(Math.max(6, Math.floor(this.font.size * scale * 10) / 10));
        this.dpr = window.devicePixelRatio || 1;
        const cw = Math.ceil(cols * this.cellW);
        const ch = rows * this.cellH;
        this.canvas.style.width = `${cw}px`;
        this.canvas.style.height = `${ch}px`;
        this.canvas.width = Math.ceil(cw * this.dpr);
        this.canvas.height = Math.ceil(ch * this.dpr);
    }

    /** Paints what changed since the last paint (everything after a resize or a colour change). */
    paint(g: Grid) {
        const ctx = this.ctx;
        ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
        ctx.textBaseline = "middle";
        const rows = g.all ? [...Array(g.height).keys()] : [...g.dirty];
        g.all = false;
        g.dirty.clear();
        for (const r of rows) this.row(g, r);
        this.cursor(g);
    }

    private colors(g: Grid, id: number): { fg: number; bg: number; sp: number; a: HlAttr } {
        const a = g.hl.get(id) ?? {};
        let fg = a.foreground ?? g.fg;
        let bg = a.background ?? g.bg;
        if (a.reverse) [fg, bg] = [bg, fg];
        return { fg, bg, sp: a.special ?? (a.undercurl ? g.sp : fg), a };
    }

    private row(g: Grid, r: number) {
        const cells = g.cells[r];
        if (!cells) return;
        const ctx = this.ctx;
        const y = r * this.cellH;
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
        const ctx = this.ctx;
        const { fg, bg } = this.colors(g, cell[1]);
        const x = col * this.cellW;
        const y = row * this.cellH;
        const { shape, percent } = g.cursorShape();
        ctx.fillStyle = hex(fg);
        if (!this.focused) {
            ctx.strokeStyle = hex(fg);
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
            ctx.fillStyle = hex(bg);
            ctx.font = this.fontCss(false, false);
            if (cell[0] && cell[0] !== " ") ctx.fillText(cell[0], x, y + this.cellH / 2);
        }
    }

    /** The cell under a point in the canvas, for clicks. */
    cellAt(clientX: number, clientY: number): [number, number] {
        const r = this.canvas.getBoundingClientRect();
        return [Math.floor((clientY - r.top) / this.cellH), Math.floor((clientX - r.left) / this.cellW)];
    }

    destroy() {
        this.canvas.remove();
    }
}
