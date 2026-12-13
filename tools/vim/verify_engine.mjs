#!/usr/bin/env node
// Runs every rep of the published Vim tracks through the drill editor the app uses (Neovim compiled to WebAssembly,
// web/src/vim/neovim) in a headless Chrome: loads the rep as a drill does, presses its par keys for real, and checks
// what tools/vim/verify.py checks in a native `nvim --clean` (the text or the cursor, Normal mode, other files, the
// file in the window, the layout, tabs, scrolling). Any rep that ends otherwise is a divergence and fails the run.
//
//     node tools/vim/verify_engine.mjs                 # every published rep
//     node tools/vim/verify_engine.mjs vim-basics/45   # reps whose id starts with this
//     node tools/vim/verify_engine.mjs --native        # also compare every field with native `nvim --clean` (needs nvim)
//     E2E_CHROME=1 node tools/vim/verify_engine.mjs    # the installed Chrome instead of Playwright's Chromium
//
// Needs `pnpm install` in web/, Neovim's WebAssembly build in web/public/nvim (tools/nvim-wasm/build.sh, or CI's
// artifact) and cargo (it reads the reps with `anneal vim-reps`, the app's own loader).
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const web = join(root, "web");
const require = createRequire(join(web, "package.json"));
const { createServer } = await import(pathToFileURL(require.resolve("vite")).href);
const { chromium } = require("@playwright/test");
const args = process.argv.slice(2);
const native = args.includes("--native");
const only = args.find((a) => !a.startsWith("--")) ?? null;

const cargo = process.env.ANNEAL_CLI ? [process.env.ANNEAL_CLI, ["vim-reps"]] : ["cargo", ["run", "-q", "--locked", "-p", "anneal-cli", "--", "vim-reps"]];
const all = JSON.parse(execFileSync(cargo[0], cargo[1], { cwd: root, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 }));
const reps = all.map((x) => x.rep).filter((r) => r.verify && (!only || r.id.startsWith(only)));
const { parKeys } = await import(pathToFileURL(join(web, "src", "vim", "par.ts")).href);

/** A Vim key as Playwright presses it. */
function press(k) {
    const named = { "<Esc>": "Escape", "<CR>": "Enter", "<Enter>": "Enter", "<BS>": "Backspace", "<Tab>": "Tab", "<Space>": " ", "<Del>": "Delete", "<lt>": "<", "<Up>": "ArrowUp", "<Down>": "ArrowDown", "<Left>": "ArrowLeft", "<Right>": "ArrowRight" };
    if (named[k]) return named[k] === " " || named[k] === "<" ? { type: named[k] } : { press: named[k] };
    const chord = /^<C-(.+)>$/.exec(k);
    if (chord) {
        const c = chord[1];
        const code = { "[": "BracketLeft", "]": "BracketRight", "^": "Digit6", "\\": "Backslash", "/": "Slash" }[c];
        return { press: `Control+${code ?? c}` };
    }
    if (/^<.+>$/.test(k)) return { press: k.slice(1, -1) };
    return { type: k };
}

const lines = (t) => (t.endsWith("\n") ? t.slice(0, -1) : t).split("\n");
/** Equal as JSON, an object's keys in any order. */
const sorted = (v) => (Array.isArray(v) ? v.map(sorted) : v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted(v[k])])) : v);
const same = (a, b) => JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));
function layoutMatches(want, got) {
    if (typeof want === "string") return typeof got === "string" && (want === "leaf" || want === got);
    if (!Array.isArray(got) || want.length !== 2 || got.length !== 2 || want[0] !== got[0]) return false;
    return want[1].length === got[1].length && want[1].every((w, i) => layoutMatches(w, got[1][i]));
}

