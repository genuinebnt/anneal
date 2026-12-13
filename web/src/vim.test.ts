import { RepeatLimiter, parRepeats, slowHints } from "./vim/habits.ts";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";
import { effort10, runCost10 } from "./vim/effort.ts";
import { capsFor, vimKey } from "./vim/keys.ts";
import { costTokens, parCount, parKeys, parNotation, compress } from "./vim/par.ts";
import { focusKey, pick, updated, weakest } from "./vim/pick.ts";
import { commands, ghostMs, goalMs, nextStar, stars, timeSplit, typedEffort, type Typed } from "./vim/score.ts";
import { best, chips, firstRep, furthestOver, perMinute } from "./vim/speed.ts";
import { Grid } from "./vim/neovim/grid.ts";
import { goalLines, gridFor, inputNotation, setupFor } from "./vim/neovim/rep.ts";
import { StreamDecoder } from "./vim/neovim/msgpack.ts";
import { encode } from "@msgpack/msgpack";

type Fixture = { notation: { keys: string; effort10: number }[]; par: { par: string; notation: string; count: number; tokens: string[]; run_cost10: number }[] };

// The shared fixture, made fresh by tools/vim/effort.py when Python is here (so the port is checked against today's table and
// today's pars), else the committed copy.
function fixture(): Fixture {
    const script = new URL("../../tools/vim/effort_fixture.py", import.meta.url).pathname;
    try {
        return JSON.parse(execFileSync("python3", [script, "--check"], { encoding: "utf8" })) as Fixture;
    } catch {
        return JSON.parse(readFileSync(new URL("../../tools/vim/effort_fixture.json", import.meta.url), "utf8")) as Fixture;
    }
}

test("the effort table gives what tools/vim/effort.py gives, for every par and the edge cases", () => {
    const f = fixture();
    assert.ok(f.par.length > 100);
    for (const n of f.notation) assert.equal(effort10(n.keys), n.effort10, n.keys);
    for (const p of f.par) {
        assert.deepEqual(costTokens(p.par), p.tokens, p.par);
        assert.equal(parNotation(p.par), p.notation, p.par);
        assert.equal(parCount(p.par), p.count, p.par);
        assert.equal(runCost10(costTokens(p.par)), p.run_cost10, p.par);
    }
});

test("par keys come out one by one, and runs of a key are shown once", () => {
    assert.deepEqual(parKeys('cw "a<b" <Esc>'), ["c", "w", "a", "<", "b", "<Esc>"]);
    assert.equal(parCount('cw "a<b" <Esc>'), 6);
    assert.deepEqual(compress(["j", "j", "j", "w", "j"]), [{ key: "j", n: 3 }, { key: "w", n: 1 }, { key: "j", n: 1 }]);
});

test("stars climb from finishing to beating the ghost, each needing the one before", () => {
    const base = { done: true, keys: 10, par: 10, ms: 1000, goal: 3000, ghost: 2000 };
    assert.equal(stars({ ...base, done: false }), 0);
    assert.equal(stars({ ...base, keys: 13 }), 1);
    assert.equal(stars({ ...base, keys: 12 }), 2);
    assert.equal(stars({ ...base, keys: 11, ms: 100 }), 2, "11 keys is over 5% of 10");
    assert.equal(stars({ ...base, ms: 4000 }), 3);
    assert.equal(stars({ ...base, ms: 2500 }), 4);
    assert.equal(stars(base), 5);
    assert.equal(nextStar({ ...base, keys: 13 }), "12 keys or fewer");
    assert.equal(nextStar(base), null);
    assert.equal(ghostMs(8), 2200, "0.6 s and 0.2 s a key");
    assert.equal(ghostMs(10, 0, 0.12), 1200);
    assert.equal(goalMs(2200), 4000);
    assert.equal(goalMs(98_000, true), 150_000);
});

const typed = (spec: [string, boolean, boolean][], t0 = 0, gap = 100): Typed[] => spec.map(([key, text, idle], i) => ({ key, text, idle, t: t0 + (i + 1) * gap }));

test("typed keys are cut into commands as a par is written, and their effort is counted the same way", () => {
    // c w, then "sum", then Esc: three commands, as in 'cw "sum" <Esc>'
    const keys = typed([["c", false, false], ["w", false, false], ["s", true, false], ["u", true, false], ["m", true, false], ["<Esc>", true, true]]);
    assert.deepEqual(commands(keys), ["cw", "sum", "<Esc>"]);
    assert.equal(typedEffort(keys), runCost10(costTokens('cw "sum" <Esc>')));
    // j j j is one decision, the same as par 'j j j'
    const jjj = typed([["j", false, true], ["j", false, true], ["j", false, true]]);
    assert.deepEqual(commands(jjj), ["j", "j", "j"]);
    assert.equal(typedEffort(jjj), runCost10(["j", "j", "j"]));
    // a search: '/', the pattern, Enter
    assert.deepEqual(commands(typed([["/", false, false], ["x", true, false], ["<CR>", true, true], ["n", false, true]])), ["/", "x", "<CR>", "n"]);
});

