// Keyboard events in Vim's notation, the keys good habits stop, and the fingers and rows of the on-screen keyboard.

type KeyLike = { key: string; code?: string; ctrlKey: boolean; altKey: boolean; metaKey: boolean; getModifierState?: (k: string) => boolean };

const IGNORED = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Dead", "Unidentified", "Process", "Compose", "Fn", "OS", "Hyper", "Super"]);
const NAMED: Record<string, string> = {
    Escape: "<Esc>",
    Enter: "<CR>",
    Backspace: "<BS>",
    Tab: "<Tab>",
    Delete: "<Del>",
    ArrowLeft: "<Left>",
    ArrowRight: "<Right>",
    ArrowUp: "<Up>",
    ArrowDown: "<Down>",
    Home: "<Home>",
    End: "<End>",
    PageUp: "<PageUp>",
    PageDown: "<PageDown>",
    Insert: "<Insert>",
};

/** The character a key's position types with no modifier on a US layout: `KeyJ` j, `Digit7` 7, `BracketLeft` [. */
function plain(code: string | undefined): string | null {
    if (!code) return null;
    const m = /^(?:Key([A-Z])|Digit(\d))$/.exec(code);
    if (m) return (m[1] ?? m[2])!.toLowerCase();
    const other: Record<string, string> = { Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'", Backquote: "`", Comma: ",", Period: ".", Slash: "/", Space: " " };
    return other[code] ?? null;
}

/** The key an event types, in Vim notation (`w`, `<Esc>`, `<C-r>`), or null for a modifier alone, a ⌘ shortcut or a
 *  function key (the drill's own F5, F6 and F9). Space is `" "`. A character made with Option (macOS) or AltGr
 *  (Windows: Ctrl and Alt) is the character, as on a layout where they type `{ [ | ~`; Alt with a key's own
 *  character is an Alt chord. */
export function vimKey(e: KeyLike): string | null {
    if (IGNORED.has(e.key) || e.metaKey || /^F\d+$/.test(e.key)) return null;
    const named = NAMED[e.key];
    if (named) return e.ctrlKey ? `<C-${named.slice(1, -1)}>` : named;
    if ([...e.key].length !== 1) return null;
    const base = plain(e.code);
    const composed = e.altKey && (e.getModifierState?.("AltGraph") || (base !== null && e.key.toLowerCase() !== base && e.key !== base));
    if (composed) return e.key;
    if (e.ctrlKey) return `<C-${e.key.toLowerCase()}>`;
    if (e.altKey) return `<A-${e.key}>`;
    return e.key;
}

/** Keys good habits stop in drills: the arrows, Home and End, and paging. */
export const MOVE_KEYS = new Set(["<Left>", "<Right>", "<Up>", "<Down>", "<Home>", "<End>", "<PageUp>", "<PageDown>"]);

/** The finger that types a key, touch-typing style. */
const FINGERS: [string, string][] = [
    ["`1qaz~!QAZ", "left little finger"],
    ["2wsx@WSX", "left ring finger"],
    ["3edc#EDC", "left middle finger"],
    ["45rtfgvb$%RTFGVB", "left index finger"],
    ["67yuhjnm^&YUHJNM", "right index finger"],
    ["8ik,*IK<", "right middle finger"],
    ["9ol.(OL>", "right ring finger"],
    ["0p;/-[]'=\\)P:?_{}\"+|", "right little finger"],
];

export function finger(key: string): string | null {
    if (key === " " || key === "<Space>") return "a thumb";
    if (key === "<Esc>") return "left little finger, top corner";
    if (key === "<CR>") return "right little finger";
    const chord = /^<C-(.)>$/.exec(key);
    if (chord) return `Ctrl with the left little finger, then ${finger(chord[1]!) ?? "the key"}`;
    if ([...key].length !== 1) return null;
    return FINGERS.find(([keys]) => keys.includes(key))?.[1] ?? null;
}

/** The on-screen keyboard: rows of keys, with the width of the wide ones. */
export const KEY_ROWS: { k: string; w?: number }[][] = [
    [...["Esc", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="].map((k) => ({ k })), { k: "⌫", w: 1.5 }],
    [{ k: "Tab", w: 1.5 }, ...["q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "[", "]", "\\"].map((k) => ({ k }))],
    [{ k: "Ctrl", w: 2 }, ...["a", "s", "d", "f", "g", "h", "j", "k", "l", ";", "'"].map((k) => ({ k })), { k: "Enter", w: 2 }],
    [{ k: "Shift", w: 2.5 }, ...["z", "x", "c", "v", "b", "n", "m", ",", ".", "/"].map((k) => ({ k })), { k: "Shift", w: 2.5 }],
    [{ k: "Space", w: 7 }],
];

const SHIFTED: Record<string, string> = { "~": "`", "!": "1", "@": "2", "#": "3", $: "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0", _: "-", "+": "=", "{": "[", "}": "]", "|": "\\", ":": ";", '"': "'", "<": ",", ">": ".", "?": "/" };

/** The caps a key is typed with: `A` is Shift and a, `<C-r>` is Ctrl and r, `<Esc>` is Esc. */
export function capsFor(key: string): string[] {
    const named: Record<string, string> = { "<Esc>": "Esc", "<CR>": "Enter", "<BS>": "⌫", "<Tab>": "Tab", " ": "Space", "<Space>": "Space", "<lt>": "," };
    if (named[key]) return key === "<lt>" ? ["Shift", ","] : [named[key]];
    const chord = /^<C-(.)>$/.exec(key);
    if (chord) return ["Ctrl", ...capsFor(chord[1]!)];
    if ([...key].length !== 1) return [];
    if (SHIFTED[key]) return ["Shift", SHIFTED[key]];
    if (key.toLowerCase() !== key) return ["Shift", key.toLowerCase()];
    return [key];
}
