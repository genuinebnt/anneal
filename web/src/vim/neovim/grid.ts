// The screen Neovim draws, kept from its `redraw` events (the ext_linegrid UI protocol, `:h ui-linegrid`): one grid of
// cells, each a text and a highlight id, the highlights' attributes, the default colours, the cursor and the mode's
// cursor shape. The renderer paints from it; it knows nothing of the DOM, so it can be tested in Node.

export type HlAttr = {
    foreground?: number;
    background?: number;
    special?: number;
    reverse?: boolean;
    italic?: boolean;
    bold?: boolean;
    underline?: boolean;
    undercurl?: boolean;
    strikethrough?: boolean;
    blend?: number;
};

export type ModeInfo = { name?: string; cursor_shape?: "block" | "horizontal" | "vertical"; cell_percentage?: number; attr_id?: number };

export class Grid {
    width = 0;
    height = 0;
    /** Rows of cells: [text, hl id]; a wide character's second cell is "". */
    cells: [string, number][][] = [];
    hl = new Map<number, HlAttr>();
    fg = 0xffffff;
    bg = 0x000000;
    sp = 0xff0000;
    cursor = { row: 0, col: 0 };
    modeInfo: ModeInfo[] = [];
    mode = "normal";
    modeIdx = 0;
    /** Rows changed since the last paint. */
    dirty = new Set<number>();
    /** Everything must be painted again (resize, colours). */
    all = true;

    resize(width: number, height: number) {
        this.width = width;
        this.height = height;
        this.cells = Array.from({ length: height }, () => blank(width));
        this.all = true;
    }

    /** Applies one `redraw` notification's events; returns true when a `flush` ended them (the screen is consistent). */
    apply(events: unknown[]): boolean {
        let flushed = false;
        for (const ev of events as [string, ...unknown[][]][]) {
            const [name, ...calls] = ev;
            for (const a of calls) {
                switch (name) {
                    case "grid_resize":
                        this.resize(a[1] as number, a[2] as number);
                        break;
                    case "default_colors_set":
                        if ((a[0] as number) >= 0) this.fg = a[0] as number;
                        if ((a[1] as number) >= 0) this.bg = a[1] as number;
                        if ((a[2] as number) >= 0) this.sp = a[2] as number;
                        this.all = true;
                        break;
                    case "hl_attr_define":
                        this.hl.set(a[0] as number, (a[1] ?? {}) as HlAttr);
                        this.all = true;
                        break;
                    case "grid_clear":
                        this.cells = Array.from({ length: this.height }, () => blank(this.width));
                        this.all = true;
                        break;
                    case "grid_cursor_goto":
                        this.dirty.add(this.cursor.row);
                        this.cursor = { row: a[1] as number, col: a[2] as number };
                        this.dirty.add(this.cursor.row);
                        break;
                    case "mode_info_set":
                        this.modeInfo = (a[1] ?? []) as ModeInfo[];
                        break;
                    case "mode_change":
                        this.mode = a[0] as string;
                        this.modeIdx = a[1] as number;
                        this.dirty.add(this.cursor.row);
                        break;
                    case "grid_line":
                        this.line(a[1] as number, a[2] as number, a[3] as unknown[][]);
                        break;
                    case "grid_scroll":
                        this.scroll(a[1] as number, a[2] as number, a[3] as number, a[4] as number, a[5] as number);
                        break;
                    case "flush":
                        flushed = true;
                        break;
                }
            }
        }
        return flushed;
    }

    private line(row: number, col: number, cells: unknown[][]) {
        const r = this.cells[row];
        if (!r) return;
        let c = col;
        let hl = 0;
        for (const cell of cells) {
            const text = cell[0] as string;
            if (cell[1] !== undefined) hl = cell[1] as number;
            const rep = (cell[2] as number | undefined) ?? 1;
            for (let i = 0; i < rep && c < this.width; i++) r[c++] = [text, hl];
        }
        this.dirty.add(row);
    }

    private scroll(top: number, bot: number, left: number, right: number, rows: number) {
        if (rows > 0) {
            for (let y = top; y < bot - rows; y++) for (let x = left; x < right; x++) this.cells[y]![x] = this.cells[y + rows]![x]!;
        } else if (rows < 0) {
            for (let y = bot - 1; y >= top - rows; y--) for (let x = left; x < right; x++) this.cells[y]![x] = this.cells[y + rows]![x]!;
        }
        for (let y = top; y < bot; y++) this.dirty.add(y);
    }

    /** The text of a row, for tests and for finding how wide the drawn text is. */
    rowText(row: number): string {
        return (this.cells[row] ?? []).map(([t]) => t).join("");
    }

    /** The cursor's shape in the current mode, and the highlight it is drawn in (0: the text's colours swapped). */
    cursorShape(): { shape: "block" | "horizontal" | "vertical"; percent: number; attr: number } {
        const mi = this.modeInfo[this.modeIdx] ?? {};
        return { shape: mi.cursor_shape ?? "block", percent: mi.cell_percentage ?? 100, attr: mi.attr_id ?? 0 };
    }
}

function blank(width: number): [string, number][] {
    return Array.from({ length: width }, () => [" ", 0] as [string, number]);
}