test("a rep's time splits into deciding, moving and typing", () => {
    const keys: Typed[] = [
        { key: "w", t: 900, text: false, idle: true },
        { key: "c", t: 1100, text: false, idle: false },
        { key: "w", t: 1200, text: false, idle: false },
        { key: "a", t: 2500, text: true, idle: false },
        { key: "b", t: 2600, text: true, idle: false },
    ];
    assert.deepEqual(timeSplit(keys, 0, 2800), { deciding: 900 + 1300, moving: 300 + 200, typing: 100 });
});

test("keyboard events read as Vim keys, and keys as the caps that type them", () => {
    const ev = (key: string, mods: Partial<{ ctrlKey: boolean; altKey: boolean; metaKey: boolean }> = {}) => vimKey({ key, ctrlKey: false, altKey: false, metaKey: false, ...mods });
    assert.equal(ev("w"), "w");
    assert.equal(ev("W"), "W");
    assert.equal(ev("Escape"), "<Esc>");
    assert.equal(ev("r", { ctrlKey: true }), "<C-r>");
    assert.equal(ev("Shift"), null);
    assert.equal(ev("r", { metaKey: true }), null);
    assert.equal(ev("F5"), null);
    assert.equal(ev("ArrowDown"), "<Down>");
    assert.deepEqual(capsFor("A"), ["Shift", "a"]);
    assert.deepEqual(capsFor("$"), ["Shift", "4"]);
    assert.deepEqual(capsFor("<C-r>"), ["Ctrl", "r"]);
    assert.deepEqual(capsFor("<Esc>"), ["Esc"]);
});

test("practice leans on the slowest key, a due review, or a key never practised", () => {
    const pool = [
        { id: "a", keys: ["w"] },
        { id: "b", keys: ["cw", "<Esc>"] },
        { id: "c", keys: ["w", "b"] },
    ];
    const stats = { w: { ema_ms: 3000, samples: 4 }, b: { ema_ms: 1000, samples: 4 }, cw: { ema_ms: 2000, samples: 2 }, "<Esc>": { ema_ms: 1500, samples: 2 } };
    assert.deepEqual(weakest(pool, stats), ["w", "cw", "<Esc>", "b"]);
    assert.equal(focusKey(pool, stats, []), "w");
    assert.equal(focusKey(pool, stats, ["b"]), "b", "a key due for review comes first");
    assert.equal(focusKey(pool, {}, []), "<Esc>", "never practised: first by name among the slowest");
    // with the focus key in most draws
    let n = 0;
    let seed = 1;
    const rand = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
    for (let i = 0; i < 1000; i++) if (pick(pool, stats, [], [], rand)!.rep.keys.includes("w")) n++;
    assert.ok(n > 700, `${n} of 1000 reps used the slowest key`);
    // the last reps wait
    assert.notEqual(pick(pool, stats, [], ["a", "c"], () => 0)!.rep.id, "a");
    assert.deepEqual(updated(undefined, 2000), { ema_ms: 2000, samples: 1 });
    assert.deepEqual(updated({ ema_ms: 2000, samples: 1 }, 1000), { ema_ms: 1900, samples: 2 });
});

test("Neovim's redraw events build the screen the drill paints", () => {
    const g = new Grid();
    const flushed = g.apply([
        ["grid_resize", [1, 6, 2]],
        ["default_colors_set", [0xc0caf5, 0x16161e, 0xff0000, 0, 0]],
        ["hl_attr_define", [3, { foreground: 0x112233, bold: true }, {}, []]],
        ["grid_line", [1, 0, 0, [["a"], ["b", 3], ["c"], [" ", 0, 3]], false]],
        ["grid_cursor_goto", [1, 0, 2]],
    ]);
    assert.equal(flushed, false, "no flush yet: the screen is half drawn");
    assert.equal(g.rowText(0), "abc   ");
    assert.deepEqual(g.cells[0]!.slice(0, 3), [["a", 0], ["b", 3], ["c", 3]], "a cell without a highlight keeps the one before");
    assert.equal(g.hl.get(3)!.bold, true);
    assert.deepEqual(g.cursor, { row: 0, col: 2 });
    // a scroll up by one moves row 1 into row 0
    g.apply([["grid_line", [1, 1, 0, [["x", 0, 6]], false]], ["grid_scroll", [1, 0, 2, 0, 6, 1, 0]], ["flush", []]]);
    assert.equal(g.rowText(0), "xxxxxx");
    g.apply([["mode_info_set", [true, [{ name: "normal", cursor_shape: "block" }, { name: "insert", cursor_shape: "vertical", cell_percentage: 25 }]]], ["mode_change", ["insert", 1]]]);
    assert.deepEqual(g.cursorShape(), { shape: "vertical", percent: 25, attr: 0 });
});

