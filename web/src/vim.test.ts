import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";
import { effort10, runCost10 } from "./vim/effort.ts";
import { capsFor, vimKey } from "./vim/keys.ts";
import { costTokens, parCount, parKeys, parNotation, compress } from "./vim/par.ts";
import { focusKey, pick, updated, weakest } from "./vim/pick.ts";
import { commands, ghostMs, goalMs, nextStar, stars, timeSplit, typedEffort, type Typed } from "./vim/score.ts";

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
