// Syntax colours for the Security section: C and C++, Python, assembly for every processor of the compiler bench, and the terminal,
// HTTP, SQL and bytecode that show up in a few lessons. The guide does not say what a block holds, so `langOf` reads it off the text.
// Every function returns HTML whose text is escaped; the classes are `h-*` (styles/security.css).

export type Lang = "c" | "py" | "asm" | "console" | "sh" | "http" | "sql" | "vm" | "html" | "";

export const LANG_NAME: Record<Lang, string> = { c: "C", py: "Python", asm: "Assembly", console: "Terminal", sh: "Terminal", http: "HTTP", sql: "SQL", vm: "Bytecode", html: "HTML", "": "Output" };

const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
export const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ESC[c]!);
const em = (c: string, s: string) => `<em class="h-${c}">${esc(s)}</em>`;
const words = (s: string) => new RegExp(`^(?:${s})$`);

const KW = {
    c: words("if|else|for|while|do|switch|case|default|return|break|continue|sizeof|struct|union|enum|typedef|static|const|extern|volatile|new|delete|virtual|class|public|private|override|goto"),
    py: words("import|from|def|return|if|elif|else|for|while|in|not|and|or|is|lambda|with|as|class|try|except|raise|pass|break|continue|global|yield|None|True|False|assert|del"),
};
const TYPES = words("int|char|unsigned|signed|long|short|void|float|double|bool|size_t|u?int(8|16|32|64)_t|FILE|HANDLE|DWORD");
const REGISTER = /^([re]?[abcd]x|[abcd][lh]|[re]?(si|di|sp|bp|ip)|[sd]il|[sb]pl|r\d{1,2}[dwb]?|[wx]\d{1,2}|[wx]zr|wsp|sp|lr|pc|ip|fp|a[0-7]|t[0-6]|s\d{1,2}|zero|ra|cl|[fgsdc]s|[AB]X|CX|SP|xmm\d+|cpsr)$/;
const SIZE = /^(BYTE|WORD|DWORD|QWORD|PTR|OFFSET|FLAT|SHORT|byte|word|dword|qword|ptr|offset|lsl|lsr|asr)$/;

/** The operands of an instruction. */
export const operands = (s: string) =>
    s.replace(/("(?:\\.|[^"\\])*")|([.\w$@?]+)|[^.\w$@?"]+|"/g, (t, q?: string, w?: string) => {
        if (q) return em("s", q);
        if (!w) return esc(t);
        if (REGISTER.test(w)) return em("t", w);
        if (SIZE.test(w)) return em("c", w);
        if (/^-?(0x[\da-f]+|\d+)$/i.test(w)) return em("n", w);
        return /[A-Za-z_]/.test(w) ? em("f", w) : esc(w);
    });

/** One line of assembly. */
export function asmLine(l: string): string {
    const label = l.match(/^([\w.$@?<>]+):(.*)$/);
    if (label) return `${em("f", label[1]!)}:${esc(label[2]!)}`;
    const op = l.match(/^(\s*)([.\w]+)(.*)$/);
    return op ? op[1] + em(op[2]!.startsWith(".") ? "c" : "k", op[2]!) + operands(op[3]!) : esc(l);
}

const PY = /"""|#.*|[rbf]{0,2}"(?:\\.|[^"\\])*"|[rbf]{0,2}'(?:\\.|[^'\\])*'|0x[\da-fA-F_]+|\b\d[\d.]*\b|[A-Za-z_]\w*|\s+|./g;
const C = /\/\*.*?\*\/|\/\*.*|\/\/.*|#\s*\w+|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|<[\w./]+\.h>|0x[\da-fA-F]+u?|\b\d[\d.]*[uUlLf]*\b|[A-Za-z_]\w*|\s+|./g;

/** What is still open at the end of a line: a block comment or a long string, until `close`. */
interface Open {
    close: string;
}

/** One line of C or Python. */
function codeLine(line: string, g: "c" | "py", open: Open): string {
    const inside = g === "py" ? "s" : "c";
    let out = "";
    let l = line;
    if (open.close) {
        const end = l.indexOf(open.close);
        if (end < 0) return em(inside, l);
        out = em(inside, l.slice(0, end + open.close.length));
        l = l.slice(end + open.close.length);
        open.close = "";
    }
    let quoted = false;
    return (
        out +
        l.replace(g === "py" ? PY : C, (t: string, at: number) => {
            if (quoted) return "";
            if (t === '"""') {
                const end = l.indexOf('"""', at + 3);
                quoted = true;
                if (end < 0) open.close = '"""';
                return em("s", end < 0 ? l.slice(at) : l.slice(at, end + 3));
            }
            if (/^(\/\/|\/\*)/.test(t) || (g === "py" && t[0] === "#")) {
                if (t.startsWith("/*") && !t.endsWith("*/")) open.close = "*/";
                return em("c", t);
            }
            if (t[0] === "#") return em("k", t);
            if (/^[rbf]{0,2}["']|^<\w.*>$/.test(t)) return em("s", t);
            if (/^\d/.test(t)) return em("n", t);
            if (/^\s/.test(t)) return t;
            if (KW[g].test(t)) return em("k", t);
            if (g === "c" && TYPES.test(t)) return em("t", t);
            return /^[A-Za-z_]\w*$/.test(t) && /^\s*\(/.test(l.slice(at + t.length)) ? em("f", t) : esc(t);
        })
    );
}

