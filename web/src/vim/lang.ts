// The language of a rep's text, guessed once for both the colours and the buffer line's file name.

export type Lang = "rust" | "python" | "sql" | "ts" | "markdown" | "toml" | "yaml" | "text";

const RULES: [Lang, RegExp][] = [
    ["rust", /\b(fn|let|impl|pub|use|struct|enum|match)\b|::|->/],
    ["python", /^\s*(def|class|import|from)\b/m],
    ["sql", /^\s*(SELECT|CREATE|INSERT|UPDATE)\b/im],
    ["ts", /^\s*(const|function|export|interface)\b/m],
    ["markdown", /^\s*#{1,3} |^\s*- \[/m],
    ["toml", /^\s*\[[\w.-]+\]\s*$/m],
    ["yaml", /^\s*\w+:\s/m],
];

export const guessLanguage = (text: string): Lang => RULES.find(([, re]) => re.test(text))?.[0] ?? "text";

const FILES: Record<Lang, string> = { rust: "main.rs", python: "app.py", sql: "query.sql", ts: "index.ts", markdown: "notes.md", toml: "config.toml", yaml: "config.yaml", text: "scratch.txt" };

/** A file name for the buffer line, from the text: `main.rs`, `app.py`, `notes.md`. */
export const fileFor = (text: string) => FILES[guessLanguage(text)];