test("a rep goes to the drill's Neovim as run_reps.lua sets it up, and keys as nvim_input reads them", () => {
    const rep = { start: "fn main() {\n    let x = 1;\n}\n", cursor: [2, 9] as [number, number], expect: "fn main() {\n    let y = 1;\n}\n", target: null };
    const { spec, want } = setupFor(rep, true);
    assert.deepEqual(spec, { lines: ["fn main() {", "    let x = 1;", "}"], cursor: [2, 9], relative: true, syntax: "rust", goal_lines: [2] });
    assert.deepEqual(want, { expect: "fn main() {\n    let y = 1;\n}" });
    // a rep on files: no syntax guess (the file name sets the filetype), the set-up passed on, nothing null
    const files = setupFor({ start: "a\n", cursor: [1, 1], expect: null, target: [1, 1], fixtures: { file: "src/a.rs", windows: ["split"] }, checks: { end_window: 2, expect_files: { "b.rs": "x\n" } } }, false);
    assert.deepEqual(files.spec, { lines: ["a"], cursor: [1, 1], relative: false, file: "src/a.rs", windows: ["split"], target: [1, 1] });
    assert.deepEqual(files.want, { target: [1, 1], end_window: 2, expect_files: { "b.rs": "x" } });
    assert.deepEqual(goalLines("a\nb\nc\n", "a\nc\n"), [2], "a deleted line: the first that differs");
    // the checker's 24 rows when the screen's height can change the result, and its 160 text columns (plus line
    // numbers) only for windows side by side on such a screen; else what fits, never narrower than the longest line
    assert.deepEqual(gridFor({ ...rep, screen: true }, [90, 20]), [90, 24]);
    assert.deepEqual(gridFor({ ...rep, screen: true, wide: true }, [90, 20]), [164, 24]);
    assert.deepEqual(gridFor({ ...rep, fixtures: { file: "a", windows: ["vsplit"] } }, [90, 20]), [90, 20], "side by side, but nothing depends on the screen");
    assert.deepEqual(gridFor(rep, [90, 20]), [90, 20]);
    assert.deepEqual(gridFor({ ...rep, start: "x".repeat(120) }, [90, 20]), [125, 20]);
    assert.deepEqual([" ", "<", "w", "<Esc>", "<C-r>"].map(inputNotation), ["<Space>", "<lt>", "w", "<Esc>", "<C-r>"]);
});

test("Neovim's output is read message by message however its chunks are cut, extensions as numbers", () => {
    const msgs = [[2, "redraw", [["grid_line", [1, 0, 0, [["é", 3, 2]], false]], ["flush", []]]], [1, 7, null, { mode: "n", n: -5, big: 70000, f: 1.5, s: "x".repeat(300) }], [2, "drill", [{ ok: true }]]];
    const bytes = new Uint8Array([...msgs.flatMap((m) => [...encode(m)]), 0xd4, 1, 5]); // and a Window handle: fixext1, type 1, 5
    for (let cut = 1; cut < bytes.length; cut += 7) {
        const got: unknown[] = [];
        const d = new StreamDecoder();
        for (let i = 0; i < bytes.length; i += cut) d.push(bytes.slice(i, i + cut), (m) => got.push(m));
        assert.deepEqual(got, [...msgs, 5], `chunks of ${cut}`);
    }
});

test("Option and AltGr characters are typed as characters; Alt with a key's own character is a chord", () => {
    const e = (key: string, code: string, mods: Partial<{ ctrlKey: boolean; altKey: boolean; metaKey: boolean; altGraph: boolean }> = {}) => ({
        key, code, ctrlKey: !!mods.ctrlKey, altKey: !!mods.altKey, metaKey: !!mods.metaKey, getModifierState: (k: string) => k === "AltGraph" && !!mods.altGraph,
    });
    assert.equal(vimKey(e("{", "Digit8", { altKey: true })), "{", "Option-8 on a German Mac layout");
    assert.equal(vimKey(e("~", "KeyN", { altKey: true })), "~");
    assert.equal(vimKey(e("|", "Digit7", { altKey: true })), "|");
    assert.equal(vimKey(e("[", "Digit8", { ctrlKey: true, altKey: true, altGraph: true })), "[", "AltGr on Windows is Ctrl and Alt");
    assert.equal(vimKey(e("j", "KeyJ", { altKey: true })), "<A-j>");
    assert.equal(vimKey(e("J", "KeyJ", { altKey: true })), "<A-J>");
    assert.equal(vimKey(e("r", "KeyR", { ctrlKey: true })), "<C-r>");
    assert.equal(vimKey(e("Process", "KeyA")), null, "an input method's key: its text comes when it is done");
});

