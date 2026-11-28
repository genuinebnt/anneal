// The drill's colours for Neovim's highlight groups, from the page's design tokens (web/src/styles/design.css), so
// the drill looks like the rest of anneal in light and dark. CSS colours (oklch, color-mix) become #rrggbb by
// painting them on a one-pixel canvas over the background they sit on.

export type HlSpec = { fg?: string; bg?: string; sp?: string; bold?: boolean; italic?: boolean; undercurl?: boolean; underline?: boolean; reverse?: boolean };

let canvas: CanvasRenderingContext2D | null = null;

/** A CSS colour as #rrggbb, blended over `under` when it is translucent. */
export function rgb(css: string, under = "#000000"): string {
    canvas ??= Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d", { willReadFrequently: true })!;
    canvas.fillStyle = under;
    canvas.fillRect(0, 0, 1, 1);
    canvas.fillStyle = "#000000";
    canvas.fillStyle = css;
    canvas.fillRect(0, 0, 1, 1);
    const [r, g, b] = canvas.getImageData(0, 0, 1, 1).data;
    return `#${[r, g, b].map((n) => n!.toString(16).padStart(2, "0")).join("")}`;
}

/** The highlight groups for an element's theme (its CSS custom properties). */
export function drillColors(el: Element): Record<string, HlSpec> {
    const cs = getComputedStyle(el);
    const v = (name: string, fallback: string) => cs.getPropertyValue(name).trim() || fallback;
    // the background the editor sits on: the nearest one painted
    let paintedOn: Element | null = el;
    while (paintedOn && /rgba\(0, 0, 0, 0\)|transparent/.test(getComputedStyle(paintedOn).backgroundColor)) paintedOn = paintedOn.parentElement;
    const bg = rgb(paintedOn ? getComputedStyle(paintedOn).backgroundColor : v("--bg", "#16161e"));
    const c = (name: string, fallback = "#c0caf5") => rgb(v(name, fallback), bg);
    const mix = (name: string, pct: number) => rgb(`color-mix(in oklab, ${v(name, "#888")} ${pct}%, transparent)`, bg);
    const fg = c("--fg");
    const dim = mix("--dim", 75);
    return {
        Normal: { fg, bg },
        NormalNC: { fg, bg },
        NormalFloat: { fg, bg: c("--raise") },
        LineNr: { fg: dim },
        LineNrAbove: { fg: dim },
        LineNrBelow: { fg: dim },
        CursorLineNr: { fg: c("--warn"), bold: true },
        SignColumn: { bg },
        FoldColumn: { fg: dim, bg },
        Folded: { fg: c("--mut"), bg: c("--raise") },
        EndOfBuffer: { fg: mix("--dim", 45) },
        NonText: { fg: mix("--dim", 60) },
        Whitespace: { fg: mix("--dim", 45) },
        StatusLine: { fg: c("--mut"), bg: c("--panel") },
        StatusLineNC: { fg: c("--dim"), bg: c("--panel") },
        WinSeparator: { fg: c("--line"), bg },
        VertSplit: { fg: c("--line"), bg },
        TabLine: { fg: c("--dim"), bg: c("--panel") },
        TabLineFill: { bg: c("--panel") },
        TabLineSel: { fg, bg },
        Visual: { bg: mix("--vc", 28) },
        Search: { fg, bg: mix("--warn", 30) },
        CurSearch: { fg: c("--on-acc"), bg: c("--acc") },
        IncSearch: { fg: c("--on-acc"), bg: c("--acc") },
        Substitute: { fg: c("--on-acc"), bg: c("--acc") },
        MatchParen: { bg: c("--line"), bold: true },
        Pmenu: { fg, bg: c("--raise") },
        PmenuSel: { fg, bg: mix("--acc", 30) },
        PmenuSbar: { bg: c("--raise") },
        PmenuThumb: { bg: c("--line") },
        Comment: { fg: c("--com"), italic: true },
        String: { fg: c("--str") },
        Character: { fg: c("--str") },
        Number: { fg: c("--num") },
        Float: { fg: c("--num") },
        Boolean: { fg: c("--num") },
        Constant: { fg: c("--num") },
        Keyword: { fg: c("--kw") },
        Statement: { fg: c("--kw") },
        Conditional: { fg: c("--kw") },
        Repeat: { fg: c("--kw") },
        Exception: { fg: c("--kw") },
        StorageClass: { fg: c("--kw") },
        Structure: { fg: c("--kw") },
        Operator: { fg },
        Type: { fg: c("--ty") },
        Typedef: { fg: c("--ty") },
        Function: { fg: c("--fn") },
        Identifier: { fg },
        PreProc: { fg: c("--mac") },
        Include: { fg: c("--kw") },
        Define: { fg: c("--mac") },
        Macro: { fg: c("--mac") },
        Special: { fg: c("--mac") },
        Delimiter: { fg },
        Title: { fg, bold: true },
        Directory: { fg: c("--fn") },
        Todo: { fg: c("--warn"), bold: true },
        Error: { fg: c("--bad") },
        ErrorMsg: { fg: c("--bad") },
        WarningMsg: { fg: c("--warn") },
        MoreMsg: { fg: c("--grn") },
        ModeMsg: { fg: c("--grn") },
        Question: { fg: c("--grn") },
        MsgArea: { fg },
        Cursor: { fg: bg, bg: fg },
        // where a move rep ends, and the lines an edit rep changes
        AnnealTarget: { undercurl: true, sp: c("--bad") },
        AnnealGoal: { bg: mix("--vc", 10) },
    };
}
