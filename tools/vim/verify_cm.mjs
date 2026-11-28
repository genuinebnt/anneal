#!/usr/bin/env node
// Runs every Vim tutor rep's par through the browser's Vim engine (@replit/codemirror-vim, in the drill editor of
// web/src/vim/engine.ts) in a headless Chrome, typing the keys for real, and lists the reps that do not end the way they do
// in Neovim (tools/vim/verify.py). Those must not be served as browser drills: the list is written to
// content/vim/browser_skip.json, which the app reads (they are shown as reps to do in your own Neovim).
//
//     node tools/vim/verify_cm.mjs            # every track; rewrites content/vim/browser_skip.json
//     node tools/vim/verify_cm.mjs vim-basics # one track, and only print
//     E2E_CHROME=1 node tools/vim/verify_cm.mjs  # use the installed Chrome instead of Playwright's Chromium
//
// Needs `pnpm install` in web/. Python 3.11+ (tomllib) reads the lesson files.
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const web = join(root, "web");
const require = createRequire(join(web, "package.json"));
const { createServer } = await import(pathToFileURL(require.resolve("vite")).href);
const { chromium } = require("@playwright/test");
const only = process.argv[2] ?? null;

// the reps, read by Python (tomllib) the way verify.py reads them
const reps = JSON.parse(
    execFileSync("python3", ["-c", `
import json, pathlib, sys, tomllib
# set-up and checks only a real Neovim has (content/vim/README.md, "Files, marks and windows"); the app serves these reps
# as reps for your own Neovim without running them here (crates/content/src/vim.rs, needs_neovim)
NEOVIM = ("files", "alternate", "marks", "windows", "expect_files", "end_file", "end_alternate", "layout", "end_window", "tabs", "top_line", "equal")
out = []
for path in sorted(pathlib.Path(sys.argv[1]).rglob("*.toml")):
    if path.name.startswith("_"):
        continue
    lesson = tomllib.loads(path.read_text())
    for i, rep in enumerate(lesson.get("rep", []), 1):
        neovim = any(k in rep for k in NEOVIM)
        out.append({"id": f"{lesson['id']}#{i}", "path": str(path), "verify": rep.get("verify", True), "neovim": neovim, "start": rep["start"], "cursor": rep["cursor"],
                    "expect": rep.get("expect"), "target": rep.get("target"), "par": rep["par"]})
print(json.dumps(out))
`, join(root, "content", "vim", "tracks")], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }),
).filter((r) => r.verify && (!only || r.path.includes(`/${only}/`)));
const neovim = reps.filter((r) => r.neovim);
reps.splice(0, reps.length, ...reps.filter((r) => !r.neovim));

// par → keys, as verify.py reads it
const { parKeys, parTokens } = await import(pathToFileURL(join(web, "src", "vim", "par.ts")).href);

