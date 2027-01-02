import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { align, buildCommand, change, decompiled, differs, flagsOf, hues, instructions, recorded, remake, say, toDecompile, why, PAIRS, type Compiler, type Recorded } from "./security/bench/compare.ts";
import { hex, serial, trace } from "./security/bench/cpu.ts";
import { BYTES, TARGET, runLock } from "./security/bench/hexdata.ts";
import { withDraft } from "./security/drafts.ts";
import { guideOf, named, nextInRole, readSearch, sources, type Model } from "./security/model.ts";
import type { SecOverview } from "./api.ts";
import { codeLines, highlight, langOf } from "./security/code.ts";

const r = JSON.parse(readFileSync(new URL("../../content/security/bench/compiled.json", import.meta.url), "utf8")) as Recorded;
const c = (compiler: Compiler["compiler"], arch: Compiler["arch"], os: Compiler["os"], flags = ""): Compiler => ({ compiler, arch, os, id: "x", name: "x", flags });
const all = [c("gcc", "x64", "linux"), c("gcc", "arm64", "linux"), c("gcc", "x64", "windows"), c("clang", "arm64", "macos", "--target=arm64-apple-macos"), c("msvc", "x64", "windows")];

test("the stepper computes what the C does, for any name", () => {
    for (const name of ["Alice", "", "é", "0123456789abcdef"]) {
        let h = 0x1505;
        for (const b of new TextEncoder().encode(name)) h = ((Math.imul(h, 33) >>> 0) ^ b) >>> 0;
        assert.equal(trace(name).steps.at(-1)!.now.eax, h, name);
    }
    assert.equal(serial(0xc0de), hex(0));
});

test("lock opens with the password hidden in its bytes, and with any other once the target is moved", () => {
    const password = String.fromCharCode(...BYTES.slice(TARGET, TARGET + 8).map((b, i) => (b - i) ^ 0x2a));
    assert.equal(runLock(BYTES, password).prints, "Opened");
    assert.equal(runLock(BYTES, "password1").prints, "Locked");
    assert.match(runLock(BYTES, "").prints, /^usage/);
    const own = [...BYTES];
    [..."letmein!"].forEach((l, i) => (own[TARGET + i] = (l.charCodeAt(0) ^ 0x2a) + i));
    assert.match(runLock(own, "letmein!").why[2], /You moved the target/);
});

test("every pair of builds the bench offers is recorded, or is Microsoft's", () => {
    for (const program of Object.keys(r.prog))
        for (const p of Object.values(PAIRS)) for (const x of p.of) assert.ok(x.c === "msvc" || recorded(r, program, x), `${program} ${JSON.stringify(x)}`);
});

test("two listings line up: every instruction is paired, marked or on one side only", () => {
    const [x, y] = PAIRS.cc.of.map((b) => recorded(r, "make", b)!);
    const d = align(x![0], y![0]);
    assert.equal(instructions(x!) - d.only[0], instructions(y!) - d.only[1]);
    const self = align(x![0], x![0]);
    assert.deepEqual([self.changed, ...self.only], [0, 0, 0]);
});