/** What verify.py says is wrong with a result (an empty list: the rep passes). */
function problems(rep, got) {
    const why = [];
    if (!["n", "nt"].includes(got.mode)) why.push(`ends in mode ${JSON.stringify(got.mode)}, not Normal`);
    if (rep.end.text !== undefined && !same(got.lines, lines(rep.end.text))) why.push(`text differs:\n      want ${JSON.stringify(lines(rep.end.text))}\n      got  ${JSON.stringify(got.lines)}`);
    if (rep.end.cursor && !same(got.cursor, rep.end.cursor)) why.push(`cursor ${JSON.stringify(got.cursor)}, want ${JSON.stringify(rep.end.cursor)}`);
    const c = rep.checks ?? {};
    for (const [name, text] of Object.entries(c.expect_files ?? {})) if (!same(got.files?.[name], lines(text))) why.push(`${name} differs`);
    for (const [key, field] of [["end_file", "bufname"], ["end_alternate", "alternate"], ["end_window", "winnr"], ["tabs", "tabs"], ["top_line", "topline"], ["equal", "equal"]])
        if (key in c && !same(got[field], c[key])) why.push(`${key} ${JSON.stringify(got[field])}, want ${JSON.stringify(c[key])}`);
    if ("layout" in c && !layoutMatches(c.layout, got.layout)) why.push(`layout ${JSON.stringify(got.layout)}, want ${JSON.stringify(c.layout)}`);
    return why;
}

/** The same reps run by tools/vim/run_reps.lua in a native `nvim --clean`, keyed by id. */
function nativeResults() {
    const dir = mkdtempSync(join(tmpdir(), "vim-native-"));
    const payload = reps.map((r, n) => {
        const item = { id: r.id, lines: lines(r.start), cursor: r.cursor, keys: parKeys(r.par).map((k) => (k === "<" ? "<lt>" : k === " " ? "<Space>" : k)).join("") };
        const fx = r.fixtures;
        if (fx) {
            const base = join(dir, `rep${n}`);
            const texts = { ...(fx.files ?? {}), [fx.file]: lines(r.start).join("\n") + "\n" };
            for (const [name, text] of Object.entries(texts)) {
                mkdirSync(dirname(join(base, name)), { recursive: true });
                writeFileSync(join(base, name), text);
            }
            Object.assign(item, { root: base, file: fx.file, files: Object.keys(fx.files ?? {}) });
            for (const k of ["alternate", "marks", "windows"]) if (fx[k] !== undefined) item[k] = fx[k];
        }
        if (r.checks?.expect_files) item.want_files = Object.keys(r.checks.expect_files);
        return item;
    });
    writeFileSync(join(dir, "in.json"), JSON.stringify(payload));
    execFileSync("nvim", ["--clean", "--headless", "-l", join(root, "tools", "vim", "run_reps.lua"), join(dir, "in.json"), join(dir, "out.json")], { stdio: "ignore", timeout: 600_000 });
    const out = JSON.parse(readFileSync(join(dir, "out.json"), "utf8"));
    rmSync(dir, { recursive: true, force: true });
    return new Map(out.map((r) => [r.id, r]));
}

// a small drill pane at the owner's font: 1180 by 360 px (the pane of a guided rep at 1440 by 900), 19 px text, 1.55
// line spacing; reps that do not depend on the screen run on what fits it (14 rows), so this checks that fitting
// changes nothing
const html = `<!doctype html><html><head><meta charset="utf-8"></head><body style="margin:0;background:#16161e"><div id="host" style="position:relative;width:1180px;height:360px;--vd-size:19px;--vd-line:1.55;--editor-font:monospace"></div><script type="module" src="/src/vim/neovim/checker.ts"></script></body></html>`;
const server = await createServer({
    root: web,
    configFile: join(web, "vite.config.ts"),
    logLevel: "error",
    // no reloads halfway through when a source file changes
    server: { host: "127.0.0.1", port: 0, strictPort: false, hmr: false, watch: null },
    // found up front, so Vite does not reload the page halfway to add them
    optimizeDeps: { include: ["@msgpack/msgpack", "@bjorn3/browser_wasi_shim"], entries: [] },
    plugins: [{
        name: "vim-check",
        configureServer(s) {
            s.middlewares.use(async (req, res, next) => {
                if (req.url !== "/__vimcheck") return next();
                res.setHeader("content-type", "text/html");
                // SharedArrayBuffer, which the drill's Neovim runs on, needs a cross-origin isolated page
                res.setHeader("cross-origin-opener-policy", "same-origin");
                res.setHeader("cross-origin-embedder-policy", "credentialless");
                res.end(await s.transformIndexHtml(req.url, html));
            });
        },
    }],
});
await server.listen();
const url = `http://127.0.0.1:${server.httpServer.address().port}/__vimcheck`;
const browser = await chromium.launch(process.env.E2E_CHROME ? { channel: "chrome" } : {}).catch(() => chromium.launch({ channel: "chrome" }));
let page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.on("pageerror", (e) => console.log("page error:", String(e)));
if (process.env.DEBUG) { page.on("console", (m) => console.log("console:", m.text())); page.on("requestfailed", (r) => console.log("failed:", r.url(), r.failure()?.errorText)); page.on("response", (r) => r.status() >= 400 && console.log("http", r.status(), r.url())); }
await page.goto(url);
await page.waitForFunction(() => window.vimCheck !== undefined);
const boot = await page.evaluate(() => window.vimCheck.ready());
const nat = native ? nativeResults() : null;