const tags = (l: string) =>
    l
        .split(/(<\/?\w+>|&\w+;)/)
        .map((t, i) => (i % 2 ? em(t[0] === "<" ? "k" : "n", t) : esc(t)))
        .join("");

/** The languages that show up once or twice. */
const RARE: Partial<Record<Lang, (l: string) => string>> = {
    console: (l) => {
        const m = l.match(/^(\$|\(gdb\)|\(lldb\)|aaa|afl\S*)( ?)(.*)$/);
        return m ? em("k", m[1]!) + m[2] + esc(m[3]!) : em("o", l);
    },
    sh: (l) => {
        const m = l.match(/^(\S+)(.*)$/);
        return m ? em("f", m[1]!) + esc(m[2]!) : esc(l);
    },
    http: (l) => {
        const ask = l.match(/^(GET|POST|PUT)( \S+ )(HTTP\S+)$/);
        if (ask) return em("k", ask[1]!) + em("s", ask[2]!) + em("c", ask[3]!);
        const answer = l.match(/^(HTTP\S+ )(\d+)(.*)$/);
        if (answer) return em("c", answer[1]!) + em("n", answer[2]!) + esc(answer[3]!);
        const head = l.match(/^([\w-]+)(: )(.*)$/);
        return head ? em("f", head[1]!) + head[2] + esc(head[3]!) : em("s", l);
    },
    sql: (l) =>
        /^select/i.test(l)
            ? l.replace(/('[^']*')|(\b(?:select|from|where|and|or|like)\b)|(\d+)|[^'\w]+|\w+|'/gi, (t, q?: string, k?: string, n?: string) => (q ? em("s", q) : k ? em("k", k) : n ? em("n", n) : esc(t)))
            : em("o", l),
    vm: (l) => {
        const m = l.match(/^(\w+)(\s+)(\w+)(\s+)(.*)$/);
        if (!m) return esc(l);
        return em("c", m[1]!) + m[2] + em("k", m[3]!) + m[4] + m[5]!.replace(/(0x[\da-f]+|\b\d+\b)|(\br\d\b)|[^\w]+|\w+/g, (t, n?: string, r?: string) => (n ? em("n", n) : r ? em("t", r) : esc(t)));
    },
    html: (l) => {
        const m = l.match(/^(\S+)(\s+)(.*)$/);
        return m ? em("f", m[1]!) + m[2] + tags(m[3]!) : tags(l);
    },
};

/** What a block of the guide holds. */
export function langOf(t: string): Lang {
    if (/^(GET|POST|PUT) \S+ HTTP|^HTTP\/1/.test(t)) return "http";
    if (/^select .* from /i.test(t)) return "sql";
    if (/^[\da-f]{2} {2}\w+ {2}/.test(t)) return "vm";
    if (/^\/\S+\s+<\w+>/.test(t)) return "html";
    if (/^(\$ |\((gdb|lldb)\) )/m.test(t)) return "console";
    if (/^(sudo|brew|wsl|codesign|xcode-select|powershell|Write-Output)\b/.test(t)) return "sh";
    if (/^\s*(movzx|movabs|mov|push|lea|sub|MOVQ|cmp)\s/m.test(t)) return "asm";
    if (/^\s*(import|from|def|with|for \w+.* in|print\(|code = |db\.)/m.test(t) || /bytes\.fromhex|^"""/.test(t)) return "py";
    if (/#include|^\s*(static |const )?(int|char|unsigned|struct|long|void|double|class)\b|for \(;;\)|^if \(/m.test(t)) return "c";
    return "";
}

export const isCpp = (t: string) => /\b(virtual|class|new|delete)\b|struct \w+ : /.test(t);
/** C that defines a function, which Compiler Explorer can build on its own. */
export const isFunction = (t: string) => /\w+\s*\([^;{]*\)\s*\{/.test(t) && !/^\s*(for|if|while|switch) ?\(/.test(t);

/** A whole block, one `.hx-l` per line (a stylesheet counter numbers them). A comment at the end of an assembly line is there twice:
 *  beside it on a wide screen, above it on a phone. */
export function highlight(t: string, g: Lang): string {
    const open: Open = { close: "" };
    return t
        .replace(/\n$/, "")
        .split("\n")
        .map((l) => {
            let above = "";
            let html: string;
            const noted = g === "asm" ? l.match(/^(\s*)(\S.*?)(\s+)(;.*)$/) : null;
            if (noted) {
                above = `<span class="cu">${noted[1]}${em("c", noted[4]!)}\n</span>`;
                html = `${asmLine(noted[1]! + noted[2]!)}<span class="cm">${noted[3]}${em("c", noted[4]!)}</span>`;
            } else if (g === "asm") html = asmLine(l);
            else if (g === "c" || g === "py") html = codeLine(l, g, open);
            else html = RARE[g]?.(l) ?? esc(l);
            return `${above}<span class="hx-l">${html}\n</span>`;
        })
        .join("");
}

/** Code as one piece of HTML for each line, with nothing around them. */
export function codeLines(t: string, g: "c" | "py" = "c"): string[] {
    const open: Open = { close: "" };
    return t.split("\n").map((l) => codeLine(l, g, open));
}

/** The address of Compiler Explorer with this code and these compilers (its id, the flags) already filled in. */
export function explorerLink(source: string, compilers: { id: string; options: string }[], language: "c" | "c++" = "c"): string {
    const state = JSON.stringify({ sessions: [{ id: 1, language, source, compilers }] }).replace(/[\u007F-\uFFFF]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
    return `https://godbolt.org/clientstate/${encodeURIComponent(btoa(state))}`;
}