test("the sentence about a pair comes from its listings", () => {
    const of = (p: (typeof PAIRS)[keyof typeof PAIRS], program: string) => {
        const l = p.of.map((b) => recorded(r, program, b));
        return why(p.of, l, null);
    };
    assert.match(of(PAIRS.can, "greet"), /^The canary adds \d+ instructions/);
    assert.match(of(PAIRS.can, "make"), /no array on its stack/);
    assert.match(of(PAIRS.opt, "make"), /^At -O0, \d+ instructions touch memory/);
    assert.match(of(PAIRS.arm, "check"), /look for `ldr/);
    assert.match(of(PAIRS.mac, "make"), /underscore/);
    // with more than one thing changed no side is named after one of them, least of all after one they share
    for (const program of Object.keys(r.prog)) {
        const both = [PAIRS.opt.of[0], { ...PAIRS.opt.of[1], g: true }];
        const text = why(both, both.map((b) => recorded(r, program, b)), null);
        assert.ok(text && !/Linux|GCC|x64/.test(text), `${program}: ${text}`);
    }
    assert.equal(say(PAIRS.arm.of, 1), "for ARM64");
    assert.deepEqual(differs(PAIRS.ms.of), ["c", "o"]);
});

test("a build never asks for what the compiler cannot make", () => {
    const x = change(all, PAIRS.arm.of[1], { c: "msvc" });
    assert.deepEqual([x.a, x.o], ["x64", "windows"]);
    assert.equal(flagsOf({ ...x, g: true, x: " /arch:AVX2 " }), "/O1 /GS /arch:AVX2");
    assert.equal(buildCommand(all, change(all, PAIRS.mac.of[1], {}), "lock"), "clang --target=arm64-apple-macos -O1 -fno-stack-protector -c lock.c -o lock.o");
});

test("what a compiler took away from a build comes back with the next one", () => {
    const arm = PAIRS.arm.of[1]; // ARM64 on Linux
    const [ms, before] = remake(all, arm, { c: "msvc" });
    assert.deepEqual([ms.a, ms.o], ["x64", "windows"]);
    const [back, none] = remake(all, ms, { c: "gcc" }, before);
    assert.deepEqual([back.a, back.o, none], ["arm64", "linux", {}]);
    // a processor chosen meanwhile stays
    const [chosen, left] = remake(all, ms, { a: "x64" }, before);
    const [gcc] = remake(all, chosen, { c: "gcc" }, left);
    assert.deepEqual([gcc.a, gcc.o], ["x64", "linux"]);
});

test("a build without a decompiled view says what to change, and that gives one", () => {
    const x = PAIRS.opt.of[0];
    assert.equal(toDecompile(r, "make", { ...x, x: " -Wall" }), "clear the extra flags");
    assert.equal(toDecompile(r, "make", { ...x, g: true, x: "-Wall" }), "turn the stack canary off and clear the extra flags");
    assert.equal(toDecompile(r, "make", { ...x, a: "rv64" }).startsWith("choose x64"), true);
    assert.equal(toDecompile(r, "make", PAIRS.ms.of[1]), "choose GCC or Clang");
    for (const program of Object.keys(r.prog)) assert.ok(decompiled(r, program, x), program);
});

test("lines next to each other never share a colour", () => {
    const h = hues([1, 2, 3, 4, 5, 6, 3, 0]);
    assert.equal(new Set(h.values()).size, 6);
});

test("code is escaped, whatever it is coloured as", () => {
    assert.doesNotMatch(highlight("<img src=x onerror=alert(1)>", ""), /<img/);
    assert.doesNotMatch(codeLines('char *s = "<script>"; // </script>').join(""), /<\/?script/);
    assert.equal(codeLines("/* a\nb */ int x;")[1], '<em class="h-c">b */</em> <em class="h-t">int</em> x;');
    assert.equal(langOf("  mov eax, 1\n  ret"), "asm");
});

test("a note that was not saved comes back, and never hides what the server has", () => {
    assert.equal(withDraft("old", null), "old");
    assert.equal(withDraft("old", { text: "old and new", from: "old" }), "old and new");
    assert.equal(withDraft("from the phone", { text: "typed here", from: "old" }), "from the phone\n\ntyped here");
    assert.equal(withDraft("", { text: "typed here", from: "old" }), "typed here");
    assert.equal(withDraft("old", { text: "", from: "old" }), "", "clearing a note is a change too");
});

test("walkthroughs are told from the challenge itself", () => {
    const s = (links: [string, string][], writeups: [string, string][] = [], done_when: string | null = null) => sources({ links, writeups, done_when });
    const get: [string, string] = ["Get the crackme", "https://a.org/c"];
    const after: [string, string] = ["Official solutions, for afterwards", "https://a.org/s"];
    const alone = "Solved without a writeup, and you can say what it taught you.";
    assert.deepEqual(s([get, after]), { open: [get], solutions: [after], both: false });
    // the write-up's own name is the better one, and a slash at the end makes no other page
    assert.deepEqual(s([get, after], [["How it was solved", "https://a.org/s/"]]).solutions, [["How it was solved", "https://a.org/s/"]]);
    assert.equal(s([get], [["Solution", get[1]]]).both, true);
    assert.deepEqual(s([["Open the challenges", "https://a.org/r"]], [["Repository", "https://a.org/r"]]).open.length, 1);
    // the only material there is stays, unless the challenge asks to be solved without it
    const video: [string, string] = ["Part 1", "https://rosetta.to/u/x"];
    assert.equal(s([["Open the walkthrough", "https://a.org/w"]]).open.length, 1);
    assert.deepEqual(s([video]).open, [video]);
    assert.deepEqual(s([video], [], alone), { open: [], solutions: [video], both: false });
});

test("solved and unsolved are a filter, but not inside the name of a challenge", () => {
    const g = { topics: ["Crypto"], languages: [], steps: [{ hay: ["rsa numbers nobody has solved here", "", "", ""], topic: 0, difficulty: 1 }] } as unknown as Parameters<typeof readSearch>[0];
    const state = (q: string) => readSearch(g, q).state;
    assert.equal(state("RSA numbers nobody has solved here"), undefined);
    assert.equal(state("nobody has solved"), undefined);
    assert.equal(state("rsa solved"), "done");
    assert.equal(state("solved"), "done");
    assert.equal(state("rsa not solved"), "todo");
});

test("a language answers to its names, and a plain word is one only beside the word language", () => {
    const g = { topics: ["Crypto"], languages: [["C", 9], ["Go", 9], ["Shell", 9], ["Objective-C", 9], ["C#", 9], ["F#", 1]], steps: [] } as unknown as Parameters<typeof readSearch>[0];
    for (const [typed, names] of [["go", ["Go"]], ["golang", ["Go"]], [".NET", ["C#", "F#"]], ["dotnet", ["C#", "F#"]], ["f#", undefined], ["c", undefined], ["C language", ["C"]], ["language c", ["C"]], ["objective-c", ["Objective-C"]], ["shell", undefined], ["shell language", ["Shell"]], ["google", undefined], ["go crackme", undefined]] as const)
        assert.deepEqual(readSearch(g, typed).language, names, typed);
});

test("a track by job counts its own part of the shared challenges, and one tick counts in all of them", () => {
    const { overview } = JSON.parse(readFileSync(new URL("../e2e/fixtures/security.json", import.meta.url), "utf8")) as { overview: SecOverview };
    const g = guideOf(overview);
    for (const r of g.roles) {
        assert.equal(r.core.length, r.mix.reduce((n, [, l]) => n + l.length, 0), r.id);
        assert.ok(r.core.length < r.steps.length && r.steps.every((s) => g.step.get(s.id) === s), r.id);
    }
    const m = { ...g, solved: new Set<string>() } as Model;
    const [a, b] = g.roles.filter((r) => nextInRole(m, r) === nextInRole(m, g.roles[1]!));
    const first = nextInRole(m, a!)!;
    assert.ok(g.inRoles.get(first.id)!.includes(b!));
    m.solved.add(first.id);
    assert.notEqual(nextInRole(m, a!), first);
    assert.notEqual(nextInRole(m, b!), first);
    assert.equal(named(g.roles.slice(0, 2)), "Reverse engineer and Protection breaker");
    assert.match(named(g.roles), /^Reverse engineer, Protection breaker, Malware analyst and 10 more$/);
});

test("with more than one thing changed the canary is explained before a list of instructions", () => {
    const [off, on] = PAIRS.can.of;
    const both = [PAIRS.opt.of[0], { ...PAIRS.opt.of[1], g: true }];
    assert.match(why(both, both.map((b) => recorded(r, "greet", b)), null), /^Only the right build has the canary: it puts a secret value, `fs:40`/);
    const clang = [{ ...off, c: "clang" as const }, on];
    const text = why(clang, clang.map((b) => recorded(r, "greet", b)), null);
    assert.match(text, /^Only the (left|right) build has the canary/);
    assert.doesNotMatch(text, / uses `/);
    assert.match(why(clang, clang.map((b) => recorded(r, "make", b)), null), /^This function has no array on its stack, so the canary changes nothing\./);
    const opt = [{ ...PAIRS.opt.of[0], c: "clang" as const }, PAIRS.opt.of[1]];
    assert.match(why(opt, opt.map((b) => recorded(r, "make", b)), null), /^The left build touches memory in 11 instructions, the right build in two: at -O2 most values stay in registers/);
});