const keysOfRun = (keys: string, text = false) => keys.split(" ").map((key) => ({ key, text }));

test("the fourth press of a motion inside a second is over the limit, and only of a motion", () => {
    const l = new RepeatLimiter();
    assert.deepEqual([0, 100, 200, 300].map((t) => l.over("j", t)), [false, false, false, true]);
    // the stopped press is not counted: a second after the first, j goes through again
    assert.equal(l.over("j", 1050), false);
    // another key starts the run over
    assert.equal(l.over("k", 1100), false);
    assert.deepEqual([1150, 1200, 1250].map((t) => l.over("j", t)), [false, false, false]);
    const other = new RepeatLimiter();
    assert.deepEqual([0, 1, 2, 3, 4].map((t) => other.over("p", t)), [false, false, false, false, false]);
    const slow = new RepeatLimiter();
    assert.deepEqual([0, 400, 800, 1200, 1600].map((t) => slow.over("w", t)), [false, false, false, false, false]);
});

test("a motion par itself repeats is left alone", () => {
    assert.deepEqual(parRepeats(["j", "j", "j", "j", "d", "d"]), ["j"]);
    assert.deepEqual(parRepeats(["j", "j", "j", "x", "j"]), []);
});

test("slow patterns have their one-command form", () => {
    const better = (keys: string, text = false) => slowHints(keysOfRun(keys, text), []).map((h) => h.better);
    assert.deepEqual(better("$ a"), ["A"]);
    assert.deepEqual(better("d $"), ["D"]);
    assert.deepEqual(better("d d O"), ["cc"]);
    assert.deepEqual(better("<BS> <BS> <BS> <BS>", true), ["<C-w>"]);
    assert.deepEqual(better("<BS> <BS> <BS>", true), []);
    // the same hint once
    assert.deepEqual(better("d $ j d $"), ["D"]);
});

test("no hint where the keys mean something else, or par types them", () => {
    const better = (keys: string, par: string[] = []) => slowHints(keysOfRun(keys), par).map((h) => h.better);
    assert.deepEqual(better("f $ a"), []);
    assert.deepEqual(better("d $ a"), ["D"]);
    assert.deepEqual(better("f d $"), []);
    assert.deepEqual(better("$ a", ["$", "a"]), []);
    // typed into the text
    assert.deepEqual(slowHints(keysOfRun("$ a", true), []), []);
});

test("a speed test's rate, bests and first rep", () => {
    assert.equal(perMinute(28, 3), 9.3);
    const t = [{ minutes: 1, edits: 10 }, { minutes: 3, edits: 24 }, { minutes: 3, edits: 30 }, { minutes: 3, edits: 30, last: true }];
    assert.equal(best(t, 3), t[3]);
    assert.equal(best(t, 5), undefined);
    assert.deepEqual(firstRep(9000, 8000), { ms: 2000, firstKeyMs: null });
    assert.deepEqual(firstRep(900, 400), { ms: 900, firstKeyMs: null });
});

test("the reps furthest over par, and what was typed in them as key caps", () => {
    const reps = [{ keys: 5, par: 2 }, { keys: 2, par: 2 }, { keys: 9, par: 2 }, { keys: 3, par: 2 }, { keys: 4, par: 2 }];
    assert.deepEqual(furthestOver(reps), [reps[2], reps[0], reps[4]]);
    const k = (keys: string, text = false) => [...keys].map((key) => ({ key, text }));
    assert.deepEqual(chips([...k("jjjjjdd")]).map((c) => [c.key, c.n, c.waste]), [["j", 5, true], ["d", 1, false], ["d", 1, false]]);
    assert.deepEqual(chips([...k("llldwi"), ...k("row", true), { key: "<Esc>", text: true }]).map((c) => [c.key, c.n]), [["l", 3], ["d", 1], ["w", 1], ["i", 1], ["row", 1], ["<Esc>", 1]]);
    assert.deepEqual(chips(k("$a"), [["$", "a"]]).map((c) => c.waste), [true, true]);
    assert.deepEqual(chips(k("jjjj"), [], ["j"]).map((c) => [c.n, c.waste]), [[4, false]], "par presses j four times too");
});