// Keys whose result depends on the window's height: Neovim checked them in its 24-row screen, and the app serves such reps
// for your own Neovim (crates/content/src/vim.rs, uses_screen), so they are not run here.
const SCREEN = new Set(["H", "M", "L", "<C-d>", "<C-u>", "<C-f>", "<C-b>", "<C-e>", "<C-y>", "zt", "zz", "zb", "z.", "z-", "z<CR>"]);
const usesScreen = (par) =>
    parTokens(par).some((t) => {
        if (t.text) return false;
        const k = t.keys.replace(/^"./, "").replace(/^[1-9]\d*/, "");
        return SCREEN.has(k) || (k.length === 2 && "dcyv".includes(k[0]) && "HML".includes(k[1]));
    });
const screen = reps.filter((r) => usesScreen(r.par));
reps.splice(0, reps.length, ...reps.filter((r) => !usesScreen(r.par)));

/** A Vim key as Playwright presses it. */
function press(k) {
    const named = { "<Esc>": "Escape", "<CR>": "Enter", "<Enter>": "Enter", "<BS>": "Backspace", "<Tab>": "Tab", "<Space>": " ", "<Del>": "Delete", "<lt>": "<" };
    if (named[k]) return { press: named[k] };
    const chord = /^<C-(.+)>$/.exec(k);
    if (chord) return { press: `Control+${chord[1] === "[" ? "BracketLeft" : chord[1] === "^" ? "Digit6" : chord[1]}` };
    if (/^<.+>$/.test(k)) return { press: k.slice(1, -1) };
    return { type: k };
}

const html = `<!doctype html><html><head><meta charset="utf-8"></head><body><div id="host" style="width:1400px;height:640px"></div><script type="module" src="/src/vim/check.ts"></script></body></html>`;
const server = await createServer({
    root: web,
    configFile: false,
    logLevel: "error",
    server: { host: "127.0.0.1", port: 0 },
    plugins: [{
        name: "vim-check",
        configureServer(s) {
            s.middlewares.use(async (req, res, next) => {
                if (req.url !== "/__vimcheck") return next();
                res.setHeader("content-type", "text/html");
                res.end(await s.transformIndexHtml(req.url, html));
            });
        },
    }],
});
await server.listen();
const url = `http://127.0.0.1:${server.httpServer.address().port}/__vimcheck`;
const browser = await chromium.launch(process.env.E2E_CHROME ? { channel: "chrome" } : {}).catch(() => chromium.launch({ channel: "chrome" }));
// the drill's own size: a full-width editor in a 1440 by 900 window
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.goto(url);
await page.waitForFunction(() => window.vimCheck !== undefined);

const lines = (t) => (t.endsWith("\n") ? t.slice(0, -1) : t);
const differs = [];
for (const rep of reps) {
    await page.evaluate((r) => window.vimCheck.load({ start: r.start, cursor: r.cursor, expect: r.expect ?? null, target: r.target ?? null }), rep);
    let error = null;
    try {
        for (const k of parKeys(rep.par)) {
            const p = press(k);
            if (p.type) await page.keyboard.type(p.type);
            else await page.keyboard.press(p.press);
        }
        await page.waitForTimeout(20);
    } catch (e) {
        error = String(e);
    }
    const got = await page.evaluate(() => window.vimCheck.state());
    if (got.done && !error) continue;
    const why = [];
    if (error) why.push(`error: ${error}`);
    if (got.mode !== "normal" || !got.idle) why.push(`ends in ${got.mode}${got.idle ? "" : " with keys pending"}`);
    if (rep.expect != null && got.text !== lines(rep.expect)) why.push(`text differs:\n      want ${JSON.stringify(lines(rep.expect).split("\n"))}\n      got  ${JSON.stringify(got.text.split("\n"))}`);
    if (rep.target && (got.cursor[0] !== rep.target[0] || got.cursor[1] !== rep.target[1])) why.push(`cursor ${JSON.stringify(got.cursor)}, want ${JSON.stringify(rep.target)}`);
    differs.push({ id: rep.id, par: rep.par, why: why.join("\n") });
    console.log(`DIFFERS ${rep.id} (${rep.path.slice(root.length + 1)})\n    par ${rep.par}\n    ${why.join("\n    ")}`);
}
await browser.close();
await server.close();
console.log(`${reps.length} reps run in the browser, ${differs.length} differ from Neovim; not run here: ${neovim.length} set up files, marks or windows, ${screen.length} depend on the screen's height`);
if (!only) {
    const file = join(root, "content", "vim", "browser_skip.json");
    const body = {
        about: "Reps whose par does not finish in the browser's Vim engine the way it does in Neovim, so they are not served as browser drills. Written by tools/vim/verify_cm.mjs; do not edit.",
        reps: differs.map(({ id, par, why }) => ({ id, par, why })),
    };
    writeFileSync(file, JSON.stringify(body, null, 1) + "\n");
    console.log(`wrote ${file.slice(root.length + 1)}`);
}