const t0 = Date.now();
const failed = [];
let compared = 0;
let started = 0;
let sinceReload = 0;
/** A call that never answers fails the rep instead of hanging the run. */
const within = (p, ms, what) => Promise.race([p, new Promise((_, no) => setTimeout(() => no(new Error(`${what} gave no answer in ${ms / 1000} s`)), ms))]);
/** A new page (and so a new set of Neovims), keeping the count of the old one. */
async function reload() {
    started += await within(page.evaluate(() => window.vimCheck.started()), 5000, "count").catch(() => 0);
    await page.goto(url);
    await page.waitForFunction(() => window.vimCheck !== undefined);
    await page.evaluate(() => window.vimCheck.ready());
    sinceReload = 0;
}
let done = 0;
for (const rep of reps) {
    // a page that has made thousands of fresh Neovims slows to a crawl: start a new one every so often
    if (sinceReload++ >= 500) await reload();
    if (++done % 500 === 0) console.error(`${done}/${reps.length} reps`);
    const why = [];
    try {
        await within(page.evaluate((r) => window.vimCheck.load({ start: r.start, cursor: r.cursor, expect: r.end.text ?? null, target: r.end.cursor ?? null, fixtures: r.fixtures, checks: r.checks, screen: r.screen, wide: r.wide }), rep), 60000, "load");
    } catch (e) {
        why.push(`error: ${e}`);
        await reload().catch(() => undefined);
    }
    if (!why.length) try {
        for (const k of parKeys(rep.par)) {
            const p = press(k);
            if (p.type) await page.keyboard.type(p.type);
            else await page.keyboard.press(p.press);
        }
        if (!(await within(page.evaluate(() => window.vimCheck.settle(3000)), 30000, "settle"))) why.push("Neovim is still waiting for keys");
    } catch (e) {
        why.push(`error: ${e}`);
        await reload().catch(() => undefined);
    }
    const got = why.length ? null : await within(page.evaluate((w) => window.vimCheck.report(w), Object.keys(rep.checks?.expect_files ?? {})), 30000, "report").catch((e) => (why.push(`error: ${e}`), null));
    if (got) {
        why.push(...problems(rep, got));
        if (!why.length && !(await page.evaluate(() => window.vimCheck.done()))) why.push("the drill did not say the rep was done");
        const want = nat?.get(rep.id);
        if (want) {
            compared++;
            // the first line on screen and the windows' sizes only where the screen is the checker's: other reps run on
            // the pane's size, where nothing they check depends on it
            for (const k of ["lines", "cursor", "mode", "bufname", "alternate", "layout", "winnr", "tabs", ...(rep.screen ? ["topline", "equal"] : []), "files"]) {
                const w = k === "files" && Array.isArray(want[k]) ? {} : want[k];
                const g = k === "files" && Array.isArray(got[k]) ? {} : got[k];
                if (!same(w, g)) why.push(`${k} differs from native: ${JSON.stringify(g)} vs ${JSON.stringify(w)}`);
            }
        }
    }
    if (why.length) {
        failed.push(rep.id);
        console.log(`DIVERGES ${rep.id}\n    par ${rep.par}\n    ${why.join("\n    ")}`);
    }
}
started += await page.evaluate(() => window.vimCheck.started()).catch(() => 0);
await browser.close();
await server.close();
const secs = ((Date.now() - t0) / 1000).toFixed(1);
console.log(`${reps.length} reps through the browser's Neovim (${started} fresh Neovims) in ${secs} s (files ${JSON.stringify(boot)})${nat ? `, ${compared} compared field by field with native nvim --clean` : ""}: ${failed.length} diverge`);
process.exit(failed.length ? 1 : 0);
