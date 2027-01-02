import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import type { SecOverview } from "../src/api";
import { find, free, guideOf, levels, meant, nextAbout, nextIn, nextUp, ofKind, within, worth } from "../src/security/model.ts";

// The Security section (docs/SECURITY.md). Progress made here is undone at the end of each test.
const guide = async (page: Page) => (await (await page.request.get("/api/security")).json()) as SecOverview;
const noSideways = async (page: Page) => expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBeLessThanOrEqual(1);
const stateOf = async (page: Page, id: string) => (await (await page.request.get(`/api/security/steps/${id}`)).json()).state as { solved_at: string | null; tasks: boolean[]; note: string };
const clear = async (page: Page, id: string) => {
    const was = await stateOf(page, id);
    for (const [at, done] of was.tasks.entries()) if (done) await page.request.put(`/api/security/steps/${id}`, { data: { task: { at, done: false } } });
    return page.request.put(`/api/security/steps/${id}`, { data: { solved: false, note: "", note_from: was.note } });
};

test("every page opens, fits a phone and a desktop, and logs no error", async ({ page }) => {
    test.setTimeout(120_000); // some forty pages
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    for (const width of [390, 820, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        for (const at of ["", "/path", "/skills", "/skills/vm-simple", "/skills/set-site", "/tracks", "/tracks/games", "/tracks/lib-rop", "/roles/malware", "/roles/crypto?show=core", "/challenges", "/lessons", "/lessons/keygen", "/lessons/asm", "/c/t-hex", "/c/hello"]) {
            await page.goto(`/security${at}`);
            await expect(page.locator("main.hx h1")).toBeVisible();
            await noSideways(page);
        }
    }
    expect(errors).toEqual([]);
});

/** A message: what happened, and to what. */
const told = (page: Page, state: string, what: string) => page.locator(".k-tt", { has: page.locator("b", { hasText: new RegExp(`^${state}$`) }) }).filter({ hasText: what });

test("solving a challenge lights its byte, survives a reload and can be undone", async ({ page }) => {
    await clear(page, "t-hex");
    await page.goto("/security");
    const byte = page.locator('[data-b="t-hex"]');
    await byte.click();
    const box = page.locator(".hx-insp");
    await expect(box.getByRole("link", { name: "Hex editors: see the bytes" })).toBeVisible();
    await box.getByRole("button", { name: "Mark solved" }).click();
    await expect(byte).toHaveClass(/done/);
    await page.reload();
    await expect(page.locator('[data-b="t-hex"]')).toHaveClass(/done/);
    await page.locator('[data-b="t-hex"]').click();
    await page.locator(".hx-insp").getByRole("button", { name: "Mark unsolved" }).click();
    await page.getByRole("button", { name: "Undo" }).click();
    await expect(page.locator('[data-b="t-hex"]')).toHaveClass(/done/);
    await clear(page, "t-hex");
});

test("the map reads the keyboard: arrows move, Enter goes to the buttons, Escape comes back", async ({ page }) => {
    await page.goto("/security");
    await page.locator("[data-b]").first().focus();
    await page.keyboard.press("ArrowRight");
    const at = await page.evaluate(() => (document.activeElement as HTMLElement).dataset.b);
    await page.keyboard.press("Enter");
    await expect(page.locator(".hx-insp .hx-btn").first()).toBeFocused();
    await page.keyboard.press("Escape");
    expect(await page.evaluate(() => (document.activeElement as HTMLElement).dataset.b)).toBe(at);
});

test("every challenge is found by its own name, and codes still mean what the map shows", async ({ page }) => {
    const g = guideOf(await guide(page));
    const m = { ...g, solved: new Set<string>(), read: new Set<string>(), notes: new Map<string, string>(), passed: new Set<number>() } as Parameters<typeof find>[0];
    expect(g.steps.filter((s) => !find(m, { q: s.title }).slice(0, 8).some((x) => x.title === s.title)).map((s) => s.title)).toEqual([]);
    expect(find(m, { q: "63" }).filter((s) => s.topic === 6 && s.difficulty === 3).length).toBe(g.steps.filter((s) => s.topic === 6 && s.difficulty === 3).length);
    expect(find(m, { q: "6" }).every((s) => s.topic === 6)).toBe(true);
    expect(find(m, { q: "level 3 must learn" }).some((s) => s.group.number === 3)).toBe(true);
    expect(find(m, { q: "rootme" })[0]!.title).toMatch(/^Root-Me/);
    expect(find(m, { q: "stack 0" })[0]!.title).toMatch(/Stack Zero/);
    expect(meant(m, "keygn")).toBe("keygen");
    expect(meant(m, "qqqqqqqq")).toBeUndefined();
    await page.goto("/security/challenges?q=keygn");
    await page.getByRole("button", { name: "keygen", exact: true }).click();
    await expect(page).toHaveURL(/q=keygen$/);
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
    await page.goto("/security/challenges?q=63");
    await expect(page.locator(".hx-code1")).toHaveText("63means Exploitation, medium");
});

test("filters live in the address, and Back brings the same rows", async ({ page }) => {
    await page.goto("/security/challenges?topic=5");
    await page.getByRole("button", { name: "Show 40 more" }).click();
    await expect(page.locator("#res .hx-st")).toHaveCount(80);
    const row = page.locator("#res .hx-st a").nth(70);
    const name = await row.locator("strong").innerText();
    await row.click();
    await expect(page.locator("main.hx h1")).toHaveText(name);
    await page.getByRole("link", { name: /Back to \d+ results/ }).click();
    await expect(page.locator("#res .hx-st")).toHaveCount(80);
    await expect(page.getByText(name, { exact: true }).first()).toBeInViewport();
    await page.getByRole("button", { name: "Remove Crypto" }).click();
    await expect(page).toHaveURL(/challenges$/);
    await page.goto("/security/challenges?topic=77&diff=9&platform=zzz&q=");
    await expect(page.locator(".hx-rm")).toHaveCount(0);
});

test("a challenge keeps its notes and tasks, and walks on along the list it came from", async ({ page }) => {
    await clear(page, "phx012");
    await page.goto("/security/path?level=2");
    await page.locator("#level-2").getByRole("link", { name: /Phoenix/ }).first().click();
    const url = page.url();
    await page.getByPlaceholder(/What the check does/).fill("offset 72");
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    await page.reload();
    await expect(page.getByPlaceholder(/What the check does/)).toHaveValue("offset 72");
    await expect(page.getByRole("link", { name: "Back to the path" }).or(page.getByRole("link", { name: /^Level 2/ }))).toBeVisible();
    await clear(page, url.split("/").at(-1)!);
});

test("the stepper makes the serial of any name", async ({ page }) => {
    await page.goto("/security/lessons/keygen");
    const bench = page.locator(".hx-bench.cpu");
    await bench.getByLabel("Name").fill("Bob");
    await bench.getByRole("slider").press("End");
    await expect(bench.locator(".hx-out")).toContainText("Wrong serial");
    await bench.getByLabel("Name").fill("Alice");
    await bench.getByRole("button", { name: "Step forward" }).click();
    await expect(bench.locator("#bi")).toHaveText(/^2 of /);
    const next = bench.getByRole("button", { name: "Step forward" });
    await bench.getByRole("slider").press("End");
    await next.focus();
    await page.keyboard.press("ArrowLeft");
    await expect(next).toBeFocused();
});

test("the hex editor patches what lock prints, and undoes it", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    const bench = page.getByRole("group", { name: "Hex editor" });
    await bench.locator('[data-h="46"]').click();
    for (const k of "4f70656e6564") await page.keyboard.press(k);
    await bench.getByLabel("Password to try").fill("wrong");
    await bench.getByRole("button", { name: "Run lock" }).click();
    await expect(bench.locator(".hx-out b").first()).toHaveText("Opened");
    await bench.getByRole("button", { name: "Go to byte 202e" }).click();
    await expect(bench.locator('[data-h="46"]')).toBeFocused();
    await page.keyboard.press("ControlOrMeta+z");
    await expect(bench.locator(".hx-out")).toContainText("You changed bytes since. Run it again.");
    await bench.getByLabel("Hex", { exact: true }).fill("5");
    await page.keyboard.press("Tab");
    await expect(bench.getByLabel("Hex", { exact: true })).toHaveValue(/^[0-9a-f]{2}$/);
});

test("the compiler bench follows a line through both builds, and asks before it sends anything", async ({ page }) => {
    const sent: unknown[] = [];
    await page.route("**/api/security/compile", (r) => {
        sent.push(r.request().postDataJSON());
        return r.fulfill({ json: { ok: true, lines: ["make:", "        mov     eax, 5381", "        ret"], from: [0, 2, 5], messages: "" } });
    });
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench.cmp");
    await bench.locator("#cs4").click();
    await expect(bench.locator(".hx-cd")).toContainText("Line 4.");
    expect(await bench.locator("#p0 .cl.hot").count()).toBeGreaterThan(0);
    expect(await bench.locator("#p1 .cl.hot").count()).toBeGreaterThan(0);
    await bench.getByRole("button", { name: "GCC and MSVC" }).click();
    await expect(bench.locator("#p1")).toContainText("Compile sends your C and these flags to Compiler Explorer, a public website.");
    expect(sent).toEqual([]);
    await bench.locator("#p1").getByRole("button", { name: "Compile", exact: true }).click();
    await expect(bench.locator("#p1")).toContainText("Compiled live with x64 msvc");
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ compiler: "vc_v19_latest_x64", flags: "/O2 /GS-" });
});

test("the whole path solved ends it, and nothing breaks", async ({ page }) => {
    const o = await guide(page);
    const solved = Object.fromEntries(o.groups.flatMap((g) => g.steps.map((s) => [s.id, "2027-01-01T00:00:00Z"])));
    await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved } } }));
    await page.goto("/security");
    await expect(page.locator("main.hx h1")).toBeVisible();
    await page.goto("/security/path");
    await expect(page.getByRole("heading", { name: "All eight levels done" })).toBeVisible();
});

test("a failed load says so on every page, and Try again recovers", async ({ page }) => {
    let fail = true;
    await page.route("**/api/security", (r) => (fail ? r.abort() : r.fallback()));
    for (const at of ["", "/path", "/challenges"]) {
        fail = true;
        await page.goto(`/security${at}`);
        await expect(page.getByRole("button", { name: "Try again" })).toBeVisible({ timeout: 15_000 });
        await page.getByRole("button", { name: "Try again" }).click();
        fail = false; // the click's own retries find it back; a load already on its way must not take the button first
        await expect(page.locator("main.hx h1")).toBeVisible();
    }
});

test("a note that could not be saved survives a reload, and is saved once the server is back", async ({ page }) => {
    await clear(page, "t-gdb");
    // refused inside the page: a save sent as the page closes gets past a route
    await page.addInitScript(() => {
        const real = window.fetch;
        window.fetch = (at, o) => (o?.method === "PUT" && !sessionStorage.getItem("up") ? Promise.reject(new TypeError("down")) : real(at, o));
    });
    await page.goto("/security/c/t-gdb");
    const note = page.getByPlaceholder(/What the check does/);
    await note.fill("break at 0x1139");
    await expect(page.getByText("Kept on this device only.")).toBeVisible();
    await page.reload();
    await expect(note).toHaveValue("break at 0x1139");
    await expect(page.getByText("Kept on this device only.")).toBeVisible();
    await page.evaluate(() => sessionStorage.setItem("up", "1"));
    await page.locator(".hx-note").getByRole("button", { name: "Try again" }).click();
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    expect((await (await page.request.get("/api/security/steps/t-gdb")).json()).state.note).toBe("break at 0x1139");
    expect(await page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith("anneal.security.note")))).toEqual([]);
    await clear(page, "t-gdb");
});

test("solved is only said once it is saved, and once however fast it is pressed", async ({ page }) => {
    await clear(page, "t-gdb");
    let down = true;
    const sent: unknown[] = [];
    await page.route("**/api/security/steps/t-gdb", async (r) => {
        if (r.request().method() !== "PUT") return r.fallback();
        sent.push(r.request().postDataJSON());
        if (down) return r.abort();
        await new Promise((f) => setTimeout(f, 400));
        return r.fallback();
    });
    await page.goto("/security/c/t-gdb");
    await page.getByRole("button", { name: "Mark solved" }).click();
    await expect(told(page, "Not saved", "GDB: watch it run")).toBeVisible();
    await expect(page.getByRole("button", { name: "Mark solved" })).toBeVisible();
    await expect(page.locator(".k-tt").filter({ hasText: "solved" })).toHaveCount(0);
    down = false;
    sent.length = 0;
    await page.getByRole("button", { name: "Mark solved" }).dblclick();
    await expect(page.locator(".k-tt").filter({ hasText: "GDB" })).toHaveCount(1);
    expect(sent).toEqual([{ solved: true }]);
    await clear(page, "t-gdb");
});

test("a check on the path keeps the focus, and the address keeps the level", async ({ page }) => {
    await page.goto("/security/path?level=5");
    await expect(page.locator("#level-5 > button")).toHaveAttribute("aria-expanded", "true");
    await expect(page).toHaveURL(/level=5$/);
    await page.reload();
    await expect(page.locator("#level-5 > button")).toHaveAttribute("aria-expanded", "true");
    await page.locator("#level-6 > button").click();
    await expect(page).toHaveURL(/level=6$/);
    const row = page.locator("#level-6 .hx-st a").nth(8);
    await row.scrollIntoViewIfNeeded();
    await page.waitForTimeout(250); // the router forgets a scroll made while the address of the opened level is still changing
    await row.click();
    await page.goBack();
    await expect(page.locator("#level-5 > button")).toHaveAttribute("aria-expanded", "true");
    await expect(row).toBeInViewport();
    const gate = page.locator('.hx-gate[data-from="6"]');
    await gate.getByRole("button", { name: "I can do this" }).press("Enter");
    await expect(gate.getByRole("button", { name: "Undo" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(gate.getByRole("button", { name: "I can do this" })).toBeFocused();
});

test("a track's card and its page agree on where you are", async ({ page }) => {
    const g = guideOf(await guide(page));
    const games = g.group.get("games")!;
    // the first stage with something beside its must-learns: with those solved, and all before it, the card is still there
    const stages = g.routes.games!.stages.map((s) => s.items.flatMap((i) => g.step.get(i) ?? []));
    const at = stages.findIndex((l) => l.some((s) => s.priority !== "must"));
    const first = stages[at]!;
    const m = { ...g, solved: new Set([...stages.slice(0, at).flat(), ...first.filter((s) => s.priority === "must")].map((s) => s.id)), read: new Set<string>(), notes: new Map<string, string>(), passed: new Set<number>() };
    expect(first).toContain(nextIn(m, games));
});

test("no stylesheet of another area reaches into the section", async ({ page }) => {
    test.slow();
    const strays = () => page.evaluate(() => {
        const all = [...document.querySelectorAll("main.hx *")];
        const found = new Set<string>();
        /** A list of selectors, split at the commas that are not inside brackets. */
        const apart = (t: string) => {
            let deep = 0;
            return [...t].reduce<string[]>((l, c) => {
                deep += Number(c === "(") - Number(c === ")");
                if (c === "," && !deep) l.push("");
                else l[l.length - 1] += c;
                return l;
            }, [""]);
        };
        const walk = (rules: CSSRuleList) => {
            for (const r of rules) {
                if (r instanceof CSSStyleRule) {
                    // rules for every page (elements, `.vh`, the active link) are meant to reach it
                    for (const s of apart(r.selectorText)) if (/\./.test(s) && !/hx|\.vh$|a\.active/.test(s) && all.some((e) => e.matches(s))) found.add(s.trim());
                } else if ("cssRules" in r) walk((r as CSSGroupingRule).cssRules);
            }
        };
        for (const s of document.styleSheets) if (!s.href || new URL(s.href).origin === location.origin) walk(s.cssRules);
        return [...found];
    });
    for (const at of ["", "/path?level=2", "/tracks", "/tracks/games", "/roles/malware", "/challenges?topic=6", "/lessons", "/lessons/keygen", "/c/t-hex", "/c/hello", "/c/phx345"]) {
        await page.goto(`/security${at}`);
        await expect(page.locator("main.hx h1")).toBeVisible();
        expect(await strays(), at).toEqual([]);
    }
    await page.goto("/security/lessons/defences");
    for (const pair of ["Canary off and on", "GCC and Clang", "All three processors"]) {
        await page.locator(".hx-bench.cmp").getByRole("button", { name: pair }).click();
        expect(await strays(), pair).toEqual([]);
    }
});

test("the path, the skills and the map each hold what they should, once", async ({ page }) => {
    const o = await guide(page);
    const g = guideOf(o);
    const path = levels(g).flatMap((l) => l.steps.map((s) => s.id));
    expect(new Set(path).size).toBe(path.length);
    expect(g.skills.reduce((n, k) => n + k.steps.length, 0)).toBe(g.steps.length);
    await page.goto("/security");
    await expect(page.locator("[data-b]").first()).toBeVisible();
    const bytes = await page.locator("[data-b]").evaluateAll((l) => l.map((b) => (b as HTMLElement).dataset.b!));
    const tracks = ofKind(g, "track").flatMap((t) => t.steps.filter((s) => !s.level).map((s) => s.id));
    expect(bytes).toEqual([...path, ...tracks]);
    const strips = await page.locator("canvas[data-strip]").evaluateAll((l) => l.reduce((n, c) => n + parseInt(c.getAttribute("aria-label")!), 0));
    expect(bytes.length + strips).toBe(g.steps.length);
});

test("a skill lists its exercises, the address keeps the choice, and its challenges lead back to it", async ({ page }) => {
    const g = guideOf(await guide(page));
    const k = g.skill.get("vm-simple")!;
    await page.goto("/security/skills");
    await page.getByRole("link", { name: k.name, exact: true }).first().click();
    await expect(page.getByRole("heading", { name: k.name, level: 1 })).toBeVisible();
    await page.getByRole("button", { name: /^Must learn/ }).click();
    await expect(page).toHaveURL(/show=must/);
    const must = k.steps.filter((s) => s.priority === "must" && !s.repeats);
    await expect(page.locator(".hx-exh ~ ol.hx-steps > li")).toHaveCount(must.length);
    await page.locator("ol.hx-steps").getByRole("link", { name: must[0]!.title }).first().click();
    await expect(page.getByRole("link", { name: `Back to ${k.name}` })).toBeVisible();
    await page.getByRole("link", { name: `Back to ${k.name}` }).click();
    await expect(page).toHaveURL(/skills\/vm-simple\?show=must/);
    await page.goto("/security/skills?now=true");
    await expect(page.getByRole("button", { name: "Open to you now" })).toHaveAttribute("aria-pressed", "true");
    await page.getByRole("button", { name: "All skills" }).click();
    await expect(page.locator(".hx-skr")).toHaveCount(g.skills.length);
});

test("write-ups and techniques stay shut until they are asked for or the challenge is solved", async ({ page }) => {
    const id = "xuiuctf-2023-vmwhere1";
    await clear(page, id);
    const { step } = (await (await page.request.get(`/api/security/steps/${id}`)).json()) as { step: { tags: string[]; writeups: [string, string][] } };
    await page.goto(`/security/c/${id}`);
    const box = page.locator(".hx-wri");
    const link = box.getByRole("link", { name: step.writeups[0]![0] });
    await expect(box).toBeVisible();
    await expect(link).toBeHidden();
    await expect(page.getByText(/^Techniques:/)).toBeHidden();
    await box.locator("summary").click();
    await expect(link).toBeVisible();
    await page.request.put(`/api/security/steps/${id}`, { data: { solved: true } });
    await page.reload();
    await expect(link).toBeVisible();
    await clear(page, id);
});

test("two tabs on one challenge keep each other's notes, ticks and solved mark", async ({ page, context }) => {
    await clear(page, "t-gdb");
    const other = await context.newPage();
    for (const p of [page, other]) await p.goto("/security/c/t-gdb");
    const note = (p: Page) => p.getByLabel("Your notes");
    await note(other).fill("a long note from the phone");
    await expect(other.getByText("Saved", { exact: true })).toBeVisible();
    // this tab does not know yet
    await note(page).fill("from the desk");
    await expect(page.getByText("Both texts are here")).toBeVisible();
    await expect(note(page)).toHaveValue("a long note from the phone\n\nfrom the desk");
    expect((await stateOf(page, "t-gdb")).note).toBe("a long note from the phone\n\nfrom the desk");

    await other.getByRole("button", { name: "Task 1 done" }).click();
    await expect.poll(async () => (await stateOf(page, "t-gdb")).tasks[0]).toBe(true);
    await page.getByRole("button", { name: "Task 2 done" }).click();
    await expect.poll(async () => (await stateOf(page, "t-gdb")).tasks.slice(0, 2)).toEqual([true, true]);

    await page.getByRole("button", { name: "Mark solved" }).click();
    await expect.poll(async () => (await stateOf(page, "t-gdb")).solved_at).not.toBeNull();
    await other.waitForTimeout(5_100); // a page asks again at most every five seconds
    await other.evaluate(() => dispatchEvent(new Event("focus")));
    await expect(other.getByRole("button", { name: "Mark unsolved" })).toBeVisible();
    await expect(note(other)).toHaveValue("a long note from the phone\n\nfrom the desk");
    await clear(page, "t-gdb");
});

test("Back lands on the row at once, and a challenge shows its name before the rest of it has come", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.goto("/security/tracks/games");
    const row = page.locator(".hx-st a").nth(40);
    await row.scrollIntoViewIfNeeded();
    const at = await page.evaluate(() => scrollY);
    expect(at).toBeGreaterThan(1000);
    const title = await row.locator("strong").innerText();
    await page.route(/\/api\/security\/steps\//, async (r) => {
        await new Promise((done) => setTimeout(done, 1500));
        await r.continue();
    });
    await row.click();
    await expect(page.getByRole("heading", { level: 1, name: title })).toBeVisible({ timeout: 1000 });
    await expect(page.getByRole("status", { name: "Loading" })).toBeVisible();
    await expect(page.getByLabel("Your notes")).toBeVisible();
    await page.goBack();
    await expect(row).toBeInViewport();
    const seen = await page.evaluate(async () => {
        const ys: number[] = [];
        for (let i = 0; i < 12; i++) await new Promise((done) => requestAnimationFrame(() => (ys.push(scrollY), done(0))));
        return ys;
    });
    expect(new Set(seen).size, `it stands still: ${seen.join(" ")}`).toBe(1);
    expect(Math.abs(seen[0]! - at)).toBeLessThan(3);
});

test("on a phone what was just solved is said clear of the sheet", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security");
    await page.locator('[data-b="t-hex"]').click();
    const sheet = page.locator(".hx-sheet.on");
    await expect(sheet).toBeVisible();
    await sheet.getByRole("button", { name: /^Mark (solved|done)/ }).click();
    const said = page.locator(".k-tt").last();
    await expect(said).toBeVisible();
    await page.waitForTimeout(400);
    const [a, b] = [(await said.boundingBox())!, (await sheet.boundingBox())!];
    expect(a.y + a.height).toBeLessThanOrEqual(b.y);
    await said.getByRole("button", { name: "Undo" }).click();
});

test("a level typed as a search brings that level first", async ({ page }) => {
    await page.goto("/security/challenges?q=level%203");
    await expect(page.getByText("Level 3 is Shapes in memory.")).toBeVisible();
    await expect(page.locator("#res .hx-st").first()).toContainText("Level 3");
});

test("your own code compiles from the keyboard, one button sends it, and one message says what is wrong", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => {
        const bad = (r.request().postDataJSON() as { source: string }).source.includes("oops");
        return r.fulfill({ json: bad ? { ok: false, lines: [], from: [], messages: "<source>:1:1: error: unknown type name 'oops'" } : { ok: true, lines: ["f:", "        ret"], from: [0, 1], messages: "" } });
    });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit" }).click();
    const code = bench.getByLabel("C source, your version");
    await code.fill("int f(void) { return 1; }");
    await expect(bench.getByRole("button", { name: "Compile both" })).toHaveCount(1);
    await code.press("ControlOrMeta+Enter");
    await expect(bench.locator("#p1")).toContainText("Compiled live with");
    await expect(code).toBeFocused();
    await code.fill("oops f(void);");
    await bench.getByRole("button", { name: "Compile both" }).focus();
    await page.keyboard.press("Enter");
    await expect(bench.getByText("unknown type name 'oops'")).toHaveCount(1);
    // the button is gone, and the keyboard goes on in the code
    await expect(code).toBeFocused();
    // on a phone that is above what is in sight, so it goes on at the place the compiler complains about
    await page.setViewportSize({ width: 390, height: 844 });
    await code.fill("oops g(void);");
    await bench.getByRole("button", { name: "Compile both" }).click();
    await expect(bench.getByRole("button", { name: "Go to line 1, column 1" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(code).toBeFocused();
});

test("solving moves nothing under the pointer", async ({ page }) => {
    const id = "xuiuctf-2023-vmwhere1";
    await clear(page, id);
    await page.goto(`/security/c/${id}`);
    const button = page.getByRole("button", { name: "Mark solved" });
    await button.scrollIntoViewIfNeeded();
    const at = (await button.boundingBox())!;
    await button.click();
    const after = page.getByRole("button", { name: "Mark unsolved" });
    await expect(after).toBeVisible();
    const now = (await after.boundingBox())!;
    expect([Math.round(now.x), Math.round(now.y)]).toEqual([Math.round(at.x), Math.round(at.y)]);
    await clear(page, id);
});

test("a skill starts where the path first asks for it, and all of it can be solved", async ({ page }) => {
    const o = await guide(page);
    const k = o.skills.find((x) => x.id === "vm-simple")!;
    await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved: Object.fromEntries(k.steps.map((id) => [id, "2027-01-01T00:00:00Z"])) } } }));
    await page.goto("/security/skills/vm-simple?show=all");
    await expect(page.locator(".hx-skh").getByText("Learned")).toBeVisible();
    await expect(page.locator(".hx-pick")).toHaveCount(0);
    const n = await page.locator(".hx-exh + .hx-steps > li").count();
    await expect(page.locator(".hx-skh .hx-tkf")).toHaveText(`${n} of ${n} solved`);
    const first = o.groups.find((g) => g.kind === "level" && g.path.some((id) => k.steps.includes(id) && o.groups.some((x) => x.steps.some((s) => s.id === id && s.priority === "must"))))!;
    await expect(page.getByText(`Starts at level ${first.number}.`)).toBeVisible();
});

test("on a phone a tapped byte stays in sight above its sheet, and the tabs all fit", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security");
    const byte = page.locator('[data-b="t-gdb"]');
    await byte.evaluate((e) => scrollBy(0, e.getBoundingClientRect().top - 641));
    await byte.click();
    await expect.poll(async () => (await byte.boundingBox())!.y + 42 < (await page.locator(".hx-sheet").boundingBox())!.y).toBe(true);
    const tabs = page.locator(".hd-tabs");
    expect(await tabs.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
});

test("a level is landed on below the header when the letters arrive late", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    const inter = readFileSync(new URL("fixtures/fonts/inter.woff2", import.meta.url)).toString("base64");
    await page.route("https://fonts.googleapis.com/**", (r) => r.fulfill({ contentType: "text/css", body: `@font-face{font-family:"Late Inter";font-weight:100 900;font-display:swap;src:url(https://fonts.gstatic.com/late.woff2) format("woff2")}` }));
    await page.route("https://fonts.gstatic.com/late.woff2", async (r) => {
        await new Promise((done) => setTimeout(done, 500));
        await r.fulfill({ contentType: "font/woff2", headers: { "access-control-allow-origin": "*" }, body: Buffer.from(inter, "base64") });
    });
    // until then the letters are wide ones, so the lines above the level are longer
    await page.addInitScript(() => document.addEventListener("readystatechange", () => document.documentElement.style.setProperty("--sans", '"Late Inter",monospace'), { once: true }));
    await page.goto("/security/path?level=2");
    const level = page.locator("#level-2");
    await expect(level).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    const room = () => level.evaluate((e) => Math.round(e.getBoundingClientRect().top - parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h"))));
    await expect.poll(room).toBe(14);
});

test("a topic on the map offers what comes next in it, pressed or opened by its address", async ({ page }) => {
    const o = await guide(page);
    const model = { ...guideOf(o), solved: new Set(Object.keys(o.progress.solved)), read: new Set(o.progress.read), notes: new Map<string, string>(), passed: new Set(o.progress.passed) };
    const panel = page.locator(".hx-insp");
    for (const name of ["Crypto", "Kernel and firmware"]) {
        const topic = o.topics.indexOf(name);
        const next = nextAbout(model, topic)!;
        const open = levels(model).flatMap((g) => g.steps).filter((s) => s.topic === topic && s.priority === "must" && !model.solved.has(s.id));
        expect(next.id).toBe(open[0]!.id);
        await page.goto("/security");
        await page.getByRole("button", { name, exact: true }).click();
        await expect(panel.getByRole("heading")).toHaveText(next.title);
        await page.reload();
        await expect(panel.getByRole("heading")).toHaveText(next.title);
        await expect(panel.getByText(`Next in ${name}`)).toBeVisible();
        await expect(page.locator(`[data-b="${next.id}"]`)).toHaveClass(/\bsel\b/);
    }
});

test("Pick one for me draws from what can be started now, unless a difficulty is asked for", async ({ page }) => {
    const o = await guide(page);
    const model = { ...guideOf(o), solved: new Set(Object.keys(o.progress.solved)), read: new Set(o.progress.read), notes: new Map<string, string>(), passed: new Set(o.progress.passed) };
    const open = model.steps.filter((s) => !model.solved.has(s.id));
    const near = within(model, open);
    expect(near.length).toBeGreaterThan(20);
    expect(near.every((s) => (s.level ? s.level <= 2 : s.difficulty <= 2))).toBe(true);
    const ready = (s: { needs?: string[] }) => !s.needs?.some((n) => model.step.has(n) && !model.solved.has(n));
    expect(open.every(ready)).toBe(false);
    expect(near.every(ready)).toBe(true);
    const heap = find(model, { topic: 6, q: "heap" });
    expect(Math.max(...within(model, heap).map((s) => s.difficulty))).toBeLessThan(Math.max(...heap.map((s) => s.difficulty)));
    // the last of them every time, so the test knows which
    await page.addInitScript(() => (Math.random = () => 0.9999));
    for (const [search, from] of [["", near], ["?diff=5", free(model, open.filter((s) => s.difficulty === 5))]] as const) {
        await page.goto(`/security/challenges${search}`);
        await page.getByRole("button", { name: "Pick one for me" }).click();
        await expect(page.getByRole("heading", { level: 1 })).toHaveText(from.at(-1)!.title);
    }
});

test("on a phone what the compiler answered comes into sight, and a line of text says how it went", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.route("**/api/security/compile", (r) => {
        const bad = (r.request().postDataJSON() as { source: string }).source.includes("oops");
    const said = { ok: !bad, lines: bad ? [] : ["main:", "        mov     eax, 3", "        ret"], from: bad ? [] : [0, 1, 1], messages: bad ? "<source>:1:1: error: unknown type name 'oops'" : "" };
        return r.fulfill({ json: said });
    });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    const code = bench.getByRole("textbox", { name: /^C source/ });
    await code.fill("oops\n".repeat(30));
    await bench.getByRole("button", { name: "Compile both" }).click();
    await expect(bench.getByText("Does not compile", { exact: true })).toBeVisible();
    await expect(bench.getByText("unknown type name").first()).toBeInViewport();
    await code.fill("int main(void) { return 3; }\n" + "\n".repeat(30));
    await bench.getByRole("button", { name: "Compile both" }).click();
    await expect(bench.getByText("Compiled", { exact: true })).toBeVisible();
    await expect(bench.locator(".hx-lines").filter({ hasText: "mov" }).first()).toBeInViewport();
});

test("the map counts a track as its page does", async ({ page }) => {
    await page.goto("/security/tracks/games");
    const said = await page.getByText(/^\d+ of \d+ solved$/).first().textContent();
    const [, done, all] = said!.match(/(\d+) of (\d+)/)!;
    await page.goto("/security");
    await expect(page.getByRole("link", { name: /Game hacking/ }).first()).toContainText(`${done}/${all}`);
});

test("on a phone the filters open over the list wherever it is scrolled to", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/challenges");
    await page.getByRole("button", { name: "Show 40 more" }).waitFor();
    await page.evaluate(() => scrollTo(0, 2500));
    const button = page.getByRole("button", { name: /^Filters/ });
    await button.click();
    await expect(page.getByRole("button", { name: "4, Hard" })).toBeInViewport();
    expect(await page.evaluate(() => scrollY)).toBe(2500);
    await page.getByRole("button", { name: "4, Hard" }).click();
    await page.getByRole("button", { name: /^Show [\d,]+ challenges$/ }).click();
    await expect(page.getByRole("button", { name: "Remove Hard" })).toBeInViewport();
    await expect(button).toBeFocused();
    await expect(page.locator("#filters")).toBeHidden();
});

test("the C stands beside its builds only when all of it can be read there", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 1000 });
    // how wide a letter is depends on the font the reader gets, so a wider one is tried too
    for (const [at, beside, font] of [["/lessons/asm", true, ""], ["/c/hello", false, ""], ["/lessons/asm", true, "DejaVu Sans Mono"]] as const) {
        if (font) await page.addInitScript((f) => document.documentElement.style.setProperty("--code", `"${f}", monospace`), font);
        await page.goto(`/security${at}`);
        const source = page.locator(".hx-bench .csrc");
        await source.scrollIntoViewIfNeeded();
        const [c, left] = [(await source.boundingBox())!, (await page.locator(".hx-bench #p0").boundingBox())!];
        expect(left.x >= c.x + c.width - 1).toBe(beside);
        expect(await source.locator(".hx-lines").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(1);
    }
});

test("a chosen line and what it became are in the window together, and what is not is counted", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1440, height: 800 });
    await page.goto("/security/c/hello");
    const source = page.locator(".hx-bench .csrc");
    // the lines of this bench are to be matched first
    await source.getByRole("button", { name: "Show all" }).click();
    await source.evaluate((e) => scrollBy(0, e.getBoundingClientRect().top - 110));
    for (const line of [11, 12]) {
        await source.locator(`.cl[data-c="${line}"]`).click();
        await expect.poll(() => page.evaluate((c) => {
            const top = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h"));
            const inside = (e: Element, from: number, to: number) => e.getBoundingClientRect().top >= from - 4 && e.getBoundingClientRect().bottom <= to + 4;
            const panes = [...document.querySelectorAll(".hx-bench .cpane")].map((p) => {
                const list = p.querySelector(".hx-lines")!;
                const box = list.getBoundingClientRect();
                const own = [...list.querySelectorAll(`:scope > [data-c="${c}"]`)];
                const out = own.filter((e) => !inside(e, Math.max(box.top, top), Math.min(box.bottom, innerHeight))).length;
                return out === (parseInt(p.querySelector(".cmo")?.textContent ?? "0") || 0);
            });
            return [inside(document.querySelector(`.hx-bench .csrc [data-c="${c}"]`)!, top, innerHeight), ...panes];
        }, line)).toEqual([true, true, true]);
    }
});

test("a library counts the same in the list as on its own page", async ({ page }) => {
    const g = guideOf(await guide(page));
    await page.goto("/security/tracks");
    for (const l of ofKind(g, "library").slice(0, 4)) {
        const said = await page.locator(`.hx-lib a[href="/security/tracks/${l.id}"] small`).textContent();
        await page.goto(`/security/tracks/${l.id}`);
        await expect(page.getByText(/^\d+ of \d+ entries solved$/).first()).toHaveText(said!.replace("/", " of ") + " entries solved");
        await page.goBack();
    }
});

test("what is open is sorted into under way and ready to start, and a learned skill says so", async ({ page }) => {
    const o = await guide(page);
    const g = { ...guideOf(o), solved: new Set(Object.keys(o.progress.solved)), read: new Set(o.progress.read), notes: new Map<string, string>(), passed: new Set(o.progress.passed) };
    const first = nextUp(g)!.skill!;
    await page.goto("/security/skills?now=true");
    await expect(page.locator(".hx-sks").filter({ hasText: "Under way" }).getByRole("link", { name: first.name, exact: true })).toBeVisible();
    const k = g.skill.get("arm-read")!;
    const musts = k.once.filter((s) => s.priority === "must").map((s) => s.id);
    for (const id of musts) await page.request.put(`/api/security/steps/${id}`, { data: { solved: true } });
    await page.goto(`/security/skills/${k.id}`);
    await expect(page.locator(".hx-mus")).toContainText("Learned");
    await expect(page.getByRole("heading", { name: "Learn these first" })).toHaveCount(0);
    for (const id of musts) await clear(page, id);
    await page.reload();
    await expect(page.locator(".hx-mus")).toContainText(`0 of ${musts.length} must-learn`);
});

test("on a phone the topics of the skills fold, and Back finds them as they were left", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/skills");
    const crypto = page.getByRole("button", { name: /^5\s*Crypto/ });
    await expect(crypto).toHaveAttribute("aria-expanded", "false");
    await crypto.click();
    await expect(crypto).toHaveAttribute("aria-expanded", "true");
    await page.locator("#sk-5").getByRole("link").first().click();
    await expect(page.locator(".hx-mus").first()).toBeVisible();
    await page.goBack();
    await expect(crypto).toHaveAttribute("aria-expanded", "true");
});

test("a chosen line stays chosen in the next comparison", async ({ page }) => {
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench");
    await bench.locator('[aria-label^="C source"] .cl').nth(3).click();
    await expect(bench.getByText(/^Line 4\. At -O0/)).toBeVisible();
    await bench.getByRole("button", { name: "GCC and Clang" }).click();
    await expect(bench.getByText(/^Line 4\. With GCC/)).toBeVisible();
});

test("solving several says so in one message, and unsolving shuts the answer again", async ({ page }) => {
    const ids = ["phx345", "t-hex"];
    for (const id of ids) await clear(page, id);
    await page.goto("/security/c/phx345");
    await page.getByRole("button", { name: "Mark solved" }).click();
    await expect(page.locator(".k-tt")).toHaveCount(1);
    await page.reload();
    const answer = page.locator("details.hx-wri");
    await expect(answer).toHaveAttribute("open", "");
    await page.getByRole("button", { name: "Mark unsolved" }).click();
    await expect(answer).not.toHaveAttribute("open", "");
    await page.goto("/security/challenges?q=hex+editors");
    await page.locator('#res .hx-st:has(a[href$="/t-hex"]) .hx-ck').click();
    await page.getByRole("searchbox").fill("phoenix stack three");
    await page.locator('#res .hx-st:has(a[href$="/phx345"]) .hx-ck').click();
    await expect(page.getByText("2 solved just now")).toBeVisible();
    await expect(page.locator(".k-tt:not(.k-out)")).toHaveCount(1);
    for (const id of ids) await clear(page, id);
});

test("the list starts where the path does, and the search bar starts with this section", async ({ page }) => {
    const model = guideOf(await guide(page));
    await page.goto("/security/challenges");
    await expect(page.locator("#res .hx-st a").first()).toHaveText(new RegExp(levels(model)[0]!.steps[0]!.title));
    await page.keyboard.press("Control+k");
    await page.keyboard.type("heap");
    await expect(page.locator(".pk-opt.hd-sel")).toContainText("security");
});

test("the keyboard arrives on the new page's name, and Back returns it to what was opened", async ({ page }) => {
    const at = () => page.evaluate(() => (document.activeElement as HTMLElement).dataset.b ?? document.activeElement!.getAttribute("href") ?? document.activeElement!.tagName);
    await page.goto("/security/challenges");
    const row = page.locator("#res .hx-st a").nth(2);
    const href = await row.getAttribute("href");
    await row.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator(".hx-opc")).toBeVisible();
    await expect.poll(at).toBe("H1");
    await page.goBack();
    await expect.poll(at).toBe(href);
    await page.goto("/security");
    await page.locator('[data-b="t-hex"]').focus();
    await page.keyboard.press("Enter");
    await expect.poll(at).toBe("/security/c/t-hex");
    await page.keyboard.press("Enter");
    await expect.poll(at).toBe("H1");
    await page.goBack();
    await expect.poll(at).toBe("t-hex");
});

test("a line of C keeps its colour in every comparison, and Escape closes the pickers", async ({ page }) => {
    await page.goto("/security/c/hello");
    const colours = () => page.locator(".csrc .cl").evaluateAll((l) => l.map((e) => (e as HTMLElement).style.getPropertyValue("--c")));
    await page.getByRole("button", { name: "GCC and Clang", exact: true }).click();
    const was = await colours();
    await page.getByRole("button", { name: "x64 and ARM64", exact: true }).click();
    const now = await colours();
    was.forEach((c, i) => c && now[i] && expect(now[i], `line ${i + 1}`).toBe(c));
    expect(was.filter(Boolean).length).toBeGreaterThan(2);
    const change = page.getByRole("button", { name: /^Left build/ });
    await change.click();
    await expect(change).toHaveAttribute("aria-expanded", "true");
    await page.keyboard.press("Escape");
    await expect(change).toHaveAttribute("aria-expanded", "false");
    await expect(change).toBeFocused();
});

test("your own code says why it has no decompiled view, and a cleared version comes back by link or by Ctrl+Z", async ({ page }) => {
    await page.goto("/security/c/hello");
    await page.getByRole("button", { name: "Edit", exact: true }).click();
    const again = page.getByRole("button", { name: "Start over from the original" });
    await expect(again).toHaveCount(0);
    const code = page.getByLabel("C source, your version");
    await code.fill("int f(int a) { return a * 3; }");
    await page.locator("#p0 .cvw button", { hasText: "Decompiled" }).click();
    await expect(page.getByText("Your version has no decompiled view")).toBeVisible();
    await again.click();
    await expect(page.getByText("Your version has no decompiled view")).toHaveCount(0);
    await expect(code).toHaveValue(/^#include/);
    await code.press("ControlOrMeta+z");
    await expect(code).toHaveValue("int f(int a) { return a * 3; }");
    await again.click();
    // it is kept over a reload, until the code is changed
    await page.reload();
    await page.getByRole("button", { name: "Bring back your version" }).click();
    await expect(page.locator(".csrc .cl")).toHaveText([/int f\(int a\) \{ return a \* 3; \}/]);
    await page.locator("#p0").getByRole("button", { name: "See the original" }).click();
    await expect(page.locator(".hx-lines.dec")).toBeVisible();
});

test("the stepper draws the jump it took, and says nothing of a test that has not run", async ({ page }) => {
    await page.goto("/security/lessons/keygen");
    const zf = page.locator('.hx-reg[data-r="zf"]');
    await expect(zf).toContainText("no test yet");
    await page.locator("#nm").fill("Alice in Wonderland");
    await expect(page.getByText("Only the first 16 letters are used.")).toBeVisible();
    await expect(page.locator("#nm")).toHaveValue("Alice in Wonderl");
    const on = page.getByRole("button", { name: "Step forward" });
    await on.click();
    await expect(zf).toContainText("last test: not zero");
    await on.click();
    // the name is not empty, so je went on
    await expect(page.locator(".hx-jl.on")).toHaveCount(0);
    while (!(await page.locator("#pc14.hot").count())) await on.click();
    await expect(page.locator(".hx-jl.up.on")).toHaveCount(1);
    await expect(page.locator("#pc14")).toHaveAttribute("data-way", "jumps back to next");
});

test("while the challenges load the map already has its shape", async ({ page }) => {
    let free = () => {};
    const held = new Promise<void>((r) => (free = r));
    await page.route("**/api/security", async (r) => (await held, r.continue()));
    await page.goto("/security");
    const first = page.locator(".hx-dump .hx-ln:not(.hx-cols)>div").first();
    await expect(page.getByRole("status", { name: "Loading" })).toBeVisible();
    const was = (await first.boundingBox())!.y;
    free();
    await expect(page.locator("[data-b]").first()).toBeVisible();
    expect(Math.abs((await first.boundingBox())!.y - was)).toBeLessThanOrEqual(8);
});

test("the path marks the level in view apart from the one with your next challenge", async ({ page }) => {
    await page.goto("/security/path");
    const jump = page.locator(".hx-jmp button");
    await jump.nth(3).click();
    await expect(jump.nth(3)).toHaveAttribute("aria-current", "true");
    await expect(page.locator(".hx-jmp [aria-current]")).toHaveCount(1);
    await expect(page.getByText(/^Your next challenge is in level \d$/)).toBeVisible();
});

test("lines are matched by pressing an instruction, a wrong one says where it is from, and the score tells what was shown", async ({ page }) => {
    await page.goto("/security/c/hello");
    const said = page.locator(".hx-cd");
    const from = (line: number) => page.locator(`#p0 .cl[data-c="${line}"]`).first();
    await from(9).click();
    await expect(said).toContainText("Choose a line of C first");
    await page.locator('.csrc .cl[data-c="11"]').click();
    await expect(said).toContainText("Press an instruction it became");
    // nothing is given away yet
    await expect(page.locator(".cpane .cl.hot")).toHaveCount(0);
    await from(9).click();
    await expect(said).toContainText("No, that one came from line 9.");
    await expect(from(9).locator("i")).toHaveText("9");
    await expect(page.locator("#p0 .cl.hot")).toHaveCount(0);
    await from(11).click();
    await expect(said).toContainText("Right. Line 11.");
    await expect(page.locator("#p1 .cl.hot").first()).toBeVisible();
    await said.getByRole("button", { name: "Next line" }).click();
    await expect(said).toContainText("Line 12");
    // the keyboard passes over what is covered, and Enter takes the guess
    await page.locator("#p0 .hx-lines").focus();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Home");
    await expect(said).toContainText("Press an instruction it became");
    await page.keyboard.press("Enter");
    await expect(said).toContainText("No, that one came from line 8.");
    for (const n of [1, 2, 3, 4, 5]) {
        await said.getByRole("button", { name: "Show this line" }).click();
        if (n < 5) await said.getByRole("button", { name: "Next line" }).click();
    }
    await expect(said).toContainText("You matched 1 of 6 lines. 5 were shown.");
    await said.getByRole("button", { name: "Match them again" }).click();
    await expect(said).toHaveText("6 lines to match.");
});

test("the arrows go on from the line that was let go", async ({ page }) => {
    await page.goto("/security/lessons/asm");
    const line = page.locator(".csrc .cl.u").nth(1);
    await line.click();
    const n = Number(await line.getAttribute("data-c"));
    await line.click();
    await page.keyboard.press("ArrowDown");
    await expect(page.locator(".csrc [aria-selected=true]")).toHaveAttribute("data-c", String(n + 1));
});

test("a challenge has the same priority and notes wherever it is listed", async ({ page }) => {
    await page.goto("/security/path?level=1");
    const row = page.locator(".hx-st").filter({ hasText: "Warm-up" }).first();
    await expect(row).toContainText(/Practice|Optional/);
    await row.getByRole("link").click();
    await expect(page.locator(".hx-info")).toContainText(/(Practice|Optional), warm-up/);
});

test("a press on a track's bytes opens the track", async ({ page }) => {
    await page.goto("/security/tracks");
    const bytes = page.locator(".hx-tk .by").first();
    await bytes.scrollIntoViewIfNeeded();
    const b = (await bytes.boundingBox())!;
    await page.mouse.click(b.x + 12, b.y + 12);
    await expect(page).toHaveURL(/\/security\/tracks\/./);
});

test("a control pressed right after typing flags keeps both", async ({ page }) => {
    await page.goto("/security/c/threechips");
    const pane = page.locator("#p0");
    await pane.locator(".cbt").click();
    await pane.getByRole("textbox").fill("-g");
    await pane.getByRole("button", { name: /^Stack canary/ }).click();
    await expect(pane.locator(".cbt")).toContainText("canary");
    await expect(pane.locator(".cbt")).toContainText("-g");
    // and it stays that way once the flags have settled
    await page.waitForTimeout(400);
    await expect(pane.getByRole("button", { name: /^Stack canary/ })).toHaveAttribute("aria-pressed", "true");
    await expect(pane.getByRole("textbox")).toHaveValue("-g");
});

test("what to match and how the guess went stay in sight over a long listing", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/hello");
    await page.locator('.csrc .cl[data-c="12"]').click();
    await page.locator('#p0 .cl[data-c="11"]').last().click();
    const said = page.locator(".hx-cd");
    await expect(said).toContainText("No, that one came from line 11.");
    await expect(said.getByRole("button", { name: "Show this line" })).toBeInViewport();
    await page.locator('#p0 .cl[data-c="12"]').first().click();
    await expect(said.getByRole("button", { name: "Next line" })).toBeInViewport();
});

test("the focus is never under the header or the dock, and goes back after Undo", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/path?level=1");
    await page.locator(".hx-st a").nth(18).focus();
    const hidden = () => page.evaluate(() => {
        const css = getComputedStyle(document.documentElement);
        const r = document.activeElement!.getBoundingClientRect();
        return r.top < parseFloat(css.getPropertyValue("--hdr-h")) - 1 || r.bottom > innerHeight - (parseFloat(css.getPropertyValue("--dock-h")) || 0) + 1;
    });
    for (const key of ["Shift+Tab", "Tab"])
        for (let i = 0; i < 16; i++) {
            await page.keyboard.press(key);
            await expect.poll(hidden).toBe(false);
        }
    await page.goto("/security/c/bandit");
    const mark = page.getByRole("button", { name: /^Mark (un)?solved$/ });
    await mark.focus();
    const name = (await mark.textContent())!;
    await page.keyboard.press("Enter");
    const undo = page.locator(".k-tact").last();
    await undo.focus();
    await page.keyboard.press("Enter");
    await expect(mark).toBeFocused();
    await expect(mark).toHaveText(name);
});

test("the hex editor can undo after a reload", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    await page.locator('[data-h="20"]').click();
    await page.keyboard.type("4142");
    await expect(page.locator("#hn")).toHaveText("2 changed");
    await page.reload();
    const undo = page.getByRole("button", { name: "Undo", exact: true });
    await undo.click();
    await expect(page.locator("#hn")).toHaveText("1 changed");
    await expect(page.locator('[data-h="20"]')).toHaveText("41");
    // bytes kept before their order was: back to the real ones, one by one
    await page.evaluate(() => localStorage.removeItem("anneal.security.hex.lock.past"));
    await page.reload();
    await undo.click();
    await expect(page.locator("#hn")).toHaveText("0 changed");
});

test("filters that match nothing offer the one to drop", async ({ page }) => {
    await page.goto("/security/challenges?q=heap&topic=12");
    const way = page.locator(".hx-empty").getByRole("button").first();
    await expect(way).toContainText("Without");
    await way.click();
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
});

test("the last matched line leads to marking the challenge, and that to the next one", async ({ page }) => {
    await page.goto("/security/c/hello");
    await page.locator('.csrc .cl[data-c="8"]').click();
    const said = page.locator(".hx-cd");
    for (let i = 0; i < 6; i++) {
        await said.getByRole("button", { name: "Show this line" }).click();
        if (i < 5) await said.getByRole("button", { name: "Next line" }).click();
    }
    await said.getByRole("button", { name: "Mark done" }).click();
    await expect(said.getByRole("link", { name: /^Next/ })).toBeFocused();
    await page.locator(".k-tact").last().click();
    await expect(said.getByRole("button", { name: "Mark done" })).toBeVisible();
});

test("a decompiled side says that it does not follow a line, and leads back to the assembly", async ({ page }) => {
    await page.goto("/security/lessons/asm");
    await page.locator("#p0").getByRole("button", { name: /^Decompiled/ }).click();
    await page.locator('.csrc .cl[data-c="4"]').click();
    await expect(page.locator(".hx-cd")).not.toContainText("-O0");
    await page.locator("#p0").getByRole("button", { name: "Open the assembly" }).click();
    await expect(page.locator("#p0 .cl.hot").first()).toBeVisible();
    await expect(page.locator(".hx-cd")).toContainText("-O0");
});

test("a long note is shown whole", async ({ page }) => {
    await page.goto("/security/c/bandit");
    const note = page.locator("#note");
    await note.fill(Array.from({ length: 14 }, (_, i) => `line ${i}`).join("\n"));
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    await page.reload();
    await expect(note).toHaveValue(/line 13/);
    expect(await note.evaluate((e) => e.scrollHeight - e.clientHeight)).toBeLessThan(2);
    await note.fill("");
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
});

test("a search that finds nothing offers its words, put right, and the skills named after them", async ({ page }) => {
    await page.goto("/security/challenges?q=heap+wirehsark");
    const empty = page.locator(".hx-empty");
    await expect(empty.getByRole("button", { name: /^Only “wireshark”/ })).toBeVisible();
    await expect(empty.getByRole("link", { name: "Heap basics" })).toBeVisible();
    await empty.getByRole("button", { name: /^Only “heap”/ }).click();
    await expect(page.getByLabel("Search challenges")).toHaveValue("heap");
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
    // short for use after free
    await page.goto("/security/challenges?q=uaf");
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
});

test("a byte in the search bar has the colour of its topic", async ({ page }) => {
    await page.goto("/security");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.locator(".pk-in input")).toBeFocused();
    await page.keyboard.type("virtual machine");
    const colour = (glyph: string) => page.locator(".pk-opt", { has: page.locator(".pk-ico", { hasText: new RegExp(`^${glyph}$`) }) }).first().locator(".pk-ico").evaluate((e) => getComputedStyle(e).color);
    await expect(page.locator(".pk-ico", { hasText: /^81$/ }).first()).toBeVisible();
    expect(await colour("81")).not.toBe(await colour("23"));
});

test("a search puts a word of its own before the inside of another, marks it, and says where it is when the row does not show it", async ({ page }) => {
    const rows = page.locator("#res .hx-st");
    await page.goto("/security/challenges?q=rsa");
    await expect(rows.first().locator("strong mark")).toHaveText(/^rsa$/i);
    await expect(rows.filter({ hasText: /conversation|universal|traversal/i }).filter({ hasNot: page.locator("mark") })).toHaveCount(0);
    for (const [q, title] of [["rop", /\bROP\b/], ["gdb", /\bGDB\b/i], ["rootme", /^Root-Me/]] as const) {
        await page.goto(`/security/challenges?q=${q}`);
        await expect(rows.first().locator("strong")).toHaveText(title);
    }
    await page.goto("/security/challenges?q=heap+uaf");
    await expect(rows.first().locator("mark", { hasText: /use.after.free/i }).first()).toBeVisible();
    await page.goto("/security/challenges?q=crackmes");
    await expect(rows.getByText("Crackmes and keygens").first()).toHaveText(/^ (Skill|Topic): Crackmes and keygens\.$/);
});

test("the difficulty and a number that is searched for stand in the address as they are", async ({ page }) => {
    await page.goto("/security/challenges?q=63");
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
    await expect(page).toHaveURL(/\?q=63$/);
    await page.goto("/security/challenges");
    await page.getByRole("button", { name: /^3, / }).click();
    await expect(page).toHaveURL(/\?diff=3$/);
    await page.goto("/security/challenges?diff=%223%22");
    await expect(page.getByRole("button", { name: /^3, / })).toHaveAttribute("aria-pressed", "true");
});

test("code in a row stays in its sentence", async ({ page }) => {
    await page.goto("/security/challenges?q=C02+Mirror");
    const code = page.locator("#res .hx-st").first().locator("a>span .nb");
    await expect(code.first()).toBeVisible();
    expect(await code.evaluateAll((l) => l.map((e) => getComputedStyle(e).display).filter((d) => d === "block"))).toEqual([]);
});

test("Run leaves time to read each step, or is fast and says only which letter it is at", async ({ page }) => {
    await page.goto("/security/lessons/keygen");
    const bench = page.locator(".hx-bench.cpu");
    await bench.getByRole("button", { name: "Run", exact: true }).click();
    await expect(bench.locator("#bi")).toHaveText(/^2 of /);
    await page.waitForTimeout(900);
    await expect(bench.locator("#bi")).toHaveText(/^2 of /);
    await bench.getByRole("button", { name: "Fast" }).click();
    await expect(bench.locator(".hx-say")).toContainText("Letter 2 of 5: l");
    await expect(bench.locator(".hx-out")).toContainText("Registered", { timeout: 15_000 });
    await page.reload();
    await expect(bench.getByRole("button", { name: "Fast" })).toHaveAttribute("aria-pressed", "true");
});

test("on a phone the stepper is in sight with its buttons", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/lessons/keygen");
    const bench = page.locator(".hx-bench.cpu");
    await bench.evaluate((e) => scrollBy({ top: e.getBoundingClientRect().top - 100, behavior: "instant" }));
    for (const part of [".hx-name", "#bc", "#ba", '[data-r="zf"]', ".hx-say", "#bg", "#bp"]) await expect(bench.locator(part)).toBeInViewport({ ratio: 1 });
    const [say, buttons, dock] = await page.evaluate(() => [document.querySelector(".hx-say span")!.getBoundingClientRect().bottom, document.querySelector("#bp")!.getBoundingClientRect().top, innerHeight - parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dock-h"))]);
    expect(say).toBeLessThanOrEqual(buttons);
    expect((await bench.locator("#bp").boundingBox())!.y + 44).toBeLessThanOrEqual(dock);
});

test("a version that does not compile says so once, marks its line, and the message leads there", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => r.fulfill({ json: { ok: false, lines: [], from: [], messages: "<source>:3:5: error: unknown type name 'oops'\n<source>:1:1: note: here" } }));
    await page.goto("/security/c/threechips");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    const code = bench.getByLabel("C source, your version");
    await code.fill("int a;\nint c;\nint oops b;\n");
    await bench.getByRole("button", { name: "Compile all three" }).click();
    await expect(bench.getByText("Does not compile", { exact: true })).toBeVisible();
    await expect(bench.locator(".cgt .bad")).toHaveText(/^3\s*$/);
    await expect(bench.locator(".cno:visible")).toHaveCount(0);
    await expect(bench.locator(".cbt:visible")).toHaveCount(3);
    await bench.getByRole("button", { name: "Go to line 3, column 5" }).click();
    await expect(code).toBeFocused();
    expect(await code.evaluate((e: HTMLTextAreaElement) => e.selectionStart)).toBe("int a;\nint c;\nint ".length);
    await code.fill("int a;");
    await expect(bench.locator(".cgt .bad")).toHaveCount(0);
});

test("the map's label goes once a byte is pressed or the arrows move on", async ({ page }) => {
    await page.goto("/security");
    const byte = page.locator("button[data-b]").nth(5);
    const label = page.locator(".hx-tip.on");
    await byte.hover();
    await expect(label).toHaveCount(1);
    await byte.click();
    await expect(label).toHaveCount(0);
    await page.locator("button[data-b]").nth(6).hover();
    await expect(label).toHaveCount(1);
    await page.keyboard.press("ArrowRight");
    await expect(label).toHaveCount(0);
});

test("the ring of a track's link is around its card", async ({ page }) => {
    await page.goto("/security/tracks");
    const link = page.locator(".hx-tk h2 a").first();
    await expect(link).toBeVisible();
    await page.keyboard.press("Tab");
    await link.focus();
    expect(await link.evaluate((e) => [getComputedStyle(e).outlineStyle, getComputedStyle(e, "::after").outlineStyle])).toEqual(["none", "solid"]);
});

test("code that is wider than the editor is seen while it is typed", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/hello");
    await page.getByRole("button", { name: "Edit", exact: true }).click();
    const code = page.getByLabel("C source, your version").or(page.getByRole("textbox", { name: /^C source/ })).first();
    const at = () => code.evaluate((e) => ({ field: e.scrollLeft, box: e.parentElement!.parentElement!.scrollLeft }));
    await code.press("ControlOrMeta+End");
    await page.keyboard.type(`// ${"x".repeat(120)} THE END`);
    await expect.poll(async () => (await at()).box).toBeGreaterThan(300);
    expect((await at()).field).toBe(0);
    await page.keyboard.press("Home");
    await expect.poll(async () => (await at()).box).toBe(0);
});

test("on a wide page what the compiler answered comes into sight, and the keyboard stays in the code", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => {
        const bad = (r.request().postDataJSON() as { source: string }).source.includes("oops");
        return r.fulfill({ json: { ok: !bad, lines: bad ? [] : ["f:", ...Array<string>(20).fill("        ret")], from: bad ? [] : [0, ...Array<number>(20).fill(1)], messages: bad ? "<source>:1:1: error: unknown type name 'oops'" : "" } });
    });
    await page.goto("/security/c/threechips");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    const code = bench.getByLabel("C source, your version").or(bench.getByRole("textbox", { name: /^C source/ })).first();
    await code.fill("int a;");
    await bench.getByRole("button", { name: "Compile all three" }).click();
    await expect(bench.locator("#p0 .cl").nth(4)).toBeInViewport();
    await expect(code).toBeFocused();
    await page.evaluate(() => scrollTo({ top: 0, behavior: "instant" }));
    await code.fill("oops a;");
    await code.press("ControlOrMeta+Enter");
    // said once, as soon as the last of the three has answered
    await expect(bench.getByText("unknown type name 'oops'")).toHaveCount(1);
    await expect(bench.getByText("unknown type name 'oops'")).toBeInViewport();
    await expect(code).toBeFocused();
});

test("on a short window the levels to jump to are in sight on the path", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 740 });
    await page.goto("/security/path");
    await expect(page.locator(".hx-blk").first()).toBeVisible();
    await page.evaluate(() => scrollTo({ top: 900, behavior: "instant" }));
    await expect(page.getByRole("button", { name: /^Level 8,/ }).last()).toBeInViewport({ ratio: 1 });
    await expect(page.getByText(/^Your next challenge is in level/)).toBeInViewport({ ratio: 1 });
});

test("a reload keeps the place on the page, with what was open", async ({ page }) => {
    await page.goto("/security/path");
    await page.locator("#level-4").getByRole("button").first().click();
    await expect(page.locator("#level-4 .hx-st").first()).toBeVisible();
    for (const path of ["", "/security/tracks/games", "/security/lessons/asm"]) {
        if (path) await page.goto(path);
        await expect(page.locator("h1").first()).toBeVisible();
        await expect.poll(() => page.evaluate(() => document.documentElement.scrollHeight)).toBeGreaterThan(3200);
        await page.waitForTimeout(700); // the jump to the level ends first
        await page.evaluate(() => scrollTo({ top: 2100, behavior: "instant" }));
        await page.reload();
        await expect.poll(() => page.evaluate(() => Math.round(scrollY))).toBe(2100);
        if (!path) await expect(page.locator("#level-4 .hx-st").first()).toBeVisible();
    }
    // opened anew, the same address starts at its top
    await page.goto("/security/lessons/keygen");
    await expect(page.locator(".hx-bench.cpu")).toBeVisible();
    expect(await page.evaluate(() => scrollY)).toBe(0);
});

test("a stage of a track has its address", async ({ page }) => {
    await page.goto("/security/tracks/games");
    await page.locator(".hx-js button").nth(3).click();
    await expect(page).toHaveURL(/\?stage=4$/);
    await page.goto("/security/tracks");
    await page.goto("/security/tracks/games?stage=4");
    await expect.poll(() => page.locator("#stage-3").evaluate((e) => Math.round(e.getBoundingClientRect().top))).toBeLessThan(200);
    await page.goto("/security/tracks/games?stage=99");
    await expect(page.locator("#stage-0")).toBeVisible();
});

test("a challenge solved in one track is ticked in every track that holds it, and in no other", async ({ page }) => {
    await clear(page, "t-gdb");
    const g = guideOf(await guide(page));
    const has = g.inRoles.get("t-gdb")!;
    const not = g.roles.find((r) => !has.includes(r))!;
    expect(has.length).toBeGreaterThan(1);
    const counts = async () => Number(/^\d+/.exec(await page.locator(".hx-way .hx-tkf").innerText())![0]);
    await page.goto(`/security/roles/${not.id}`);
    const other = await counts();
    await page.goto(`/security/roles/${has[0]!.id}`);
    await page.getByRole("button", { name: `Solved: ${g.step.get("t-gdb")!.title}`, exact: true }).click();
    await expect(page.locator(".k-tt")).toContainText(`Ticked in ${has.length} tracks`);
    for (const r of has.slice(1)) {
        await page.goto(`/security/roles/${r.id}`);
        await expect(page.locator('[data-row="t-gdb"] .hx-ck')).toHaveAttribute("aria-pressed", "true");
    }
    await page.goto(`/security/roles/${not.id}`);
    expect(await counts()).toBe(other);
    await page.goto("/security/c/t-gdb");
    await expect(page.locator(".hx-rt-in li")).toHaveCount(has.length);
    await page.locator(".hx-rt-in a").last().click();
    await expect(page).toHaveURL(new RegExp(`/security/roles/${has.at(-1)!.id}$`));
    await expect(page.locator('[data-row="t-gdb"]')).toBeInViewport();
    await clear(page, "t-gdb");
});

test("the tracks by job lean on different topics, and a card says what its track says", async ({ page }) => {
    const g = guideOf(await guide(page));
    expect(new Set(g.roles.map((r) => r.mix.slice(0, 2).map(([t]) => t).join())).size).toBeGreaterThan(g.roles.length / 2);
    // the same challenge counts in one track and is an extra in another
    expect([...g.inRoles].some(([id, l]) => l.some((r) => r.mark.get(id) === "core") && l.some((r) => r.mark.get(id) === "extra"))).toBe(true);
    await page.goto("/security/tracks");
    const card = page.locator(".hx-rt-grid .hx-tk").nth(2);
    const count = await card.locator(".hx-tkf span").last().innerText();
    await card.getByRole("heading").getByRole("link").click();
    await expect(page.locator(".hx-way .hx-tkf")).toHaveText(`${count} solved`);
});

test("the extras of a track can be left out, which its address keeps with the stage", async ({ page }) => {
    const r = guideOf(await guide(page)).roles.find((x) => x.id === "malware")!;
    await page.goto("/security/roles/malware");
    await expect(page.locator("[data-row]")).toHaveCount(r.steps.length);
    await page.locator(".hx-js button").nth(2).click();
    await page.getByRole("button", { name: "Core only" }).click();
    await expect(page).toHaveURL(/stage=3/);
    await expect(page).toHaveURL(/show=core/);
    await expect(page.locator("[data-row]")).toHaveCount(r.core.length);
    await page.reload();
    await expect(page.locator("[data-row]")).toHaveCount(r.core.length);
    // a link to an extra brings the extras back
    const extra = r.steps.find((s) => r.mark.get(s.id) === "extra")!;
    await page.goto(`/security/roles/malware?show=core&step=${extra.id}`);
    await expect(page.locator(`[data-row="${extra.id}"]`)).toBeInViewport();
});

test("a challenge opened from a track by job names what counts next there, and leads back", async ({ page }) => {
    const r = guideOf(await guide(page)).roles.find((x) => x.id === "malware")!;
    await page.goto("/security/roles/malware");
    await page.locator("[data-row] a").first().click();
    await expect(page.getByRole("heading", { name: `Next in ${r.name}` })).toBeVisible();
    await page.locator(".hx-rt-nxt a").click();
    await expect(page.getByRole("link", { name: `Back to ${r.name}` })).toBeVisible();
    await page.getByRole("link", { name: `Back to ${r.name}` }).click();
    await expect(page).toHaveURL(/\/security\/roles\/malware/);
    await page.goto("/security/roles/nothing");
    await expect(page.getByRole("heading", { name: "There is no track called nothing" })).toBeVisible();
});

test("the lines are matched from the keyboard with one button", async ({ page }) => {
    await page.goto("/security/c/hello");
    await page.locator(".csrc .cl.u").first().click();
    await page.getByRole("button", { name: "Show this line" }).focus();
    for (const name of ["Next line", "Show this line", "Next line", "Show this line"]) {
        await page.keyboard.press("Enter");
        await expect(page.getByRole("button", { name })).toBeFocused();
    }
});

test("a library, a contest and the lessons say what to open next", async ({ page }) => {
    await page.goto("/security/tracks/x-csaw-quals-2023");
    const card = page.locator(".hx-way .hx-pick");
    await expect(card).toContainText("Start with");
    const title = await card.locator("strong").innerText();
    await card.click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
    await page.goto("/security/lessons");
    await expect(card).toContainText(/^Read (next|first)/);
});

test("a byte is found with 0x before it, and a misspelt word is put right", async ({ page }) => {
    await page.goto("/security/challenges?q=0x41");
    await expect(page.locator(".hx-code1")).toHaveText("41means Protections, very easy");
    await page.goto("/security/challenges?q=keygn");
    await expect(page.locator(".hx-empty p")).toHaveCount(1);
    await expect(page.locator(".hx-empty")).toContainText("Nothing has “keygn”. Did you mean keygen?");
});

test("a note the server already has leaves no copy on the device", async ({ page }) => {
    await clear(page, "t-gdb");
    await page.request.put("/api/security/steps/t-gdb", { data: { note: "break at 0x1139", note_from: "" } });
    await page.addInitScript(() => {
        if (sessionStorage.getItem("seen")) return;
        sessionStorage.setItem("seen", "1");
        localStorage.setItem("anneal.security.note.t-gdb", JSON.stringify({ text: "break at 0x1139", from: "" }));
    });
    const note = page.getByPlaceholder(/What the check does/);
    await page.goto("/security/c/t-gdb");
    await expect(note).toHaveValue("break at 0x1139");
    await expect.poll(() => page.evaluate(() => localStorage.getItem("anneal.security.note.t-gdb"))).toBeNull();
    // changed on another device later: only the new text is shown
    await page.request.put("/api/security/steps/t-gdb", { data: { note: "break at main", note_from: "break at 0x1139" } });
    await page.reload();
    await expect(note).toHaveValue("break at main");
    await clear(page, "t-gdb");
});

test("a contest and a library go from the easiest up, and start with the easiest must-learn", async ({ page }) => {
    for (const id of ["x-csaw-quals-2023", "lib-cm"]) {
        await page.goto(`/security/tracks/${id}`);
        await expect(page.locator(".hx-steps .hx-st").first()).toBeVisible();
        const lists = await page.locator(".hx-steps").evaluateAll((l) => l.map((e) => [...e.querySelectorAll(".hx-st")].map((r) => ({ hard: Number(r.querySelector(".hx-b")!.textContent!.trim()[1]), must: !!r.querySelector(".hx-pr")?.textContent?.includes("Must"), title: r.querySelector("strong")!.firstChild!.textContent!, open: !r.classList.contains("ok") }))));
        for (const l of lists) for (const [i, r] of l.entries()) if (i) expect(r.hard * 2 - Number(r.must)).toBeGreaterThanOrEqual(l[i - 1]!.hard * 2 - Number(l[i - 1]!.must));
        const must = lists.flat().filter((r) => r.must && r.open);
        const named = (await page.locator(".hx-way .hx-pick strong").innerText()).trim();
        expect(must.find((r) => r.title.trim() === named)?.hard).toBe(Math.min(...must.map((r) => r.hard)));
    }
});

test("the search bar finds levels, tracks and contests by name, and a byte of the map", async ({ page }) => {
    await page.goto("/security");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    const first = page.locator(".pk-opt").first();
    for (const [q, name] of [["CSAW Quals 2023", "CSAW Quals 2023"], ["crypto track", "Crypto track"], ["level 3", "Level 3: "], ["other languages", "Level 4: Other languages"], ["63", "Exploitation, medium"]] as const) {
        await page.keyboard.press("ControlOrMeta+k");
        await page.locator(".pk-in input").fill(q);
        await expect(first).toContainText(name);
        await page.keyboard.press("Escape");
        await expect(page.locator(".pk-in")).toHaveCount(0);
    }
    await page.keyboard.press("ControlOrMeta+k");
    await page.locator(".pk-in input").fill("63");
    await expect(first).toContainText("Exploitation, medium");
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/\/security\/challenges\?q=63$/);
});

test("a skill says how far it is, what to learn and read, and only then what to do", async ({ page }) => {
    for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await page.goto("/security/skills/vm-simple");
        const tops = await Promise.all([page.locator(".hx-skh"), page.locator(".hx-fst"), page.getByRole("heading", { name: "Read first" }), page.getByRole("heading", { name: /^Exercises/ }), page.locator(".hx-exh ~ .hx-steps")].map(async (l) => (await l.boundingBox())!.y));
        expect(tops).toEqual([...tops].sort((a, b) => a - b));
        // what to open next stands at the head, above what to read
        const card = page.locator(".hx-pick");
        await expect(card).toHaveCount(1);
        expect((await card.boundingBox())!.y).toBeLessThan(tops[2]!);
    }
});

test("the way back from a challenge lands on its row, with the keyboard on it", async ({ page }) => {
    for (const id of ["xuiuctf-2023-vmwhere1", "phx345", "xcsaw-quals-2023-whataxor"]) {
        const there = await page.request.get(`/api/security/steps/${id}`);
        if (!there.ok()) continue;
        await page.goto(`/security/c/${id}`);
        await page.locator(".hx-bks a").last().click();
        const row = page.locator(`[data-row="${id}"]`);
        await expect(row.locator("a")).toBeFocused();
        await expect(row).toBeInViewport({ ratio: 1 });
        await expect(page).not.toHaveURL(/step=/);
    }
});

test("a message that something was not saved names it, and goes once it is", async ({ page }) => {
    await clear(page, "t-pe");
    let down = true;
    await page.route("**/api/security/steps/t-pe", (r) => (down && r.request().method() === "PUT" ? r.abort() : r.fallback()));
    await page.goto("/security/path?level=1");
    const tick = page.locator('[data-row="t-pe"] button').first();
    await tick.click();
    const lost = told(page, "Not saved", "PE viewers, readelf and otool");
    await expect(lost).toBeVisible();
    down = false;
    await page.waitForTimeout(600); // a second press this soon would count as a double click
    await tick.click();
    await expect(told(page, "Solved", "PE viewers, readelf and otool")).toBeVisible();
    await expect(lost).toHaveCount(0);
    await clear(page, "t-pe");
});

test("what was compiled is still there after a reload, and every build says when what it shows is older", async ({ page }) => {
    let sent = 0;
    await page.route("**/api/security/compile", (r) => {
        sent++;
        const bad = (r.request().postDataJSON() as { source: string }).source.includes("oops");
        return r.fulfill({ json: { ok: !bad, lines: bad ? [] : ["f:", "        ret"], from: bad ? [] : [0, 1], messages: bad ? "<source>:1:1: error: unknown type name 'oops'" : "" } });
    });
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    const code = bench.locator("textarea");
    await code.fill("oops a;");
    await code.press("ControlOrMeta+Enter");
    await expect(bench.getByText("Last that compiled")).toHaveCount(2);
    await expect(bench.locator("#p1").getByText("Last that compiled")).toBeVisible();
    await code.fill("int a;");
    await code.press("ControlOrMeta+Enter");
    await expect(bench.getByText(/Compiled live with/)).toHaveCount(2);
    const before = sent;
    await page.reload();
    await expect(bench.getByText(/Compiled earlier with/)).toHaveCount(2);
    await expect(bench.locator("#p0 .cl").first()).toBeVisible();
    expect(sent).toBe(before);
});

test("without a connection nothing looks solved, read or ticked that is not", async ({ page, context }) => {
    await clear(page, "t-gdb");
    await page.goto("/security/c/t-gdb");
    const solve = page.getByRole("button", { name: "Mark solved" });
    const task = page.getByRole("button", { name: "Task 1 done" });
    await expect(solve).toBeVisible();
    await context.setOffline(true);
    await solve.click();
    await expect(told(page, "Not saved", "GDB: watch it run")).toBeVisible();
    await expect(page.getByText("It is back to how it was.").first()).toBeVisible();
    await expect(solve).toBeVisible();
    await expect(page.locator(".hx-opc.done")).toHaveCount(0);
    await task.click();
    await expect(told(page, "Not saved", "Task 1")).toBeVisible();
    await expect(task).toHaveAttribute("aria-pressed", "false");
    await page.getByRole("link", { name: "Map", exact: true }).click();
    await expect(page.locator('[data-b="t-gdb"]')).not.toHaveClass(/done/);
    await context.setOffline(false);
});

test("the big byte keeps its size when the challenge is solved", async ({ page }) => {
    for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await clear(page, "t-gdb");
        await page.goto("/security/c/t-gdb");
        const size = () => page.evaluate(() => [document.querySelector(".hx-opc")!, document.querySelector("h1")!].map((e) => [(e as HTMLElement).offsetLeft, (e as HTMLElement).offsetWidth, (e as HTMLElement).offsetHeight]));
        await expect(page.getByRole("button", { name: "Mark solved" })).toBeVisible();
        const before = await size();
        await page.getByRole("button", { name: "Mark solved" }).click();
        await expect(page.locator(".hx-opc.done")).toBeVisible();
        expect(await size()).toEqual(before);
    }
    await clear(page, "t-gdb");
});

test("the search bar puts a skill with the words in its name before the challenges", async ({ page }) => {
    await page.goto("/security");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    for (const q of ["heap", "virtual machines"]) {
        await page.keyboard.press("ControlOrMeta+k");
        await page.locator(".pk-in input").fill(q);
        await expect(page.getByText(/^See all \d+ in Challenges$/)).toBeVisible();
        const kinds = (await page.locator(".pk-opt em").allTextContents()).map((t) => t.trim().toLowerCase());
        expect(kinds[0]).toMatch(/^(lesson|skill)$/);
        expect(kinds.indexOf("skill")).toBeGreaterThanOrEqual(0);
        expect(kinds.indexOf("skill")).toBeLessThan(kinds.indexOf("challenge"));
        await page.keyboard.press("Escape");
        await expect(page.locator(".pk-in")).toHaveCount(0);
    }
});

test("an answer that is not ours is put in words", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => r.fulfill({ status: 502, contentType: "text/html", body: "<h1>Bad gateway</h1>" }));
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.locator("textarea").fill("int a;");
    await bench.locator("textarea").press("ControlOrMeta+Enter");
    await expect(bench.getByText("Anneal could not be reached. Your code is kept. Try again in a moment.").first()).toBeVisible();
    await expect(bench).not.toContainText(/502|Bad gateway/);
});

test("only one line is marked at a time in the bench", async ({ page }) => {
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench.cmp");
    await bench.locator("#p0 .cl.u").first().click();
    await expect(bench.locator("#p0 .cl.cur")).toHaveCount(1);
    await bench.locator(".csrc .cl.u").last().click();
    await expect(bench.locator("#p0 .cl.cur")).toHaveCount(0);
});

test("the map says how much of it is solved, and its squares show which one is pointed at", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator(".hx-seg", { has: page.getByRole("heading", { name: "The path" }) })).toContainText(/eight levels, \d+ of \d+ solved/);
    await expect(page.locator(".hx-seg", { hasText: "Libraries and contests" })).toContainText(/\d+ of [\d,]+ solved/);
    const strip = page.locator("canvas[data-strip]").nth(2);
    await strip.scrollIntoViewIfNeeded();
    await page.evaluate(() => window.scrollBy(0, 200));
    const r = (await strip.boundingBox())!;
    await page.mouse.move(r.x + 100, r.y + r.height / 2);
    const tip = (await page.locator(".hx-tip.on").boundingBox())!;
    const now = (await strip.boundingBox())!;
    expect(tip.y + tip.height <= now.y + 1 || tip.y >= now.y + now.height).toBe(true);
    await expect(page.locator(".hx-tipb")).toBeVisible();
});

test("a pick without filters leaves out repeats, contest servers and the optional", async ({ page }) => {
    const all = (await guide(page)).groups.flatMap((g) => g.steps);
    expect(all.some((s) => s.server)).toBe(true);
    const l = worth(all);
    expect(l.length).toBeGreaterThan(500);
    expect(l.filter((s) => s.repeats || s.server || s.priority === "optional")).toEqual([]);
    // when only such tasks are left, they can still be picked
    const servers = all.filter((s) => s.server);
    expect(worth(servers)).toEqual(servers);
});

test("on a phone the end of a run is read over its buttons, and a low window gets the buttons out of the way", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/lessons/keygen");
    const cpu = page.locator(".hx-bench.cpu");
    await expect(cpu.locator("#bi")).toBeVisible();
    await cpu.evaluate((e) => window.scrollTo(0, e.getBoundingClientRect().top + window.scrollY - 110));
    await cpu.locator("#bg").focus();
    await page.keyboard.press("End");
    await expect(cpu.locator("#bi")).toHaveText("50 of 50");
    await expect(cpu.locator(".hx-say .res")).toHaveText("0c42dc99 Registered");
    await expect(cpu.locator(".hx-say .res")).toBeInViewport({ ratio: 1 });
    const way = () => cpu.locator(".hx-ctl").evaluate((e) => getComputedStyle(e).position);
    expect(await way()).toBe("sticky");
    await page.setViewportSize({ width: 720, height: 450 });
    expect(await way()).toBe("static");
});

test("a level joins other words, and solved and unsolved can be typed", async ({ page }) => {
    await clear(page, "t-gdb");
    await page.goto("/security/challenges?q=level 3 crackme");
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
    await expect(page.locator("#res .hx-st").first()).toContainText("Level 3");
    // a word that other challenges have and none of level 3, whatever was added to the guide
    const o = await guide(page);
    const model = { ...guideOf(o), solved: new Set<string>(), read: new Set<string>(), notes: new Map<string, string>(), passed: new Set<number>() };
    const word = model.steps.flatMap((s) => s.title.toLowerCase().match(/\b[a-z]{6,}\b/g) ?? []).find((w) => !find(model, { q: `level 3 ${w}` }).length)!;
    await page.goto(`/security/challenges?q=level 3 ${word}`);
    await expect(page.getByText(`Level 3 has no challenge with “${word}”.`)).toBeVisible();
    await page.getByRole("button", { name: /^Only “level 3”/ }).click();
    await expect(page.getByText("Level 3 is Shapes in memory. Its challenges come first.")).toBeVisible();
    const box = page.getByRole("searchbox", { name: "Search challenges" });
    await box.fill("unsolved gdb: watch");
    await expect(page.locator('[data-row="t-gdb"]')).toBeVisible();
    await expect(page.getByText("Only the ones you have not solved.")).toBeVisible();
    // a row that was just ticked stays where it is
    await page.locator('[data-row="t-gdb"] button').first().click();
    await expect(told(page, "Solved", "GDB: watch it run")).toBeVisible();
    await expect(page.locator('[data-row="t-gdb"]')).toBeVisible();
    await expect(page.locator("#res [role=status]")).toHaveText("0 challenges");
    await box.fill("solved gdb: watch");
    await expect(page.locator('[data-row="t-gdb"]')).toBeVisible();
    await clear(page, "t-gdb");
});

test("the hex editor calls its output old only while the bytes differ, and nothing moves", async ({ page }) => {
    for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await page.goto("/security/c/t-hex");
        await page.getByRole("button", { name: "Run lock" }).click();
        const out = page.locator(".hx-out");
        await expect(out).toContainText("Ran with the bytes above.");
        const tall = () => page.locator(".hx-run").evaluate((e) => (e as HTMLElement).offsetHeight);
        const before = await tall();
        await page.locator('[data-h="46"]').click();
        await page.keyboard.type("41");
        await expect(out).toContainText("You changed bytes since. Run it again.");
        expect(await tall()).toBe(before);
        await page.locator(".hx-dec").getByRole("button", { name: "Reset" }).click();
        await expect(out).toContainText("Ran with the bytes above.");
        await expect(out).not.toHaveClass(/old/);
    }
});

test("while the code does not compile, each build keeps its place and shows what last compiled", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => {
        const bad = (r.request().postDataJSON() as { source: string }).source.includes("oops");
        return r.fulfill({ json: { ok: !bad, lines: bad ? [] : ["fine:", "        ret"], from: bad ? [] : [0, 1], messages: bad ? "<source>:1:1: error: unknown type name 'oops'" : "" } });
    });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    const code = bench.locator("textarea");
    await code.fill("int a;");
    await code.press("ControlOrMeta+Enter");
    await expect(bench.getByText(/Compiled live with/)).toHaveCount(2);
    const tall = () => bench.locator("#p0").evaluate((e) => (e.querySelector(".cout") as HTMLElement).offsetHeight);
    const before = await tall();
    await code.fill("oops a;");
    await code.press("ControlOrMeta+Enter");
    await expect(bench.getByText("Last that compiled")).toHaveCount(2);
    await expect(bench.locator("#p0 .cout")).toContainText("fine:");
    expect(Math.abs((await tall()) - before)).toBeLessThanOrEqual(2);
});

test("matching says how many lines are done, and marks them", async ({ page }) => {
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const asm = bench.locator("#p0 .cl[data-c]");
    await expect(asm.first()).toBeVisible();
    const lines = await asm.evaluateAll((l) => [...new Set(l.map((e) => (e as HTMLElement).dataset.c!))].filter((c) => c !== "0"));
    for (const [i, line] of lines.slice(0, 2).entries()) {
        await bench.locator(`.csrc [data-c="${line}"]`).first().click();
        await bench.locator(`#p0 .cl[data-c="${line}"]`).first().click();
        await expect(bench.locator(".hx-cd")).toContainText(`${i + 1} of ${lines.length}`);
        await expect(bench.locator(".csrc .cl.got")).toHaveCount(i + 1);
    }
});

test("a page says what it is before its challenges are there", async ({ page }) => {
    await page.route("**/api/security", () => undefined); // never answered
    for (const [at, name] of [["path", "The path"], ["skills", "Skills"], ["tracks", "Tracks"], ["challenges", "Challenges"], ["lessons", "Lessons"]] as const) {
        await page.goto(`/security/${at}`);
        await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
        await expect(page.locator(".hx-sk").first()).toBeVisible();
        await noSideways(page);
    }
});

test("the search bar's preview of a skill says what it teaches, how far you are and how to open it", async ({ page }) => {
    await page.goto("/security");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    const preview = page.locator(".pk-prev");
    for (const [q, text] of [["heap basics", /Learn to .*Must-learns.*Solved.*Next/s], ["63", /The first digit is the topic, Exploitation.*Solved.*Next/s], ["crypto track", /CryptoHack.*Solved.*Next/s]] as const) {
        await page.keyboard.press("ControlOrMeta+k");
        await page.locator(".pk-in input").fill(q);
        await expect(preview).toContainText(text);
        await expect(preview.getByRole("button", { name: "Open in a new tab" })).toBeVisible();
        await page.keyboard.press("Escape");
        await expect(page.locator(".pk-in")).toHaveCount(0);
    }
});

test("a note of a challenge is a line of text, not squeezed by another rule", async ({ page }) => {
    test.setTimeout(90_000);
    for (const id of ["bandit", "lk01", "cc-sekai-e", "xdownunderctf-2024-co2"]) {
        for (const width of [390, 1440]) {
            await page.setViewportSize({ width, height: 900 });
            await page.goto(`/security/c/${id}`);
            const note = page.locator("p.hx-gp").first();
            await expect(note).toBeVisible();
            const [display, tall] = await note.evaluate((e) => [getComputedStyle(e).display, (e as HTMLElement).offsetHeight] as const);
            expect(display, id).toBe("block");
            expect(tall, id).toBeLessThan(120);
        }
    }
});

test("typing, or a failed compile, keeps the last listing in sight", async ({ page }) => {
    let down = false;
    await page.route("**/api/security/compile", (r) => (down ? r.abort() : r.fulfill({ json: { ok: true, lines: ["fine:", "        ret"], from: [0, 1], messages: "" } })));
    await page.goto("/security/lessons/defences");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    const code = bench.locator("textarea");
    await code.fill("int a;");
    await code.press("ControlOrMeta+Enter");
    await expect(bench.getByText(/Compiled live with/)).toHaveCount(2);
    await expect(bench.getByText("Last that compiled")).toHaveCount(0);
    await code.press("End");
    await page.keyboard.type(" ");
    for (const pane of ["#p0", "#p1"]) {
        await expect(bench.locator(`${pane} .hx-lines.old`)).toContainText("fine:");
        await expect(bench.locator(pane).getByText("Last that compiled")).toBeVisible();
        await expect(bench.locator(pane)).toContainText("1 instruction, from the last code that compiled.");
    }
    down = true;
    await code.press("ControlOrMeta+Enter");
    await expect(bench.getByRole("alert").first()).toBeVisible();
    await expect(bench.locator("#p0 .hx-lines.old")).toContainText("fine:");
});

test("the bench keeps the name it has in the lesson, and the sentence under it says what it compares", async ({ page }) => {
    await page.goto("/security/lessons/defences");
    const name = page.locator(".hx-bench.cmp h2");
    const says = page.locator(".hx-bench.cmp .cld");
    const pick = (pair: string) => page.locator(".hx-bench.cmp").getByRole("button", { name: pair }).click();
    await expect(name).toHaveText("See the canary appear");
    await pick("All three processors");
    await expect(says).toContainText("The same C through three builds.");
    await expect(name).toHaveText("See the canary appear");
    await pick("GCC and Clang");
    await expect(says).toContainText("The same C through two builds.");
    await pick("Canary off and on");
    await expect(name).toHaveText("See the canary appear");
});

test("a bench takes about the same room before and after it has loaded", async ({ page }) => {
    for (const [width, at] of [[1440, "lessons/defences"], [1440, "c/hello"], [390, "c/hello"]] as const) {
        await page.setViewportSize({ width, height: 900 });
        let go = () => {};
        const held = new Promise<void>((r) => (go = r));
        await page.route("**/api/security/bench", async (r) => (await held, r.continue()));
        await page.goto(`/security/${at}`);
        const tall = () => page.locator(".hx-bench.cmp").evaluate((e) => (e as HTMLElement).offsetHeight);
        await expect(page.locator(".hx-bg")).toBeVisible();
        const before = await tall();
        go();
        await expect(page.locator(".hx-bg")).toHaveCount(0);
        await expect(page.locator("#p0 .cl").first()).toBeVisible();
        expect(Math.abs((await tall()) - before), `${at} at ${width}`).toBeLessThan(120);
        await page.unroute("**/api/security/bench");
    }
});

test("the real password opens the lock in green and offers to mark it solved; moving the target does not", async ({ page }) => {
    await clear(page, "t-hex");
    await page.goto("/security/c/t-hex");
    const solved = page.getByRole("button", { name: "Mark solved" });
    const said = page.locator(".hx-out b").first();
    await expect(solved).toHaveClass(/hx-quiet/);
    await page.locator('[data-h="46"]').click();
    for (const k of "4f70656e6564") await page.keyboard.press(k);
    await page.getByLabel("Password to try").fill("wrong");
    await page.getByRole("button", { name: "Run lock" }).click();
    await expect(said).toHaveText("Opened");
    await expect(said).not.toHaveClass(/g/);
    await expect(solved).toHaveClass(/hx-quiet/);
    await page.getByLabel("Password to try").fill("rev3rse!");
    await page.getByRole("button", { name: "Run lock" }).click();
    await expect(said).toHaveClass(/g/);
    await expect(solved).not.toHaveClass(/hx-quiet/);
    expect((await stateOf(page, "t-hex")).solved_at).toBeNull();
});

test("on a phone what the lock printed comes up over the dock", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/t-hex");
    const word = page.getByLabel("Password to try");
    await word.evaluate((e) => scrollTo({ top: e.getBoundingClientRect().bottom + scrollY - innerHeight + 110, behavior: "instant" }));
    await word.fill("abc");
    await page.getByRole("button", { name: "Run lock" }).click();
    const room = () => page.locator(".hx-out").evaluate((e) => innerHeight - parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dock-h")) - e.getBoundingClientRect().bottom);
    await expect.poll(room).toBeGreaterThanOrEqual(0);
});

test("not yet puts the steps to redo first in their level, and leads back to the check", async ({ page }) => {
    const g = guideOf(await guide(page));
    for (const c of g.path.checks.filter((x) => x.steps.length)) {
        await page.goto("/security/path");
        const gate = page.locator(`.hx-gate[data-from="${c.before}"]`);
        await gate.getByRole("button", { name: /^Not yet/ }).click();
        const box = page.locator(`#level-${c.back} .hx-redo`);
        await expect(box.locator("[data-row]")).toHaveCount(c.steps.length);
        await expect(box.getByRole("heading")).toContainText(`Redo these ${c.steps.length} before`);
        await expect(box.getByRole("heading")).toBeInViewport();
        await box.getByRole("button", { name: "Back to the check" }).click();
        await expect(gate.getByRole("button", { name: "I can do this" })).toBeFocused();
        await expect(gate).toBeInViewport();
    }
    // still there after a look at one of them
    const row = page.locator(".hx-redo [data-row] a").first();
    await row.click();
    await expect(page.getByRole("heading", { level: 1 })).not.toHaveText("The path");
    await page.goBack();
    await expect(row).toBeVisible();
    // and gone once another level is asked for
    await page.getByRole("button", { name: /^Level 1,/ }).click();
    await expect(page.locator(".hx-redo")).toHaveCount(0);
});

test("in the editor the matching waits, and says what ends the wait", async ({ page }) => {
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await expect(bench.locator("#p0").getByLabel("covered").first()).toBeVisible();
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await expect(bench.locator(".hx-cd")).toHaveText("Done editing, match its lines");
    await expect(bench.getByLabel("covered")).toHaveCount(0);
    await bench.locator("#p0 .cl").nth(5).click({ force: true });
    await expect(bench.locator(".hx-cd")).toHaveText("Done editing, match its lines");
    await bench.getByRole("button", { name: "Done editing, match its lines" }).click();
    await expect(bench.locator(".hx-cd")).toHaveText(/^\d+ lines to match\.$/);
    await expect(bench.locator(".csrc .hx-lines")).toBeFocused();
    await expect(bench.locator("#p0").getByLabel("covered").first()).toBeVisible();
});

test("the mark of a matched line stands clear of its number", async ({ page }) => {
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.locator('.csrc [data-c="12"]').click();
    await bench.getByRole("button", { name: "Show this line" }).click();
    const gap = await bench.locator(".csrc .cl.given i").first().evaluate((e) => {
        const text = document.createRange();
        text.selectNodeContents(e);
        const mark = getComputedStyle(e, "::before");
        return text.getBoundingClientRect().left - (e.getBoundingClientRect().left + e.clientLeft + parseFloat(mark.left) + parseFloat(mark.width));
    });
    expect(gap).toBeGreaterThanOrEqual(6);
});

test("who could not be reached is named right", async ({ page }) => {
    let answer: "none" | "theirs" = "none";
    await page.route("**/api/security/compile", (r) => (answer === "none" ? r.abort() : r.fulfill({ status: 502, json: { error: "explorer", message: "Compiler Explorer did not answer." } })));
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.locator("textarea").fill("int a;");
    await bench.locator("textarea").press("ControlOrMeta+Enter");
    await expect(bench.getByRole("alert")).toHaveText("Anneal could not be reached. Your code is kept. Try again in a moment.");
    answer = "theirs";
    await bench.locator("textarea").press("ControlOrMeta+Enter");
    await expect(bench.getByRole("alert")).toHaveText("Compiler Explorer did not answer.");
});

test("on a phone the switch between the builds stays in sight, and the other build opens at the same line", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const bench = page.locator(".hx-bench.cmp");
    const turn = bench.getByRole("group", { name: "Build to show" });
    const under = () => turn.evaluate((e) => e.getBoundingClientRect().top - parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--hdr-h")));
    for (const at of ["lessons/asm", "c/threechips", "c/hello"]) {
        await page.goto(`/security/${at}`);
        await bench.locator("#p0 .cl").last().evaluate((e) => scrollTo({ top: e.getBoundingClientRect().bottom + scrollY - 700, behavior: "instant" }));
        await expect(turn).toBeInViewport();
        await expect.poll(under).toBeGreaterThanOrEqual(0);
        await expect.poll(under).toBeLessThan(20);
    }
    await bench.locator('.csrc [data-c="13"]').click();
    await bench.getByRole("button", { name: "Show this line" }).click();
    await expect(bench.locator('#p0 [data-c="13"]').first()).toBeInViewport();
    await turn.getByRole("button", { name: "-O2" }).click();
    const row = bench.locator('#p1 [data-c="13"]').first();
    await expect.poll(async () => (await row.boundingBox())!.y - (await turn.boundingBox())!.y).toBeGreaterThan(40);
    await expect(row).toBeInViewport();
});

test("Pick one for me gives every challenge once before one comes again", async ({ page }) => {
    await page.goto("/security/challenges?topic=7&diff=4&priority=must");
    await expect(page.locator("[data-row]").first()).toBeVisible();
    const seen: string[] = [];
    for (let i = 0; i < 9; i++) {
        await page.getByRole("button", { name: "Pick one for me" }).click();
        await expect(page).toHaveURL(/\/security\/c\//);
        seen.push(new URL(page.url()).pathname);
        await page.goBack();
        await expect(page.getByRole("button", { name: "Pick one for me" })).toBeVisible();
    }
    const all = new Set(seen).size;
    expect(all).toBeGreaterThan(2);
    expect(new Set(seen.slice(0, all)).size).toBe(all);
    for (const [i, s] of seen.entries()) expect(s).not.toBe(seen[i - 1]);
});

test("the map has no holes while what is solved lights up", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.request.put("/api/security/steps/t-hex", { data: { solved: true } });
    await page.addInitScript(() => {
        const run = Element.prototype.animate;
        const log = ((window as unknown as { log: string[] }).log = []) as string[];
        Element.prototype.animate = function (this: Element, frames, options) {
            if (this.matches(".hx-b.done")) log.push(JSON.stringify(frames));
            return run.call(this, frames, options);
        };
    });
    await page.goto("/security");
    await expect(page.locator('[data-b="t-hex"]')).toHaveClass(/done/);
    const log = await page.evaluate(() => (window as unknown as { log: string[] }).log);
    expect(log.length).toBeGreaterThan(0);
    for (const frames of log) expect(frames).not.toContain("opacity");
    await clear(page, "t-hex");
});

test("your own long code keeps the two builds under it, and a line that outgrows its column sends them there", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/lessons/defences");
    const bench = page.locator(".hx-bench.cmp");
    const code = bench.locator("textarea");
    await expect(bench).toHaveAttribute("data-beside", "");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await expect(bench).toHaveAttribute("data-beside", "");
    await code.press("ControlOrMeta+End");
    await page.keyboard.type(`// ${"long ".repeat(30)}`);
    await expect(bench).not.toHaveAttribute("data-beside", "");
    await expect(code).toBeFocused();
    expect(await code.evaluate((e: HTMLTextAreaElement) => e.selectionStart === e.value.length)).toBe(true);
    // it does not jump back and forth while typing goes on
    for (let i = 0; i < 150; i++) await page.keyboard.press("Backspace");
    await expect(bench).not.toHaveAttribute("data-beside", "");
    await page.keyboard.type("long ".repeat(30));
    await bench.getByRole("button", { name: "Done", exact: true }).click();
    await expect(bench).not.toHaveAttribute("data-beside", "");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await expect(code).toBeFocused();
    await expect(bench).not.toHaveAttribute("data-beside", "");
});

test("a jump to a part of the page takes the keyboard along", async ({ page }) => {
    await page.goto("/security/lessons/defences");
    const second = page.locator(".hx-info .hx-toc button").nth(1);
    await second.press("Enter");
    await expect(page.locator("h2:focus")).toHaveText((await second.textContent())!);
    await page.goto("/security/tracks/games");
    await page.getByRole("navigation", { name: "Jump to a stage" }).getByRole("button").nth(2).press("Enter");
    await expect(page.locator("#stage-2 h2, h2#stage-2")).toBeFocused();
    await expect(page.locator("h2:focus")).toBeInViewport();
});

test("Enter in the flags compiles with them at once", async ({ page }) => {
    const sent: string[] = [];
    await page.route("**/api/security/compile", (r) => {
        sent.push(JSON.stringify(r.request().postDataJSON()));
        return r.fulfill({ json: { ok: true, lines: ["fine:", "        ret"], from: [0, 1], messages: "" } });
    });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const flags = bench.locator("#p0").getByLabel(/^More flags/);
    if (!(await flags.isVisible())) await bench.locator("#p0 [aria-controls=cf0]").click();
    await flags.fill("-fno-inline");
    await flags.press("Enter");
    await expect(bench.locator("#p0")).toContainText("fine:");
    expect(sent.filter((s) => s.includes("-fno-inline"))).toHaveLength(1);
    await flags.press("Enter");
    await page.waitForTimeout(300);
    expect(sent.filter((s) => s.includes("-fno-inline"))).toHaveLength(1);
});

test("what is not a byte stays out of the hex editor, and it says why", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    await page.locator('[data-h="46"]').click();
    const letter = page.locator(".hx-dec").getByLabel("Letter");
    const before = await letter.inputValue();
    const tall = () => page.locator(".hx-dec").evaluate((e) => (e as HTMLElement).offsetHeight);
    const height = await tall();
    await letter.fill("é");
    await expect(page.locator("#hxbad")).toContainText("é is more than one byte.");
    await expect(letter).toHaveValue(before);
    await expect(letter).toHaveAttribute("aria-invalid", "true");
    expect(await tall()).toBe(height);
    await letter.fill("A");
    await expect(page.locator("#hxbad")).toBeEmpty();
    await expect(page.locator('[data-h="46"]')).toHaveText("41");
    const byte = page.locator(".hx-dec").getByLabel("Hex");
    await byte.fill("zz");
    await expect(page.locator("#hxbad")).toContainText("0 to 9 and a to f");
    await expect(byte).not.toHaveValue(/z/);
});

test("the packed bytes are walked with the arrows, and a press between two rows means the closest", async ({ page }) => {
    await page.goto("/security");
    const strip = page.locator("canvas[data-strip]").nth(2);
    await strip.focus();
    await page.keyboard.press("ArrowRight");
    const title = page.locator(".hx-insp h2, .hx-insp h3").first();
    const one = await title.textContent();
    await expect(strip).toHaveAttribute("aria-valuetext", new RegExp(`^${one!.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`));
    await page.keyboard.press("ArrowRight");
    await expect(title).not.toHaveText(one!);
    await page.keyboard.press("ArrowDown");
    await expect(strip).toBeFocused();
    await page.keyboard.press("Home");
    await expect(title).toHaveText(one!);
    // every height of the strip is a byte, the gaps between its rows too
    const r = (await strip.boundingBox())!;
    for (let y = 1; y < r.height - 1; y += 3) {
        await strip.click({ position: { x: 21 + (y % 2), y } });
        await expect(strip).not.toHaveAttribute("aria-valuetext", "none chosen");
    }
});

test("the matching shows which covered line the keyboard is on", async ({ page }) => {
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await expect(bench.locator("#p0 .cl").first()).toBeVisible();
    await bench.locator('.csrc [data-c="1"], .csrc .cl.u').first().click();
    await bench.locator("#p0 .hx-lines").focus();
    await page.keyboard.press("Home");
    const cur = bench.locator("#p0 .cl.cur");
    await expect(cur).toHaveCount(1);
    expect(await cur.evaluate((e) => getComputedStyle(e).boxShadow)).toContain("inset");
    expect(await cur.evaluate((e) => getComputedStyle(e).backgroundColor)).not.toBe("rgba(0, 0, 0, 0)");
});

test("in high contrast what is not solved has no tick", async ({ page }) => {
    await clear(page, "t-gdb");
    await page.emulateMedia({ forcedColors: "active" });
    await page.goto("/security/challenges?q=gdb: watch");
    const tick = page.locator('[data-row="t-gdb"] .hx-ck');
    await expect(tick.locator("svg")).toBeHidden();
    await tick.click();
    await expect(tick.locator("svg")).toBeVisible();
    await clear(page, "t-gdb");
});

test("a message with something to press stays while the pointer is on it", async ({ page }) => {
    await clear(page, "t-gdb");
    await page.clock.install();
    await page.goto("/security/challenges?q=gdb: watch");
    await page.locator('[data-row="t-gdb"] button').first().click();
    const toast = told(page, "Solved", "GDB: watch it run");
    await toast.hover();
    await page.clock.runFor(20_000);
    await expect(toast).toBeVisible();
    await page.mouse.move(5, 500);
    await page.clock.runFor(10_000);
    await expect(toast).toHaveCount(0);
    await clear(page, "t-gdb");
});

test("topic, difficulty and #63 can be typed like a level", async ({ page }) => {
    await page.goto("/security/challenges?q=topic 6");
    const first = page.locator("#res .hx-st").first();
    await expect(first).toBeVisible();
    const byTopic = await page.locator("#res [data-row]").first().getAttribute("data-row");
    await page.goto("/security/challenges?q=6");
    await expect(page.locator("#res [data-row]").first()).toHaveAttribute("data-row", byTopic!);
    await page.goto("/security/challenges?q=%2363");
    await expect(page.locator("#res [data-row]").first()).toBeVisible();
    const byCode = await page.locator("#res [data-row]").first().getAttribute("data-row");
    await page.goto("/security/challenges?q=63");
    await expect(page.locator("#res [data-row]").first()).toHaveAttribute("data-row", byCode!);
    await page.goto("/security/challenges?q=difficulty 5 xor");
    await expect(page.locator("#res [data-row]").first()).toBeVisible();
});

test("a lesson that was read leads to the first challenge that uses it", async ({ page }) => {
    await page.goto("/security/lessons/defences");
    const mark = page.getByRole("button", { name: "Mark as read" });
    if (await page.getByRole("button", { name: "Mark unread" }).isVisible()) await page.getByRole("button", { name: "Mark unread" }).click();
    await expect(page.getByRole("link", { name: /^Try it: / })).toHaveCount(0);
    await mark.click();
    const go = page.getByRole("link", { name: /^Try it: / });
    const name = (await go.textContent())!.replace("Try it: ", "");
    await page.getByRole("button", { name: "Mark unread" }).focus();
    await go.click();
    await expect(page.getByRole("heading", { level: 1 })).toContainText(name);
    await page.goBack();
    await page.getByRole("button", { name: "Mark unread" }).click();
});

test("a part of a lesson is found from anywhere and opened at its heading", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator(".hx-insp")).toBeVisible();
    await page.keyboard.press("Control+k");
    await page.keyboard.type("canary in assembly");
    const hit = page.getByRole("option", { name: /A canary in assembly/ });
    await expect(hit).toContainText("The defences built into every program");
    await hit.click();
    await expect(page.locator("h2:focus")).toHaveText("A canary in assembly");
    await page.waitForTimeout(900);
    await expect(page.locator("h2:focus")).toBeInViewport();
    await expect(page).toHaveURL(/\/security\/lessons\/defences$/);
});

test("Pick one for me keeps the results, and another comes from the same ones", async ({ page }) => {
    await page.goto("/security/challenges?q=rsa&diff=3");
    await page.getByRole("button", { name: "Pick one for me" }).click();
    const back = page.getByRole("link", { name: /^Back to \d+ results(: Medium, “rsa”)?$/ });
    await expect(back).toBeVisible();
    const ids = new Set([page.url()]);
    for (let i = 0; i < 2; i++) {
        const was = page.url();
        await page.getByRole("button", { name: "Pick another" }).click();
        await expect(page).not.toHaveURL(was);
        ids.add(page.url());
    }
    expect(ids.size, "none comes twice").toBe(3);
    await page.reload();
    await expect(page.getByRole("button", { name: "Pick another" })).toBeVisible();
    await back.click();
    await expect(page).toHaveURL(/challenges\?.*q=rsa/);
    await expect(page).toHaveURL(/diff=3/);
    // one that was opened by hand was not picked
    await page.locator("#res .hx-st a").first().click();
    await expect(back).toBeVisible();
    await expect(page.getByRole("button", { name: "Pick another" })).toHaveCount(0);
});

test("your notes are found by search and by the filter, and marked on their row", async ({ page }) => {
    await clear(page, "t-hex");
    await page.goto("/security/c/t-hex");
    await page.getByLabel("Your notes").fill("first thing to try\nthe zorkmid at 0x1139 decides");
    await expect(page.getByRole("status").filter({ hasText: "Saved" })).toBeVisible();
    await page.getByRole("link", { name: "Challenges", exact: true }).first().click();
    await page.getByLabel("Search challenges").fill("zorkmid");
    const row = page.locator('[data-row="t-hex"]');
    await expect(page.locator("#res .hx-st")).toHaveCount(1);
    await expect(row).toContainText("Your note: the zorkmid at 0x1139 decides");
    await expect(row.locator("mark")).toHaveText("zorkmid");
    await page.getByLabel("Search challenges").fill("");
    await page.getByRole("combobox", { name: "Progress" }).selectOption("note");
    await expect(page).toHaveURL(/state=note/);
    await expect(row).toContainText("Your note: first thing to try");
    await clear(page, "t-hex");
    await page.goto("/security/challenges?state=note");
    await expect(row).toHaveCount(0);
});

test("a level opened at the bottom of a phone shows its first rows, one in view stays put", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/security/path");
    const head = page.locator("#level-4>button");
    await head.evaluate((e) => scrollTo(0, e.getBoundingClientRect().top + scrollY - 620));
    await head.click();
    for (const i of [0, 1]) await expect(page.locator("#level-4 .hx-st").nth(i)).toBeInViewport({ ratio: 1 });
    await expect(head).toBeInViewport({ ratio: 1 });
    await head.click();
    await page.setViewportSize({ width: 1280, height: 1000 });
    await head.evaluate((e) => scrollTo(0, e.getBoundingClientRect().top + scrollY - 300));
    const y = await page.evaluate(() => scrollY);
    await head.click();
    await expect(page.locator("#level-4 .hx-st").first()).toBeVisible();
    expect(await page.evaluate(() => scrollY)).toBe(y);
});

test("a short bar in the balance of topics leads to what is left there", async ({ page }) => {
    await page.goto("/security/path");
    await page.getByRole("link", { name: /^Crypto: 0 of \d+ solved\. Show the rest\.$/ }).click();
    await expect(page).toHaveURL(/topic=5/);
    for (const name of ["Remove Crypto", "Remove Not solved"]) await expect(page.getByRole("button", { name })).toBeVisible();
});

test("on a phone Run brings up what it moves", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/security/lessons/keygen");
    const bench = page.locator(".hx-bench.cpu");
    await bench.evaluate((e) => scrollTo(0, e.getBoundingClientRect().top + scrollY - 420));
    await expect(bench.locator(".regs")).not.toBeInViewport({ ratio: 1 });
    await bench.getByRole("button", { name: "Step forward" }).click();
    for (const part of ["#ba", ".regs", "#bp"]) await expect(bench.locator(part)).toBeInViewport({ ratio: 1 });
    const y = await page.evaluate(() => scrollY);
    await bench.getByRole("button", { name: "Step forward" }).click();
    expect(await page.evaluate(() => scrollY)).toBe(y);
});

test("on a phone the line to match is shown whole, in a bar that keeps its height", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const asm = bench.locator("#p0 .cl[data-c]");
    await expect(asm.first()).toBeVisible();
    const lines = await asm.evaluateAll((l) => [...new Set(l.map((e) => (e as HTMLElement).dataset.c!))].filter((c) => c !== "0"));
    const tall = new Set<number>();
    for (const line of lines.slice(0, 4)) {
        await bench.locator(`.csrc [data-c="${line}"]`).first().click();
        const code = bench.locator(".hx-cd .ask code");
        await expect(code).toBeVisible();
        expect(await code.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(1);
        tall.add(Math.round((await bench.locator(".hx-cd").boundingBox())!.height));
        await bench.locator(`#p0 .cl[data-c="${line}"]`).first().click();
        await expect(bench.locator(".hx-cd")).toContainText("Right.");
        tall.add(Math.round((await bench.locator(".hx-cd").boundingBox())!.height));
    }
    expect(tall.size).toBe(1);
    // the last of these has more instructions than the screen shows
    await bench.getByRole("button", { name: /^\d+ more below$/ }).click();
    await expect(bench.locator(`#p0 .cl[data-c="${lines[3]}"]`).last()).toBeInViewport();
});

test("a server's error is not blamed on the connection, and the page keeps its title", async ({ page }) => {
    await page.route("**/api/security", (r) => r.fulfill({ status: 500, contentType: "application/json", body: '{"error":"internal","message":"no"}' }));
    await page.goto("/security/tracks");
    await expect(page.getByRole("alert")).toContainText("Anneal had a problem", { timeout: 20_000 });
    await expect(page.getByRole("heading", { level: 1, name: "Tracks" })).toBeVisible();
    await expect(page.getByText("keeps trying")).toHaveCount(0);
    await page.unroute("**/api/security");
    await page.getByRole("button", { name: "Try again" }).click();
    await expect(page.locator(".hx-trk").first()).toBeVisible();
});

test("an unknown address in the section stays in the section", async ({ page }) => {
    await page.goto("/security/skils");
    await expect(page.getByRole("heading", { name: "Nothing lives at this address." })).toBeVisible();
    await expect(page.locator("header").getByRole("link", { name: "Lessons" })).toBeVisible();
    await page.getByRole("link", { name: "Open the Security map" }).click();
    await expect(page).toHaveURL(/\/security$/);
});

test("what solves a challenge for you waits with the write-ups", async ({ page }) => {
    const links = page.locator(".hx-links");
    const box = page.locator(".hx-wri");
    // the official solutions stood beside the download
    await page.goto("/security/c/fl-2016-challenges-1-to-5");
    await expect(links.getByRole("link")).toHaveCount(1);
    await expect(links).not.toContainText(/solution/i);
    await box.locator("summary").click();
    await expect(box.getByRole("link")).toHaveCount(1);
    // only a walkthrough is known
    await page.goto("/security/c/lo-pwn-adventure-3-pirate-s-treasure-keygen-series");
    await expect(page.getByText("The only source we know is a walkthrough")).toBeVisible();
    await expect(links).toHaveCount(0);
    await expect(box.getByRole("link").first()).toBeHidden();
    await box.locator("summary").click();
    await expect(box.getByRole("link")).toHaveText([/part 1/, /part 2/, /part 3/, /part 4/, /part 5/]);
    // the page with the file has its solution too, and the challenge's own folder is no write-up
    await page.goto("/security/c/rustyrev");
    await expect(page.getByText("That page shows the solution too.")).toBeVisible();
    await page.goto("/security/c/xb01lers-ctf-2024-ghost-note");
    await expect(links.getByRole("link", { name: "Open the challenge folder" })).toBeVisible();
});

test("ticking the first exercise of a skill moves no row", async ({ page }) => {
    const rows = page.locator(".hx-exh ~ .hx-steps > li");
    await page.goto("/security/skills/vm-simple");
    const id = (await rows.first().locator("a").first().getAttribute("href"))!.split("/").pop()!;
    await clear(page, id);
    await page.reload();
    const tick = rows.first().getByRole("button", { name: /solved|done/i }).first();
    await tick.scrollIntoViewIfNeeded();
    const y = (await rows.nth(1).boundingBox())!.y;
    await tick.click();
    await expect(page.locator(".k-tt")).toBeVisible();
    expect((await rows.nth(1).boundingBox())!.y).toBe(y);
    // on the next visit the card says where to go on
    await page.reload();
    await expect(page.locator(".hx-pick")).toContainText("Carry on with");
    await clear(page, id);
});

test("learning a skill is said, with what it opens", async ({ page }) => {
    const o = await guide(page);
    const k = o.skills.find((x) => x.id === "pwn-fmt")!;
    const musts = (id: string) => o.skills.find((x) => x.id === id)!.steps.filter((s) => o.groups.some((g) => g.steps.some((x) => x.id === s && x.priority === "must")));
    // all that the stack skill leads to, but for its last must-learn
    const last = musts("pwn-stack").at(-1)!;
    // and one thing more on its level, which would be the bigger news
    const level = o.groups.find((g) => g.kind === "level" && (g.path.includes(last) || g.steps.some((s) => s.id === last)))!;
    const needed = new Set([...k.needs, "pwn-stack"].flatMap(musts));
    const other = o.skills.flatMap((x) => musts(x.id)).find((s) => !needed.has(s) && (level.path.includes(s) || level.steps.some((x) => x.id === s)))!;
    const solved = Object.fromEntries(o.skills.flatMap((x) => (x.id === "pwn-fmt" || x.id === "pwn-rop" ? [] : musts(x.id))).filter((s) => s !== last && s !== other).map((s) => [s, "2027-01-01T00:00:00Z"]));
    await clear(page, last);
    await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved } } }));
    await page.route("**/api/security/progress", (r) => r.fulfill({ json: { ...o.progress, solved } }));
    await page.goto(`/security/c/${last}`);
    await expect(page.locator(".hx-sks1")).not.toContainText("Learned");
    await page.getByRole("button", { name: "Mark solved" }).click();
    const said = page.locator(".k-tt");
    await expect(said.locator("b")).toHaveText(/learned$/);
    await expect(said).toContainText("Opens the way to");
    await expect(page.locator(".hx-sks1")).toContainText("Learned");
    await said.getByRole("link", { name: k.name }).click();
    await expect(page).toHaveURL(/\/skills\/pwn-fmt$/);
    await expect(said).toHaveCount(0);
    await clear(page, last);
});

test("what was matched belongs to its code, and is there again on coming back to it", async ({ page }) => {
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const source = bench.locator(".csrc");
    const got = source.locator(".cl.got");
    const code = bench.locator(".hx-cmpt select");
    for (const line of [8, 9]) {
        await source.locator(`[data-c="${line}"]`).first().click();
        await bench.locator(`#p0 .cl[data-c="${line}"]`).first().click();
    }
    await expect(got).toHaveCount(2);
    const now = await code.inputValue();
    await code.selectOption({ index: 3 });
    await expect(got).toHaveCount(0);
    await code.selectOption(now);
    await expect(got).toHaveCount(2);
    // another version has its own, and the covers come back where they were
    await source.getByRole("button", { name: "Edit" }).click();
    await source.locator("textarea").press("Control+Home");
    await page.keyboard.type("// mine\n");
    await source.getByRole("button", { name: "Done" }).click();
    await expect(got).toHaveCount(0);
    await source.getByRole("button", { name: "See the original" }).click();
    await expect(got).toHaveCount(2);
    await source.getByRole("button", { name: "Show all" }).click();
    await source.getByRole("button", { name: "Cover again" }).click();
    await expect(got).toHaveCount(2);
    await page.reload();
    await expect(got).toHaveCount(2);
    // the way it was kept before
    await page.evaluate(() => {
        const key = Object.keys(localStorage).find((k) => k.startsWith("anneal.security.bench.") && localStorage[k].includes('"matches":{"'))!;
        const { matches: _, ...old } = JSON.parse(localStorage[key]);
        localStorage[key] = JSON.stringify({ ...old, seen: [8], shown: [] });
    });
    await page.reload();
    await expect(got).toHaveCount(1);
});

test("a track's name is said once, and a missing page is titled as one", async ({ page }) => {
    await page.goto("/security/path?level=2");
    await expect(page.getByText("see the crypto track)")).toBeVisible();
    await page.goto("/security/lessons/ciphers");
    await expect(page.locator("main.hx")).toContainText("The crypto track pairs");
    await expect(page.locator("main.hx")).not.toContainText(/track track|the the/i);
    for (const [at, name] of [["c", "challenge"], ["skills", "skill"], ["tracks", "track"], ["lessons", "lesson"]]) {
        await page.goto(`/security/${at}/nope`);
        await expect(page).toHaveTitle(`No such ${name} · anneal`);
    }
});

/** Where the chosen line of C and the first build stand, and how many instructions of it can be seen. */
const benchNow = (page: Page) => page.evaluate(() => {
    const px = (n: string) => parseFloat(getComputedStyle(document.documentElement).getPropertyValue(n)) || 0;
    const list = document.querySelector("#p0 .hx-lines")!;
    const r = list.getBoundingClientRect();
    return {
        line: document.querySelector(".csrc .cl[aria-selected=true]")!.getBoundingClientRect().top - px("--hdr-h"),
        rows: (Math.min(innerHeight - px("--dock-h"), r.bottom) - r.top) / parseFloat(getComputedStyle(list).lineHeight),
    };
});

test("choosing a line to match brings the instructions up, and keeps the line in sight", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const asm = bench.locator("#p0 .cl[data-c]");
    await expect(asm.first()).toBeVisible();
    const lines = await asm.evaluateAll((l) => [...new Set(l.map((e) => (e as HTMLElement).dataset.c!))].filter((c) => c !== "0"));
    // the code is in the window, the builds are not
    await bench.locator(".csrc").evaluate((e) => scrollBy({ top: e.getBoundingClientRect().top - innerHeight + 420, behavior: "instant" }));
    const ready = async () => {
        await expect.poll(async () => (await benchNow(page)).rows).toBeGreaterThanOrEqual(10);
        expect((await benchNow(page)).line).toBeGreaterThanOrEqual(0);
    };
    await bench.locator(`.csrc [data-c="${lines[0]}"]`).click();
    await ready();
    await bench.locator(`#p0 .cl[data-c="${lines[0]}"]`).first().click();
    // from far down the page, the next line comes back with its instructions
    await bench.getByRole("button", { name: "Next line" }).focus();
    await bench.locator("#p0 .hx-lines").evaluate((e) => scrollBy({ top: e.getBoundingClientRect().top - 200, behavior: "instant" }));
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await benchNow(page)).line).toBeGreaterThanOrEqual(0);
    await ready();
});

test("on a phone the line to match says what to do with it", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const asm = bench.locator("#p0 .cl[data-c]");
    await expect(asm.first()).toBeVisible();
    const lines = await asm.evaluateAll((l) => [...new Set(l.map((e) => (e as HTMLElement).dataset.c!))].filter((c) => c !== "0"));
    await bench.locator(`.csrc [data-c="${lines[0]}"]`).first().click();
    const says = bench.locator(".hx-cd .cho");
    await expect(says).toHaveText("Press an instruction it became.");
    await expect(says).toBeInViewport();
    await bench.locator(`#p0 .cl[data-c="${lines[1]}"]`).first().click();
    await expect(says).toHaveText("Press another.");
});

test("search says how many challenges there are, and opens them all", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator(".hx-dump")).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("heap");
    const all = page.getByText(/^See all \d+ in Challenges$/);
    await expect(all).toBeVisible();
    const n = /\d+/.exec((await all.textContent())!)![0];
    await expect(page.locator(".hd-grp", { hasText: "SECURITY CHALLENGES" })).toContainText(`of ${n}`);
    await all.click();
    await expect(page).toHaveURL(/\/security\/challenges\?q=heap$/);
    await expect(page.getByText(`${n} challenges`, { exact: true })).toBeVisible();
});

test("the topics stay over a long list of skills and mark the one you are in", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/skills");
    const parts = page.locator(".hx-sks");
    await expect(parts.nth(3)).toBeAttached();
    const here = page.locator(".hx-tp[aria-current]");
    await expect(here).toHaveCount(0);
    await parts.nth(3).evaluate((e) => scrollBy({ top: e.getBoundingClientRect().top - 120, behavior: "instant" }));
    await expect(here).toHaveAttribute("aria-label", await page.locator(".hx-tp").nth(3).getAttribute("aria-label") ?? "");
    await expect(here).toBeInViewport();
    // the next topic is one press away, and its list is shown from the start
    await page.locator(".hx-tp").nth(6).click();
    await expect(parts).toHaveCount(1);
    await expect(parts.locator("h2")).toBeInViewport();
    await expect(parts.locator("li").first()).toBeInViewport();
});

test("the switch between digits and names stays under the finger, and the card leads to its byte", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 844 });
        await page.goto("/security");
        const byte = page.locator("[data-b]").nth(150);
        await byte.click();
        const id = (await byte.getAttribute("data-b"))!;
        await page.evaluate(() => scrollTo({ top: 0, behavior: "instant" }));
        for (const name of ["Names", "Digits"]) {
            const press = page.getByRole("button", { name, exact: true });
            await press.scrollIntoViewIfNeeded();
            const y = (await press.boundingBox())!.y;
            await press.click();
            await expect(press).toHaveAttribute("aria-pressed", "true");
            await page.waitForTimeout(100);
            expect(Math.abs((await press.boundingBox())!.y - y), `${name} at ${width}`).toBeLessThan(2);
        }
        if (width > 980) continue;
        await page.getByRole("button", { name: "Names", exact: true }).click();
        await page.locator(".hx-sheet").getByRole("button", { name: /back to its byte$/ }).click();
        await expect(page.locator(`[data-b="${id}"]`)).toBeInViewport();
        await page.getByRole("button", { name: "Digits", exact: true }).evaluate((e: HTMLElement) => e.click());
    }
});

test("the message that says solved leaves the way to the next one free", async ({ page }) => {
    await clear(page, "t-gdb");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/t-gdb");
    const mark = page.getByRole("button", { name: "Mark solved" }).last();
    await mark.evaluate((e) => scrollBy({ top: e.getBoundingClientRect().bottom - innerHeight + 150, behavior: "instant" }));
    await mark.click();
    const said = page.locator(".k-tt");
    await expect(said).toBeVisible();
    await expect.poll(async () => {
        const t = (await said.boundingBox())!;
        const b = (await page.locator("main [data-next]").last().boundingBox())!;
        return b.y > 56 && b.y + b.height <= t.y;
    }).toBe(true);
    await clear(page, "t-gdb");
});

test("after Compile the keyboard goes on at the answer, not in the code above it", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => r.fulfill({ json: { ok: true, lines: ["main:", "        mov     eax, 3", "        ret"], from: [0, 1, 1], messages: "" } }));
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.getByRole("textbox", { name: /^C source/ }).fill("int main(void) { return 3; }\n" + "\n".repeat(30));
    await bench.getByRole("button", { name: "Compile both" }).click();
    await expect(bench.getByText("Compiled", { exact: true })).toBeVisible();
    await expect(bench.getByRole("button", { name: /^Assembly/ }).filter({ visible: true })).toBeFocused();
    await expect(page.locator(":focus")).toBeInViewport();
});

test("only the open tab is called the current page", async ({ page }) => {
    for (const [path, tab] of [["/security/lessons/asm", "Lessons"], ["/security/skills/set-site", "Skills"], ["/security/c/hello", "Challenges"]] as const) {
        await page.goto(path);
        await expect(page.locator("main h1")).toBeVisible();
        await expect(page.locator(".hd-tabs [aria-current]")).toHaveText([tab]);
        await expect(page.locator("main [aria-current=page]")).toHaveCount(0);
    }
});

test("practice is only called more where something must be learnt first", async ({ page }) => {
    await page.goto("/security/skills/set-site?show=all");
    await expect(page.getByRole("group", { name: "Show" }).getByRole("button")).toHaveText([/^Practice\s*\d+$/, /^Everything/]);
});

test("the first press of Down chooses a line that became instructions", async ({ page }) => {
    await page.goto("/security/c/hello");
    const code = page.getByRole("listbox", { name: /^C source/ });
    await code.focus();
    await page.keyboard.press("ArrowDown");
    const first = await code.locator(".cl.u").first().getAttribute("id");
    await expect(code).toHaveAttribute("aria-activedescendant", first!);
    await page.keyboard.press("ArrowUp");
    await expect(code).not.toHaveAttribute("aria-activedescendant", first!);
});

test("solving on the map leaves the button where it was pressed", async ({ page }) => {
    for (const width of [1440, 1024]) {
        await page.setViewportSize({ width, height: 900 });
        await page.goto("/security");
        const card = page.locator(".hx-insp");
        const mark = card.getByRole("button", { name: "Mark solved" });
        const was = (await mark.boundingBox())!;
        const id = (await card.locator("h3 a").getAttribute("href"))!.split("/").at(-1)!;
        await mark.click();
        await expect(card.locator(".hx-where")).toContainText("Solved");
        const now = (await card.getByRole("button", { name: "Mark unsolved" }).boundingBox())!;
        expect(Math.abs(now.y - was.y)).toBeLessThan(1);
        await expect(page.locator(".k-tt")).toBeVisible();
        await clear(page, id);
    }
});

test("search fills up with challenges that are about the words", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator(".hx-dump")).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("canary");
    await expect(page.getByText(/^See all \d+ in Challenges$/)).toBeVisible();
    await expect(page.locator(".pk-opt small mark").first()).toHaveText(/canary/i);
    expect(await page.locator(".pk-opt", { has: page.locator("em", { hasText: /^challenge$/i }) }).count()).toBe(5);
});

test("compiling from the decompiled view shows what was compiled", async ({ page }) => {
    for (const size of [{ width: 390, height: 844 }, { width: 1440, height: 900 }]) {
        await page.setViewportSize(size);
        await page.goto("/security/lessons/asm");
        const bench = page.locator(".hx-bench.cmp");
        const first = bench.locator("#p0");
        await first.getByRole("button", { name: /^Decompiled/ }).click();
        await bench.getByRole("button", { name: "Edit", exact: true }).click();
        await bench.getByRole("textbox", { name: /^C source/ }).fill(`int main(void) { return ${size.width}; }`);
        await expect(first.locator(".cno .hx-btn")).toHaveText("Back to the assembly");
        await expect(first.getByRole("button", { name: "See the original" })).toBeVisible();
        await bench.getByRole("button", { name: "Compile both" }).click();
        await expect(first.getByRole("button", { name: /^Assembly/ })).toHaveAttribute("aria-pressed", "true");
        await expect(first.locator(".cout .cl").first()).toBeVisible();
    }
});

test("a build with extra flags says that they are why it has no decompiled view", async ({ page }) => {
    await page.goto("/security/lessons/asm");
    const first = page.locator(".hx-bench.cmp #p0");
    await first.getByRole("button", { name: /^Decompiled/ }).click();
    await first.locator(".cbt").click();
    const flags = first.getByRole("textbox", { name: /^More flags/ });
    await flags.fill("-Wall");
    await expect(first.locator(".cno")).toContainText("To see one decompiled, clear the extra flags.");
    await flags.press("Enter");
    await expect(first.getByRole("button", { name: /^Assembly/ })).toHaveAttribute("aria-pressed", "true");
    await expect(first.locator(".cft")).toContainText("Compiled live");
});

test("the pickers of a build open over the dock", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/lessons/asm");
    const open = page.locator("#p0 .cbt");
    await open.evaluate((e) => scrollBy({ top: e.getBoundingClientRect().bottom - (innerHeight - 80), behavior: "instant" }));
    await open.click();
    const clear = () => page.locator("#p0 .ccf").evaluate((e) => innerHeight - parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dock-h")) - e.getBoundingClientRect().bottom);
    await expect.poll(clear).toBeGreaterThanOrEqual(0);
    await expect(open).toBeInViewport();
});

test("a compiler that was only looked at leaves the system as it was", async ({ page }) => {
    await page.goto("/security/lessons/asm");
    const first = page.locator(".hx-bench.cmp #p0");
    await first.locator(".cbt").click();
    const [compiler, system] = [first.getByLabel("Compiler, left"), first.getByLabel("System, left")];
    await expect(system).toHaveValue("linux");
    await compiler.selectOption("msvc");
    await expect(system).toHaveValue("windows");
    await compiler.selectOption("clang");
    await expect(system).toHaveValue("linux");
});

test("an answer in a lesson stands in from the edge of its box", async ({ page }) => {
    for (const lesson of ["asm", "hidden-data"]) {
        await page.goto(`/security/lessons/${lesson}`);
        const box = page.locator(".hx-body details.hx-hint").filter({ has: page.locator(".hx-hb") }).first();
        await box.locator("summary").click();
        const [edge, text] = await box.evaluate((e) => {
            const range = document.createRange();
            range.selectNodeContents(e.querySelector(".hx-hb li") ?? e.querySelector(".hx-hb")!);
            return [e.getBoundingClientRect().left, range.getBoundingClientRect().left];
        });
        expect(text! - edge!).toBeGreaterThan(14);
    }
});

test("a misspelt search offers the right spelling first", async ({ page }) => {
    await page.goto("/security/challenges?q=buffer+overfow");
    await expect(page.locator(".hx-empty > *").first()).toContainText("Did you mean buffer overflow?");
    await expect(page.locator(".hx-empty").getByRole("button", { name: /^Only/ })).toHaveCount(2);
});

test("a search for a subject names the skill that has it in order", async ({ page }) => {
    await page.goto("/security/challenges?q=heap");
    const way = page.locator("#res .hx-code1");
    await expect(way).toContainText(/^In order, as (a skill|skills): Heap basics \(\d+ challenges\)/);
    await way.getByRole("link", { name: "Heap basics" }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Heap basics");
    await page.goto("/security/challenges?q=heap&state=done");
    await expect(page.locator("#res .hx-code1")).toHaveCount(0);
});

test("the order of the list stands with the list, and with the filters on a phone", async ({ page }) => {
    await page.setViewportSize({ width: 1024, height: 768 });
    await page.goto("/security/challenges?q=heap");
    await page.locator(".hx-rh").getByLabel("Order").selectOption("easy");
    await expect(page).toHaveURL(/sort=easy/);
    const tops = await page.locator(".hx-fp > *").evaluateAll((l) => l.map((e) => Math.round(e.getBoundingClientRect().top)));
    expect(new Set(tops).size).toBe(1);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(page.locator(".hx-rh").getByLabel("Order")).toHaveCount(0);
    await page.getByRole("button", { name: /^Filters/ }).click();
    await expect(page.locator("#filters").getByLabel("Order")).toHaveValue("easy");
});

test("the column beside the path is whole at 900 and fades where it goes on", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/path");
    const rail = page.locator(".hx-rail");
    expect(await rail.evaluate((e) => e.scrollHeight - e.clientHeight)).toBe(0);
    await page.setViewportSize({ width: 1440, height: 700 });
    await expect.poll(() => rail.evaluate((e) => (e.scrollTop = e.scrollHeight, e.scrollTop))).toBeGreaterThan(100);
    await expect.poll(() => rail.evaluate((e) => getComputedStyle(e).maskImage)).toMatch(/^linear-gradient\((rgba\(0, 0, 0, 0\)|transparent)/);
});

test("a table too wide for a phone stands row by row, with every column named", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    for (const lesson of ["windows-traces", "formats", "pcap-forensics", "ciphers"]) {
        await page.goto(`/security/lessons/${lesson}`);
        await expect(page.locator(".hx-body .tw.stk").first()).toBeVisible();
        const over = await page.locator(".hx-body .tw").evaluateAll((l) => l.filter((e) => e.scrollWidth > e.clientWidth + 1).length);
        expect(over, lesson).toBe(0);
    }
    await page.goto("/security/lessons/windows-traces");
    const row = page.locator(".hx-body .tw.stk").first().locator("tbody tr").first();
    for (const name of ["Where", "It tells you", "Careful"]) await expect(row.locator("b.th", { hasText: name })).toBeVisible();
    await expect(page.getByRole("columnheader", { name: "Careful" }).first()).toBeAttached();
    await page.setViewportSize({ width: 1440, height: 900 });
    await expect(page.locator(".hx-body .tw.stk")).toHaveCount(0);
});

test("the filter for a platform finds every challenge that runs on it", async ({ page }) => {
    await page.goto("/security/challenges?q=crackmy.app%3A+two+first+passwords");
    await page.getByLabel("Platform").selectOption("win");
    await expect(page.locator("#res .hx-st").first()).toContainText("crackmy.app: two first passwords");
    await expect(page.locator("#res .hx-st").first().locator(".tp")).toHaveText("Windows");
    // no code is left without a name
    const o = await guide(page);
    const known = await page.getByLabel("Platform").locator("option").evaluateAll((l) => l.map((e) => (e as HTMLOptionElement).value));
    expect([...new Set(o.groups.flatMap((g) => g.steps.map((s) => s.platform)))].filter((p) => !known.includes(p))).toEqual([]);
});

test("the tags of a track are whole", async ({ page }) => {
    for (const width of [1440, 1200]) {
        await page.setViewportSize({ width, height: 900 });
        await page.goto("/security/roles/malware");
        await expect(page.locator(".hx-steps .hx-rt-first").first()).toBeAttached();
        expect(await page.locator(".hx-steps .hx-pr").evaluateAll((l) => l.filter((e) => e.scrollWidth > e.clientWidth).length)).toBe(0);
    }
});

test("a solved challenge names the next one in full on a phone", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const o = await guide(page);
    const steps = o.groups.find((g) => g.id === "lib-pwncollege")!.steps;
    const at = steps.findIndex((s, i) => i > 0 && s.title.length > 34);
    const id = steps[at - 1]!.id;
    await page.request.put(`/api/security/steps/${id}`, { data: { solved: true } });
    await page.goto("/security/tracks/lib-pwncollege");
    await page.goto(`/security/c/${id}`);
    const next = page.locator(".hx-act .hx-onto");
    await expect(next).toHaveText(/^Next[^:]*: .+/);
    expect(await next.locator("span").evaluate((e) => e.scrollWidth <= e.clientWidth && getComputedStyle(e).whiteSpace !== "nowrap")).toBe(true);
    await clear(page, id);
});

test("the contents of a lesson mark the part that fills the window", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/lessons/asm");
    const bench = page.locator("#bench");
    await bench.waitFor();
    await page.evaluate(() => scrollTo({ top: document.getElementById("bench")!.getBoundingClientRect().top + scrollY - 300, behavior: "instant" }));
    const title = await bench.locator("h2").first().innerText();
    await expect(page.getByRole("navigation", { name: "On this page" }).locator("[aria-current]")).toHaveText(title);
});

test("the tracks page jumps to its parts, and its libraries stand by kind, those you began first", async ({ page }) => {
    const o = await guide(page);
    // nothing begun, whatever the tests before this one solved
    await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved: {} } } }));
    await page.goto("/security/tracks");
    await page.getByRole("navigation", { name: "On this page" }).getByRole("button", { name: /^Libraries/ }).click();
    await expect(page.getByRole("heading", { name: /^Libraries/ })).toBeInViewport();
    const books = page.locator(".hx-shf").filter({ has: page.getByRole("heading", { name: "Books", exact: true }) }).getByRole("link");
    const names = await books.locator("span:first-child").allInnerTexts();
    expect(names.length).toBeGreaterThan(10);
    const plain = names.map((n) => n.replace(/^The /, ""));
    expect(plain).toEqual([...plain].sort((a, b) => a.localeCompare(b, "en", { sensitivity: "base" })));
    expect(await page.locator(".hx-shf a").count()).toBe(o.groups.filter((g) => g.kind === "library").length);
    // one that was begun goes to the front of its shelf
    const id = o.groups.find((g) => g.id === "lib-wkp")!.steps[0]!.id;
    await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved: { [id]: "2027-01-01T00:00:00Z" } } } }));
    await page.reload();
    await expect(books.first()).toContainText("Windows Kernel Programming");
});

test("a skill says at its head what to open next", async ({ page }) => {
    const o = await guide(page);
    const k = o.skills.find((x) => x.id === "pwn-heap")!;
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/skills/pwn-heap");
    const card = page.locator(".hx-way .hx-pick");
    await expect(card).toBeInViewport();
    await expect(card).toContainText("Start with");
    await card.click();
    await expect(page).toHaveURL(new RegExp(`/security/c/(${k.steps.join("|")})$`));
});

test("buttons for no result keep their distance", async ({ page }) => {
    await page.goto("/security/challenges?platform=win&q=crackmy.app%3A+two+first+passwordz");
    const rows = page.locator(".hx-empty .hx-row");
    await expect(rows).toHaveCount(2);
    const [a, b] = [(await rows.first().boundingBox())!, (await rows.last().boundingBox())!];
    expect(Math.round(b.y - a.y - a.height)).toBe(10);
    await expect(page.locator(".hx-empty")).toContainText("? 1 challenge.");
});

test("on a phone the message about a solved challenge stays small", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const o = await guide(page);
    const holds = (id: string) => o.roles.filter((r) => r.stages.some((s) => s.items.includes(id))).length;
    const id = o.groups.flatMap((g) => g.steps).find((s) => holds(s.id) > 5)!.id;
    await clear(page, id);
    await page.goto(`/security/c/${id}`);
    await page.locator(".hx-act").getByRole("button", { name: "Mark solved" }).click();
    await expect(page.locator(".k-tt")).toContainText(/Ticked in \d+ tracks/);
    await expect(page.locator(".k-tt")).not.toContainText(/tracks:/);
    await clear(page, id);
});

test("on a phone a tap beside the open filters only shuts them", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/challenges");
    const open = page.locator(".hx-ft");
    await page.locator("#res .hx-st").first().waitFor();
    const solved = (await guide(page)).progress.solved;
    await open.click();
    await expect(open).toHaveAttribute("aria-expanded", "true");
    const panel = (await page.locator(".hx-fp").boundingBox())!;
    // the list shows under the panel, or the page's head above it
    const y = panel.y + panel.height + 24;
    await page.mouse.click(40, y < 740 ? y : 140);
    await expect(open).toHaveAttribute("aria-expanded", "false");
    await expect(open).toBeFocused();
    await expect(page).toHaveURL(/challenges$/);
    expect((await guide(page)).progress.solved).toEqual(solved);
});

test("the button for more rows says how many there are", async ({ page }) => {
    const o = await guide(page);
    const n = o.groups.flatMap((g) => g.steps).filter((s) => s.topic === 5 && !s.repeats).length;
    await page.goto("/security/challenges?topic=5");
    const more = page.locator("button", { hasText: /^Show (\d+ more|the last \d+)$/ });
    await more.waitFor();
    expect(n).toBeGreaterThan(80);
    for (let i = 0; i < 30 && /more/.test(await more.innerText()); i++) await more.click();
    const last = Number((await more.innerText()).match(/the last (\d+)/)![1]);
    const before = await page.locator("#res .hx-st").count();
    await more.click();
    await expect(page.locator("#res .hx-st")).toHaveCount(before + last);
    await expect(more).toHaveCount(0);
});

test("undo takes back all that the message counts", async ({ page }) => {
    await page.goto("/security/challenges?topic=5&done=no");
    const o = await guide(page);
    const rows = page.locator("#res .hx-st");
    await rows.first().waitFor();
    const ids = await rows.evaluateAll((l) => l.slice(3, 6).map((e) => (e.closest("[data-row]") ?? e.querySelector("[data-row]") ?? e).getAttribute("data-row")!));
    expect(ids.every((id) => id && !o.progress.solved[id])).toBe(true);
    for (const id of ids) {
        const s = o.groups.flatMap((g) => g.steps).find((x) => x.id === id)!;
        await page.locator(`[data-row="${id}"]`).getByRole("button", { name: s.title }).click();
        await expect.poll(async () => !!(await guide(page)).progress.solved[id]).toBe(true);
    }
    await page.locator(".k-tt").getByRole("button", { name: "Undo all 3" }).click();
    await expect.poll(async () => { const p = (await guide(page)).progress.solved; return ids.filter((id) => p[id]); }).toEqual([]);
});

test("the skills open to you come nearest to learned first, a few at a time", async ({ page }) => {
    const o = await guide(page);
    // one must-learn in many skills, so that there is a list to cut
    const step = new Map(o.groups.flatMap((g) => g.steps).map((s) => [s.id, s]));
    const some = o.skills.filter((k) => k.kind !== "list").map((k) => k.steps.find((id) => step.get(id)?.priority === "must" && !step.get(id)?.repeats)).filter((x): x is string => !!x).slice(0, 30);
    const json = { ...o, progress: { ...o.progress, solved: Object.fromEntries(some.map((id) => [id, "2027-01-01T00:00:00Z"])) } };
    await page.route("**/api/security", (r) => r.fulfill({ json }));
    await page.goto("/security/skills?now=true");
    const part = page.locator(".hx-sks").filter({ hasText: "Under way" });
    await expect(part.locator("ol > li")).toHaveCount(8);
    const left = () => part.locator("ol > li .mu").evaluateAll((l) => l.map((e) => e.querySelectorAll("i:not(.on)").length));
    const more = part.getByRole("button", { name: /^Show the other \d+$/ });
    const rest = Number((await more.innerText()).match(/\d+/)![0]);
    await more.click();
    await expect(part.locator("ol > li")).toHaveCount(8 + rest);
    await expect(part.locator("h2")).toContainText(String(8 + rest));
    await expect(part.locator("ol > li").nth(8).getByRole("link").first()).toBeFocused();
    const l = await left();
    expect(l).toEqual([...l].sort((a, b) => a - b));
});

test("a job whose next step is shared groundwork says what it leads to", async ({ page }) => {
    const o = await guide(page);
    const m = guideOf(o);
    await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved: {} } } }));
    await page.goto("/security/tracks");
    const cards = page.locator(".hx-tk:has(.hx-nx)");
    await cards.first().waitFor();
    const role = m.roles.find((r) => r.core[0]!.topic !== r.mix[0]![0])!;
    const aim = role.core.find((s) => s.topic === role.mix[0]![0])!;
    await expect(cards.filter({ has: page.getByRole("heading", { name: role.name, exact: true }) }).locator(".hx-nx small")).toHaveText(`on the way to ${aim.title}`);
});

test("six stages stand in two full rows on a tablet, and in one on a desktop", async ({ page }) => {
    const o = await guide(page);
    const role = o.roles.find((r) => r.stages.length === 6)!;
    for (const [width, rows] of [[820, 2], [1440, 1]] as const) {
        await page.setViewportSize({ width, height: 1000 });
        await page.goto(`/security/roles/${role.id}`);
        await page.locator(".hx-js button").first().waitFor();
        const tops = await page.locator(".hx-js button").evaluateAll((l) => l.map((e) => Math.round(e.getBoundingClientRect().top)));
        expect(new Set(tops).size).toBe(rows);
        if (rows === 2) expect(tops.filter((y) => y === tops[0])).toHaveLength(3);
    }
});

test("an error from Compiler Explorer isn't taken for a new version of Anneal", async ({ page }) => {
    await page.route("**/api/security/compile", (r) => r.fulfill({ status: 502, json: { error: "upstream", message: "Compiler Explorer did not answer." } }));
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.locator("textarea").fill("int a;");
    await bench.locator("textarea").press("ControlOrMeta+Enter");
    await expect(bench.getByRole("alert")).toHaveText("Compiler Explorer did not answer.");
    await page.waitForTimeout(1200);
    await expect(page.getByRole("heading", { name: "Annealing a new version." })).toHaveCount(0);
    await expect(bench).toBeVisible();
});

test("the skills open to you stand where all skills stand", async ({ page }) => {
    for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        const at = async (path: string) => {
            await page.goto(path);
            const row = page.locator(".hx-skr").first();
            if (path === "/security/skills" && width < 720 && !(await row.isVisible())) await page.locator(".hx-sks h2 button").first().click();
            await expect(row).toBeVisible();
            return Math.round((await row.boundingBox())!.x);
        };
        expect(await at("/security/skills?now=true")).toBe(await at("/security/skills"));
    }
});

test("what comes first stands before the task", async ({ page }) => {
    for (const id of ["threechips", "phx345", "roster", "xdownunderctf-2024-co2"]) {
        await page.goto(`/security/c/${id}`);
        const first = page.locator(".hx-rf").first();
        await expect(first).toBeVisible();
        const y = (await first.boundingBox())!.y;
        for (const later of await page.locator(".hx-bench, .hx-alt, .hx-links, .hx-task").all()) expect((await later.boundingBox())!.y).toBeGreaterThan(y);
    }
});

test("a solve that was not saved can be tried again from its message, and nobody says that nothing is lost", async ({ page }) => {
    await clear(page, "t-gdb");
    let down = true;
    await page.goto("/security/c/t-gdb");
    await page.locator(".hx-act").getByRole("button", { name: "Mark solved" }).waitFor();
    await page.route("**/api/**", (r) => (down ? r.abort() : r.fallback()));
    await page.locator(".hx-act").getByRole("button", { name: "Mark solved" }).click();
    const lost = told(page, "Not saved", "GDB: watch it run");
    await expect(lost).toBeVisible();
    await expect(page.locator(".cn-bar")).toContainText("Your last change was not saved");
    await expect(page.locator(".cn-bar")).not.toContainText("not lost");
    down = false;
    await page.waitForTimeout(600);
    await lost.getByRole("button", { name: "Try again" }).click();
    await expect(told(page, "Solved", "GDB: watch it run")).toBeVisible();
    await expect(page.locator(".cn-bar")).toHaveCount(0);
    await expect.poll(async () => !!(await guide(page)).progress.solved["t-gdb"]).toBe(true);
    await clear(page, "t-gdb");
});

test("the words of a task tick it, and a link in them does not", async ({ page }) => {
    await clear(page, "t-hex");
    await page.goto("/security/c/t-hex");
    const box = page.getByRole("button", { name: "Task 1 done" });
    await expect(box).toBeVisible();
    const on = (await box.getAttribute("aria-pressed")) === "true";
    const words = page.locator(".hx-task").first().locator("div");
    await words.click({ position: { x: 20, y: 10 } });
    await expect(box).toHaveAttribute("aria-pressed", String(!on));
    await page.waitForTimeout(100);
    await words.click({ position: { x: 20, y: 10 } });
    await expect(box).toHaveAttribute("aria-pressed", String(on));
});

test("on a touch screen running lock keeps the keyboard's place, and the map's key is one line", async ({ browser }) => {
    const page = await (await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true })).newPage();
    await page.goto("/security/c/t-hex");
    const run = page.getByRole("button", { name: "Run lock" });
    await run.focus();
    await run.press("Enter");
    await expect(page.locator(".hx-out")).toContainText("$ ./lock");
    await expect(run).toBeFocused();
    await page.locator("#pw").fill("x");
    await page.locator("#pw").press("Enter");
    await expect(page.locator(".hx-out")).toBeFocused();
    await page.goto("/security");
    const words = page.locator(".hx-key2 > span");
    await expect(words).toHaveCount(4);
    for (const h of await words.evaluateAll((l) => l.map((e) => e.getBoundingClientRect().height))) expect(h).toBeLessThan(40);
    await page.close();
});

test("a page that is not answered offers another try, and gives up by itself", async ({ page }) => {
    await page.clock.install();
    let stuck = true;
    let all = false;
    // the requests that do get an answer have it before the clock goes on
    const waiting = new Set<object>();
    page.on("request", (r) => /\/api\/(?!security$)/.test(r.url()) && waiting.add(r));
    for (const done of ["requestfinished", "requestfailed"] as const) page.on(done as "requestfinished", (r) => waiting.delete(r));
    await page.route("**/api/**", (r) => (stuck && (all || new URL(r.request().url()).pathname === "/api/security") ? undefined : r.fallback()));
    await page.goto("/security/skills");
    await expect(page.locator(".hx-sk").first()).toBeVisible();
    await page.waitForTimeout(500);
    await expect.poll(() => waiting.size).toBe(0);
    all = true;
    await page.clock.fastForward(3_200);
    const slow = page.locator(".hx-slow");
    await expect(slow).toContainText("This takes longer than usual.");
    await slow.getByRole("button", { name: "Try again" }).click();
    await expect(slow).toContainText("Trying again.");
    await expect(slow.getByRole("button", { name: "Try again" })).toBeFocused();
    await page.clock.fastForward(15_100);
    await expect(page.locator(".cn-bar")).toContainText("Can't reach anneal");
    await expect(slow).toHaveCount(0);
    stuck = false;
    await page.locator(".cn-bar").getByRole("button", { name: "Try again" }).click();
    await expect(page.locator(".hx-sks").first()).toBeVisible();
    await expect(page.locator(".cn-bar")).toHaveCount(0);
    // the first tries run out of time later, which says nothing about the server any more
    await page.clock.fastForward(16_000);
    await expect(page.locator(".cn-bar")).toHaveCount(0);
});

test("a save that takes long says so, and is put back when no answer comes", async ({ page }) => {
    await clear(page, "t-gdb");
    await page.clock.install();
    await page.goto("/security/c/t-gdb");
    const mark = page.locator(".hx-act").getByRole("button", { name: "Mark solved" });
    await mark.waitFor();
    let stuck = true;
    await page.route("**/api/security/steps/t-gdb", (r) => (stuck && r.request().method() === "PUT" ? undefined : r.fallback()));
    await mark.click();
    await expect(page.locator(".hx-act").getByRole("button", { name: "Mark unsolved" })).toBeVisible();
    const saving = page.locator(".k-tt").filter({ hasText: "Saving…" });
    await expect(saving).toHaveCount(0);
    await page.clock.fastForward(2_100);
    await expect(saving).toContainText("GDB: watch it run");
    // it stays for as long as it is true
    await page.clock.fastForward(10_000);
    await expect(saving).toBeVisible();
    await page.clock.fastForward(3_000);
    const lost = told(page, "Not saved", "GDB: watch it run");
    await expect(lost).toBeVisible();
    await page.clock.fastForward(400);
    await expect(saving).toHaveCount(0);
    await expect(mark).toBeVisible();
    stuck = false;
    await lost.getByRole("button", { name: "Try again" }).click();
    await expect(told(page, "Solved", "GDB: watch it run")).toBeVisible();
    await expect.poll(async () => !!(await guide(page)).progress.solved["t-gdb"]).toBe(true);
    await clear(page, "t-gdb");
});

test("compiling can be stopped once it takes long, and gives up after half a minute", async ({ page }) => {
    await page.clock.install();
    await page.route("**/api/security/compile", () => undefined);
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "GCC and MSVC" }).click();
    const one = bench.locator("#p1 .cno");
    await one.getByRole("button", { name: "Compile", exact: true }).click();
    await expect(one.getByRole("button", { name: "Compiling…" })).toBeDisabled();
    await page.clock.fastForward(4_100);
    await expect(one).toContainText("This takes longer than usual.");
    await one.getByRole("button", { name: "Stop compiling" }).click();
    await expect(one.getByRole("button", { name: "Compile", exact: true })).toBeFocused();
    // the same from the button over the code, for both sides
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.locator("textarea").fill("int a;");
    const both = bench.locator(".ccp");
    await both.click();
    await expect(both).toHaveText("Compiling…");
    await page.clock.fastForward(4_100);
    await expect(both).toHaveText("Stop");
    await both.click();
    await expect(both).toHaveText("Compile both");
    await expect(both).toBeFocused();
    await both.click();
    await page.clock.fastForward(30_100);
    await expect(bench.getByRole("alert").first()).toContainText("No answer after 30 seconds. Your code is kept.");
    await expect(both).toHaveText("Compile both");
});

test("on a phone no flag of the Dogbolt command breaks in two", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/c/threechips");
    await page.getByText("Compare 13 decompilers on Dogbolt").click();
    const words = page.locator(".dog .nb");
    await expect(words.first()).toBeVisible();
    for (const n of await words.evaluateAll((l) => l.map((e) => e.getClientRects().length))) expect(n).toBe(1);
    expect(await page.locator(".dog .hx-cmd pre").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    expect(await page.locator(".dog .hx-cmd pre").textContent()).toMatch(/-fno-stack-protector -c threechips\.c|^\S+ -O\d .* -c \w+\.c -o \w+\.o$/);
});

test("what to read first keeps one left edge, a stage's bar stays inside its card, and a goal is not cut", async ({ page }) => {
    await page.route("**/api/security", async (r) => {
        const o = await (await r.fetch()).json();
        const g = o.groups.find((x: { id: string }) => x.id === "games");
        o.progress.solved = Object.fromEntries(g.steps.filter((_: unknown, i: number) => i % 9 === 0).map((s: { id: string }) => [s.id, "2026-01-01T00:00:00Z"]));
        await r.fulfill({ json: o });
    });
    for (const width of [1440, 390]) {
        await page.setViewportSize({ width, height: 900 });
        await page.goto("/security/c/phx345");
        const links = page.locator(".hx-rf").last().locator("a");
        await expect(links).toHaveCount(4);
        const at = await links.evaluateAll((l) => l.map((e) => { const r = e.getBoundingClientRect(); return [Math.round(r.left), Math.round(r.top)] as const; }));
        const edge = at[0]![0];
        for (const [i, [x, y]] of at.entries()) if (i && y > at[i - 1]![1] + 4) expect(x).toBe(edge);
        await page.goto("/security/tracks");
        const goal = page.locator(".hx-nx small");
        await expect(goal.first()).toBeVisible();
        for (const over of await goal.evaluateAll((l) => l.map((e) => e.scrollWidth - e.clientWidth))) expect(over).toBeLessThanOrEqual(0);
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/tracks/games");
    const bars = page.locator(".hx-js button i");
    await expect(bars.first()).toBeVisible();
    for (const [l, r, b] of await bars.evaluateAll((a) => a.map((e) => { const i = e.getBoundingClientRect(); const o = e.parentElement!.getBoundingClientRect(); return [i.left - o.left, o.right - i.right, o.bottom - i.bottom]; }))) {
        expect(l).toBeGreaterThan(8);
        expect(r).toBeGreaterThan(8);
        expect(b).toBeGreaterThan(5);
    }
});

test("a challenge that was picked says what it was picked from", async ({ page }) => {
    const why = page.locator(".hx-pw");
    await page.goto("/security/challenges");
    await page.getByRole("button", { name: "Pick one for me" }).click();
    await expect(why).toHaveText("Picked to suit your level. For harder ones, choose a difficulty in the list.");
    await page.getByRole("button", { name: "Pick another" }).click();
    await expect(why).toContainText("Picked to suit your level.");
    await page.goto("/security/challenges?diff=3");
    await page.getByRole("button", { name: "Pick one for me" }).click();
    await expect(page.getByRole("link", { name: /^Back to [\d,]+ results: Medium$/ })).toBeVisible();
    await expect(why).toHaveCount(0);
    await page.goto("/security/c/t-hex");
    await page.locator("h1").waitFor();
    await expect(why).toHaveCount(0);
});

test("a compile that gets no answer does not say that anneal is out of reach", async ({ page }) => {
    await page.clock.install();
    await page.route("**/api/security/compile", () => undefined);
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.locator("textarea").fill("int a;");
    await bench.locator(".ccp").click();
    await page.clock.fastForward(30_100);
    await expect(bench.getByRole("alert").first()).toContainText("No answer after 30 seconds.");
    await expect(page.getByText("Can't reach anneal")).toHaveCount(0);
});

test("a phone says that it is compiling, for how long, and that it was stopped", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.clock.install();
    await page.route("**/api/security/compile", () => undefined);
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    await bench.locator("textarea").fill("int a;");
    const button = bench.locator(".ccp");
    const told = bench.locator(".csrc .bar [role=status]");
    await button.click();
    await expect(told).toHaveText("Compiling");
    await page.clock.fastForward(4_100);
    await page.clock.runFor(2_000);
    await expect(bench.locator(".cwt.cwr")).toHaveText("Compiling… 6 s");
    await expect(button).toHaveClass(/hx-quiet/);
    expect(await bench.locator(".csrc .bar").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    await button.click();
    await expect(told).toHaveText("Stopped. Your code is kept.");
    await expect(bench.locator("p.csay")).toContainText("Stopped. Your code is kept. Compile both sends your C");
    await bench.locator("textarea").fill("int b;");
    await expect(told).toHaveText("");
    await expect(bench.locator("p.csay")).not.toContainText("Stopped");
});

test("after a right answer another covered instruction says what to do next", async ({ page }) => {
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const asm = bench.locator("#p0 .cl[data-c]");
    await expect(asm.first()).toBeVisible();
    const lines = await asm.evaluateAll((l) => [...new Set(l.map((e) => (e as HTMLElement).dataset.c!))].filter((c) => c !== "0"));
    await bench.locator(`.csrc [data-c="${lines[0]}"]`).first().click();
    await bench.locator(`#p0 .cl[data-c="${lines[0]}"]`).first().click();
    const said = bench.locator(".hx-cd");
    await expect(said).toContainText("Right.");
    await bench.locator(`#p0 .cl[data-c="${lines[1]}"]`).first().click();
    await expect(said).toContainText(`Line ${lines[0]} is done. Choose another line of C, or press Next line.`);
    await expect(said.locator(".cnu")).toHaveText("Next line");
    await said.getByRole("button", { name: "Next line" }).click();
    await expect(said).toContainText("Press an instruction it became.");
});

test("the link up goes back to the list where it was left, and to its top when the page was opened directly", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const from = async (list: string, row: string, up: string) => {
        await page.goto(list);
        const link = page.locator(row).last();
        await link.scrollIntoViewIfNeeded();
        const at = await page.evaluate(() => scrollY);
        expect(at).toBeGreaterThan(600);
        const to = (await link.getAttribute("href"))!;
        await link.click();
        await expect(page).toHaveURL(new RegExp(`${to}$`));
        await page.getByRole("link", { name: up, exact: true }).click();
        await expect(page).toHaveURL(new RegExp(`${list}$`));
        await expect.poll(async () => Math.abs((await page.evaluate(() => scrollY)) - at)).toBeLessThan(4);
        await expect(page.locator(`a[href="${to}"]`).last()).toBeFocused();
        return to;
    };
    await from("/security/skills", ".hx-skr > div > a", "All skills");
    await from("/security/lessons", ".hx-ls a", "All lessons");
    const contest = await from("/security/tracks", ".hx-fam a", "All tracks");
    await page.goto(contest);
    await page.getByRole("link", { name: "All tracks", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Tracks", level: 1 })).toBeVisible();
    await expect.poll(() => page.evaluate(() => scrollY)).toBe(0);
});

test("a track by job says what it counts, tags only what differs, and marks the row it recommends", async ({ page }) => {
    const r = (await guide(page)).roles.find((x) => x.id === "crypto")!;
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/roles/crypto?show=core");
    await expect(page.getByText("The track counts its core and the groundwork a later step needs.")).toBeVisible();
    await expect(page.locator(".hx-stage .hx-rt-core")).toHaveCount(0);
    await expect(page.locator(".hx-stage .hx-rt-first").first()).toHaveText("Groundwork");
    const links = page.locator(".hx-rt-sk").first().getByRole("link");
    for (const h of await links.evaluateAll((l) => l.map((e) => e.getBoundingClientRect().height))) expect(h).toBeGreaterThanOrEqual(32);
    const next = (await page.locator(".hx-pick strong").textContent())!;
    await expect(page.locator(".hx-steps .hx-b.next")).toHaveCount(1);
    await expect(page.locator(".hx-st:has(.hx-b.next) strong").first()).toHaveText(`${next}, up next`);
    await page.getByRole("button", { name: "With extras" }).click();
    await expect(page.locator(".hx-stage .hx-rt-core").first()).toBeAttached();
    expect(r.stages.length).toBeGreaterThan(0);
});

test("the filters on a phone shut when the keyboard leaves them, and before Back leaves the page", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/lessons");
    await page.getByRole("link", { name: "Challenges", exact: true }).click();
    const button = page.locator(".hx-ft");
    await button.click();
    await page.getByRole("group", { name: "Difficulty" }).getByRole("button", { name: "2, Easy" }).click();
    await page.goBack();
    await expect(button).toHaveAttribute("aria-expanded", "false");
    await expect(page).toHaveURL(/challenges\?diff=/);
    await button.click();
    await page.getByRole("button", { name: /^Show [\d,]+ challenges?$/ }).focus();
    await page.keyboard.press("Tab");
    await expect(button).toHaveAttribute("aria-expanded", "false");
    await expect(page.locator(".hx-veil")).toHaveCount(0);
    await page.goBack();
    await expect(page).toHaveURL(/lessons$/);
});

test("on the map the next byte is the thing to press once this one is solved", async ({ page }) => {
    await clear(page, "t-hex");
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security");
    await page.locator('[data-b="t-hex"]').first().click();
    const card = page.locator(".hx-insp");
    const open = card.getByRole("link", { name: "Open challenge" });
    await expect(open).not.toHaveClass(/hx-quiet/);
    await card.getByRole("button", { name: "Mark solved" }).click();
    await expect(open).toHaveClass(/hx-quiet/);
    await expect(card.locator(".hx-onto")).toContainText(/^Next/);
    await expect(card.locator(".hx-btn:not(.hx-quiet)")).toHaveCount(1);
    await card.getByRole("button", { name: "Mark unsolved" }).click();
    await clear(page, "t-hex");
});

test("the lessons can be jumped through on a wide page, and fold by subject on a phone", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/lessons");
    const parts = page.getByRole("navigation", { name: "Jump to a subject" }).getByRole("button");
    await expect(parts.nth(3)).toBeVisible();
    await expect(parts).toHaveCount(await page.locator(".hx-stage").count());
    await parts.nth(6).click();
    await expect(page.locator(".hx-stage h2").nth(6)).toBeFocused();
    await expect(page.locator(".hx-stage h2").nth(6)).toBeInViewport();
    await page.setViewportSize({ width: 390, height: 844 });
    await page.reload();
    await expect(parts).toHaveCount(0);
    const heads = page.locator(".hx-stage h2 button");
    await expect(page.locator(".hx-stage h2 button[aria-expanded=true]")).toHaveCount(1);
    const last = heads.last();
    await last.click();
    await expect(last).toHaveAttribute("aria-expanded", "true");
    const lesson = page.locator(".hx-ls a").last();
    await lesson.click();
    await expect(page).toHaveURL(/lessons\/.+/);
    await page.goBack();
    await expect(heads.last()).toHaveAttribute("aria-expanded", "true");
});

test("search puts what teaches first and a handful of challenges after it", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator(".hx-dump")).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("keygen");
    await expect(page.getByText(/^See all \d+ in Challenges$/)).toBeVisible();
    const groups = await page.locator(".hd-grp").allTextContents();
    expect(groups.slice(0, 4).map((t) => t.replace(/[\d\s]*(of \d+)?$/, ""))).toEqual(["SECURITY LESSONS", "SECURITY SKILLS", "SECURITY LEVELS, TRACKS AND LISTS", "SECURITY CHALLENGES"]);
    expect(groups[3]).toMatch(/5 of \d+/);
});

test("the contests are in the order of the alphabet, those begun first", async ({ page }) => {
    let begun = "";
    await page.route("**/api/security", async (r) => {
        const o = await (await r.fetch()).json();
        const c = o.groups.filter((g: { kind: string }) => g.kind === "contest");
        const last = c.sort((a: { name: string }, b: { name: string }) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())).at(-1);
        begun = last.name.replace(/ \d{4}.*$/, "");
        o.progress.solved = { [last.steps[0].id]: "2026-01-01T00:00:00Z" };
        await r.fulfill({ json: o });
    });
    await page.goto("/security/tracks");
    const names = page.locator(".hx-fam > div > strong");
    await expect(names.first()).toBeVisible();
    await expect(names.first()).toHaveText(begun);
    const rest = (await names.allTextContents()).slice(1);
    expect(rest).toEqual([...rest].sort((a, b) => a.localeCompare(b, "en", { sensitivity: "base" })));
});

test("the keyboard never stands behind the search field on its way up to the filters", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/challenges");
    await page.locator("#res .hx-st a").nth(9).focus();
    const seen: string[] = [];
    for (let i = 0; i < 60; i++) {
        await page.keyboard.press("Shift+Tab");
        const [name, clear] = await page.evaluate(() => {
            const e = document.activeElement!;
            const r = e.getBoundingClientRect();
            const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
            return [e.getAttribute("aria-label") ?? e.textContent ?? "", !!top && (e.contains(top) || top.contains(e))] as const;
        });
        expect(clear, name).toBe(true);
        seen.push(name);
        if (name === "Search challenges") break;
    }
    expect(seen).toContain("Forensics");
    expect(seen.at(-1)).toBe("Search challenges");
});

test("a message with a long button keeps its words clear of it", async ({ page }) => {
    await page.route("**/api/security/steps/*", (r) => (r.request().method() === "GET" ? r.continue() : r.abort()));
    for (const [width, height] of [[360, 740], [390, 844], [820, 1100], [1440, 900]] as const) {
        await page.setViewportSize({ width, height });
        await page.goto("/security/c/t-pe");
        await page.getByRole("button", { name: "Mark solved" }).first().click();
        const lost = page.locator(".k-tt").filter({ hasText: "Not saved" }).last();
        const again = lost.getByRole("button", { name: "Try again" });
        await expect(again).toBeVisible();
        const clear = await lost.evaluate((e) => {
            const words = document.createRange();
            words.selectNodeContents(e.querySelector("b")!);
            const b = e.querySelector(".k-tact")!.getBoundingClientRect();
            return [...words.getClientRects()].every((r) => r.right <= b.left || r.bottom <= b.top);
        });
        expect(clear, `${width}`).toBe(true);
    }
});

test("one stage of a track is the current one, and the stages stay in reach on the way down", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.route("**/api/security", async (r) => {
        const o = await (await r.fetch()).json();
        const first = o.roles.find((x: { id: string }) => x.id === "malware").stages[0];
        o.progress.solved = Object.fromEntries([...first.items, ...first.extra].map((id: string) => [id, "2026-01-01T00:00:00Z"]));
        await r.fulfill({ json: o });
    });
    await page.goto("/security/roles/malware");
    const tiles = page.getByRole("navigation", { name: "Jump to a stage" });
    await expect(tiles.locator("[aria-current]")).toHaveCount(1);
    await expect(tiles.locator("[aria-current]")).toContainText("you are here");
    const nav = page.getByRole("navigation", { name: "Stages", exact: true });
    await expect(nav).toBeHidden();
    await page.evaluate(() => scrollTo(0, 2500));
    await expect(nav).toBeVisible();
    await expect(nav.getByRole("button").first()).toHaveAccessibleName(/all solved/);
    await nav.getByRole("button").nth(4).click();
    const title = page.locator(".hx-stage h2").nth(4);
    await expect(title).toBeFocused();
    await expect(nav.locator("[aria-current]")).toHaveText("5");
    await expect(page).toHaveURL(/stage=5/);
    // the title stands under the numbers
    await expect.poll(async () => (await title.boundingBox())!.y - (await nav.boundingBox())!.y - (await nav.boundingBox())!.height).toBeGreaterThanOrEqual(-1);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(nav).toBeHidden();
});

test("the hex editor on the page is offered beside the tool, and first on a phone", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/c/t-hex");
    const ways = page.locator(".hx-links .hx-btn");
    await expect(ways).toHaveText([/Get ImHex/, /Change the bytes here/]);
    await ways.nth(1).click();
    await expect(page.locator("#bench [data-h].sel")).toBeFocused();
    await expect(page.getByRole("button", { name: "Run lock" })).toBeInViewport();
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(ways).toHaveText([/Change the bytes here/, /Get ImHex/]);
    await expect(ways.nth(1)).toHaveClass(/hx-quiet/);
});

test("the next challenge's name is never cut on the map's panel or a track's card", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/tracks");
    await expect(page.locator(".hx-nx strong").first()).toBeVisible();
    expect(await page.locator(".hx-nx strong").evaluateAll((l) => l.filter((e) => e.scrollWidth > e.clientWidth + 1).length)).toBe(0);
    await page.route("**/api/security", async (r) => {
        const o = await (await r.fetch()).json();
        o.progress.solved = { "pc-nibbling-on-numbers": "2026-01-01T00:00:00Z", phx345: "2026-01-01T00:00:00Z" };
        await r.fulfill({ json: o });
    });
    await page.goto("/security");
    await page.locator('[data-b="phx345"]').click();
    const next = page.locator(".hx-insp .hx-onto span");
    await expect(next).toBeVisible();
    expect(await next.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
    expect((await next.locator("small").boundingBox())!.y).toBeLessThan((await next.boundingBox())!.y + 20);
});

test("a lesson in the search says what it is, and Tab reaches its actions", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator(".hx-dump")).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    await page.keyboard.type("canary");
    const preview = page.getByRole("complementary", { name: "Preview" });
    await expect(preview).toContainText("Opens the lesson at this heading.");
    await expect(preview).toContainText("min, interactive");
    await expect(preview).toContainText("Use it in");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: /Open here/ })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/lessons\/defences/);
    await expect(page.getByRole("heading", { name: "A canary in assembly" })).toBeFocused();
});

test("rows of a listing that the page has scrolled away are counted, and the button brings them back", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const line = bench.locator(".csrc .cl.u").nth(3);
    await line.click();
    await bench.locator(`#p0 .cl[data-c="${await line.getAttribute("data-c")}"]`).first().click();
    const hot = bench.locator("#p0 .hx-lines>.hot");
    await expect(hot).toHaveCount(17);
    await hot.nth(12).evaluate((e) => scrollBy({ top: e.getBoundingClientRect().top - innerHeight / 4, behavior: "instant" }));
    const up = bench.locator("#p0 .cmo.up");
    await expect(up).toBeVisible();
    // it stands under the message that stays in sight, and says how many rows are above it
    const said = (await bench.locator(".hx-cd").boundingBox())!;
    expect((await up.boundingBox())!.y).toBeGreaterThan(said.y + said.height);
    const above = async () => Number((await up.textContent())!.split(" ")[0]);
    const before = await above();
    expect(before).toBeGreaterThan(0);
    await up.click();
    await expect.poll(async () => ((await up.count()) ? await above() : 0)).toBeLessThan(before);
});

test("on a small window the arrows keep the card of the map open, or name the byte they come to", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 820, height: 1100 });
    await page.goto("/security");
    await page.locator("[data-b]").nth(20).click();
    const card = page.locator(".hx-sheet");
    await expect(card).toBeVisible();
    await page.keyboard.press("ArrowRight");
    await expect(card).toBeVisible();
    await expect(page.locator(":focus")).toHaveAccessibleName(new RegExp(`^${(await card.locator("strong").innerText()).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`));
    await page.keyboard.press("Escape");
    await expect(card).toBeHidden();
    await page.keyboard.press("ArrowRight");
    const tip = page.locator(".hx-tip.on");
    await expect(tip).toBeVisible();
    await expect(page.locator(":focus")).toHaveAccessibleName(new RegExp(`^${(await tip.locator("b").innerText()).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`));
    await expect(card).toBeHidden();
    // the packed squares are named too
    await page.locator("[data-strip]").first().focus();
    await page.keyboard.press("ArrowRight");
    await expect(tip).toBeVisible();
    await expect(page.locator("[data-strip]").first()).toHaveAttribute("aria-valuetext", new RegExp("^" + (await tip.locator("b").innerText()).slice(0, 5)));
});

test("the folded corner is on what is next of the topic that is shown", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security?topic=3");
    const corner = page.locator("[data-b].next");
    await expect(corner).toHaveCount(1);
    await expect(corner).not.toHaveClass(/off/);
    await expect(page.locator(".hx-insp")).toContainText("Next in Languages");
    await expect(corner).toHaveClass(/sel/);
});

test("on a phone the card of the map is one line while its byte is out of sight", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security");
    const byte = page.locator("[data-b]").nth(40);
    await byte.click();
    const card = page.locator(".hx-sheet");
    await expect(card.getByRole("button", { name: "Next byte" })).toBeVisible();
    const tall = (await card.boundingBox())!.height;
    await page.waitForTimeout(800);
    await page.evaluate(() => scrollBy({ top: 1500, behavior: "instant" }));
    await expect(card.getByRole("button", { name: "Next byte" })).toHaveCount(0);
    await expect(card.getByRole("link", { name: "Open" })).toBeVisible();
    expect((await card.boundingBox())!.height).toBeLessThan(tall / 2);
    // its button reads like any other main button
    const inks = await card.getByRole("link", { name: "Open" }).evaluate((e) => {
        const s = getComputedStyle(e);
        const probe = document.createElement("i");
        probe.style.color = "var(--on-acc)";
        e.append(probe);
        return [s.color, getComputedStyle(probe).color, s.justifyContent];
    });
    expect(inks[0]).toBe(inks[1]);
    expect(inks[2]).toBe("center");
    await card.getByRole("button", { name: /back to its byte$/ }).click();
    await expect(byte).toBeInViewport();
    await expect(card.getByRole("button", { name: "Next byte" })).toBeVisible();
});

test("a pick says which results it is from", async ({ page }) => {
    await page.goto("/security/challenges?q=heap&diff=3");
    const n = (await page.locator("#res").innerText()).match(/[\d,]+/)![0];
    await page.getByRole("button", { name: "Pick one for me" }).click();
    await expect(page.getByRole("link", { name: /^Back to/ })).toHaveText(`Back to ${n} results: Medium, “heap”`);
    await page.getByRole("button", { name: "Pick another" }).click();
    await expect(page.getByRole("link", { name: /^Back to/ })).toHaveText(`Back to ${n} results: Medium, “heap”`);
});

test("the lessons stand in the order of the topics, each with its digit", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/lessons");
    const parts = page.getByRole("navigation", { name: "Jump to a subject" }).getByRole("button");
    await expect(parts.first()).toHaveAccessibleName(/^Setup/);
    await expect(parts.last()).toHaveAccessibleName(/^Lectures/);
    const digits = (await parts.locator("b").allTextContents()).map((d) => parseInt(d, 16));
    expect(digits.length).toBe((await parts.count()) - 2);
    expect(digits).toEqual([...digits].sort((a, b) => a - b));
    await expect(page.locator(".hx-stage h2 b")).toHaveText(await parts.locator("b").allTextContents());
});

test("on a phone a stage of a job's track says first what to read, and its skills take few lines", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/roles/malware?stage=1");
    const beside = page.locator(".hx-stage.open .hx-rt-sk");
    await expect(beside.locator(":scope>li>b").first()).toHaveText("Read first");
    const skills = beside.locator(".hx-rt-run").last();
    // six skills run on from one another, in two lines or three
    await expect(skills.getByRole("link")).toHaveCount(6);
    expect((await skills.boundingBox())!.height).toBeLessThan(110);
});

test("the path marks the next challenge in its list, with the card every other page has", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/path");
    const card = page.locator(".hx-rail .hx-pick");
    await expect(card).toContainText(/Carry on with|Start with/);
    const corner = page.locator(".hx-steps .hx-b.next");
    await expect(corner).toHaveCount(1);
    await expect(page.locator(".hx-st:has(.hx-b.next) strong")).toHaveText(new RegExp(`^${(await card.locator("strong").innerText()).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}, up next`));
});

test("no line stays lit once the pointer has left the code, and the code stays put when it is shown", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    const line = bench.locator(".csrc .cl.u").nth(1);
    await line.hover();
    await line.click();
    await bench.locator(`#p0 .cl[data-c="${await line.getAttribute("data-c")}"]`).first().click();
    await bench.getByRole("button", { name: "Next line" }).click();
    const code = bench.locator(".csrc .cl.u code").first();
    const before = (await code.boundingBox())!.x;
    await bench.getByRole("button", { name: "Show all" }).click();
    await expect(bench.locator(".hx-cd")).toContainText("instructions");
    await expect(bench.locator(".cl.hot")).toHaveCount(0);
    expect((await code.boundingBox())!.x).toBe(before);
});

test("the names of the map come from their bytes, and with less motion they are simply there", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security");
    await expect(page.locator("[data-b]").first()).toBeVisible();
    const moving = () => page.evaluate(() => {
        const el = [...document.querySelectorAll<HTMLButtonElement>(".hx-segm button")].find((b) => b.getAttribute("aria-pressed") === "false")!;
        el.click();
        return new Promise<number>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(document.getAnimations().filter((a) => ((a.effect as KeyframeEffect).target as Element).closest("[data-b]")).length))));
    });
    expect(await moving()).toBeGreaterThan(10);
    expect(await moving()).toBeGreaterThan(50);
    await page.waitForTimeout(500);
    await page.emulateMedia({ reducedMotion: "reduce" });
    expect(await moving()).toBe(0);
    // and back to the digits, as the choice is kept
    await moving();
});

test("the cards of the tracks by job line up in each row", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/tracks");
    await expect(page.locator(".hx-rt-grid .hx-tk").first()).toBeVisible();
    const cards = await page.locator(".hx-rt-grid .hx-tk").evaluateAll((l) => l.map((t) => [t.getBoundingClientRect().top, t.children[4]!.getBoundingClientRect().top].map(Math.round)));
    for (const [top, bar] of cards) expect(cards.filter((c) => c[0] === top).every((c) => c[1] === bar)).toBe(true);
});

test("the stage numbers come without covering the title of the first stage", async ({ page }) => {
    test.slow();
    for (const [width, height] of [[820, 1180], [1440, 900]] as const)
        for (const path of ["/security/roles/malware", "/security/tracks/games"]) {
            await page.setViewportSize({ width, height });
            await page.goto(path);
            await expect(page.locator(".hx-stage").first()).toBeVisible();
            const seen = await page.evaluate(async () => {
                const nav = document.querySelector(".hx-sgn .hx-jmp")!;
                const title = document.querySelector(".hx-stage h2")!;
                let covered = 0;
                let shown = 0;
                for (let y = 300; y < 1700; y += 20) {
                    scrollTo({ top: y, behavior: "instant" });
                    await new Promise((done) => setTimeout(done, 30));
                    if (!nav.classList.contains("on")) continue;
                    shown++;
                    const [n, t] = [nav.getBoundingClientRect(), title.getBoundingClientRect()];
                    if (t.top < n.bottom - 16 && t.bottom > n.top) covered++;
                }
                return { covered, shown };
            });
            expect(seen.covered, `${path} at ${width}`).toBe(0);
            expect(seen.shown).toBeGreaterThan(5);
        }
});

test("on a phone a step of the program shows what it did and what it changed", async ({ page }) => {
    for (const height of [664, 844]) {
        await page.setViewportSize({ width: 390, height });
        await page.goto("/security/lessons/keygen");
        const bench = page.locator(".hx-bench.cpu");
        await bench.evaluate((e) => scrollTo({ top: e.getBoundingClientRect().top + scrollY - 110, behavior: "instant" }));
        await bench.getByRole("button", { name: "Step forward" }).click();
        await page.waitForTimeout(600);
        const box = (q: string) => bench.locator(q).evaluate((e) => [e.getBoundingClientRect().top, e.getBoundingClientRect().bottom]);
        const [bar, regs, said] = [await box(".hx-ctl"), await box(".regs"), await box(".hx-ctl .hx-say")];
        expect(regs[1]!).toBeLessThanOrEqual(bar[0]! + 1);
        expect(regs[0]!).toBeGreaterThan(102);
        expect(said[0]!).toBeGreaterThanOrEqual(bar[0]!);
        await expect(bench.locator(".hx-say")).toHaveCount(1);
        await expect(bench.locator(".hx-say")).toContainText("just ran");
    }
});

test("a byte solved on a phone leads on to the next challenge", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security");
    await page.locator("[data-b]:not(.done)").nth(4).click();
    const sheet = page.locator(".hx-sheet.on");
    const mark = sheet.getByRole("button", { name: "Mark solved" });
    await page.waitForTimeout(400);
    const before = (await mark.boundingBox())!.y;
    await mark.click();
    const undo = sheet.getByRole("button", { name: "Mark unsolved" });
    await expect(undo).toBeVisible();
    await expect(sheet.locator(".hx-onto")).toContainText(/Next .*: ./);
    await expect(sheet.getByRole("link", { name: /^Open challenge/ })).toHaveClass(/hx-quiet/);
    expect((await undo.boundingBox())!.y).toBe(before);
    // a second press within half a second counts as a double click
    await page.waitForTimeout(600);
    await undo.click();
    await expect(sheet.locator(".hx-onto")).toHaveCount(0);
});

test("the C goes above two builds whose instructions have no room beside it, and the pickers stay put", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/lessons/asm");
    const bench = page.locator(".hx-bench.cmp");
    await expect(bench).toHaveAttribute("data-beside", "");
    await bench.locator(".cbt").first().click();
    await page.waitForTimeout(500);
    const top = async () => (await bench.locator("#p0 .cbt").boundingBox())!.y;
    const before = await top();
    await page.getByLabel("Compiler, left").selectOption("clang");
    await expect(bench).not.toHaveAttribute("data-beside", "");
    expect(Math.abs((await top()) - before)).toBeLessThan(3);
    expect(await bench.locator("#p0 .hx-lines").evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThan(2);
    await page.getByLabel("Compiler, left").selectOption("gcc");
    await expect(bench).toHaveAttribute("data-beside", "");
});

test("the editor keeps the indent, shows the line being typed, and says what comes first", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/c/hello");
    const bench = page.locator(".hx-bench.cmp");
    await expect(bench.locator(".cld")).toContainText("Pick a line of C");
    const left = (q: string) => bench.locator(q).first().evaluate((e) => {
        const r = document.createRange();
        r.selectNodeContents(e);
        return r.getBoundingClientRect().left;
    });
    const reading = await left(".csrc .cl code");
    await bench.getByRole("button", { name: "Edit", exact: true }).click();
    expect(await left(".ced>div pre")).toBe(reading);
    const text = bench.getByRole("textbox", { name: "C source, your version" });
    await text.press("Control+End");
    await page.keyboard.type("\nint f(int a) {\nif (a) {\nreturn 1;\n}\nreturn a;\n}");
    expect(await text.inputValue()).toMatch(/\nint f\(int a\) \{\n {2}if \(a\) \{\n {4}return 1;\n {2}\}\n {2}return a;\n\}$/);
    for (let i = 0; i < 20; i++) await page.keyboard.type("\n// more");
    const box = bench.locator(".ced");
    expect(await box.evaluate((e) => e.scrollHeight - e.scrollTop - e.clientHeight)).toBeLessThan(2);
    expect((await box.boundingBox())!.height).toBeGreaterThan(500);
    await expect(bench.locator(".cew")).toHaveClass("cew up");
    await text.press("Control+Home");
    await expect(bench.locator(".cew")).toHaveClass("cew dn");
    await expect(bench.locator(".cld")).toHaveText("Compile both to match the lines of your version.");
    await bench.getByRole("button", { name: "Done", exact: true }).click();
    await bench.locator(".csrc .cl").nth(8).click({ force: true });
    await expect(bench.locator(".csrc .cl.hot")).toHaveCount(0);
});

test("the command palette puts a lesson before a heading, and the long list marks the next challenge", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/challenges");
    await expect(page.locator(".hx-steps .hx-b.next").first()).toBeVisible();
    await page.keyboard.press("Control+k");
    await page.keyboard.type("heap");
    const kinds = page.locator(".pk-opt .pk-kind");
    await expect(kinds.first()).toHaveText("lesson");
    await expect(kinds.nth(1)).toHaveText("section");
});

test("the command palette and the Challenges page rank a search the same, the way in first", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    for (const q of ["heap", "vm", "sql injection"]) {
        await page.goto(`/security/challenges?q=${encodeURIComponent(q)}`);
        const rows = (await page.locator(".hx-st a strong").allInnerTexts()).slice(0, 5).map((t) => t.replace(/, up next$/, "").trim());
        await page.keyboard.press("Control+k");
        await page.locator(".pk-in input").fill(q);
        await expect(page.getByText(/^See all \d+ in Challenges$/)).toBeVisible();
        const hits = page.locator(".pk-opt", { has: page.locator(".pk-kind", { hasText: /^challenge$/ }) });
        await expect(hits).toHaveCount(5);
        for (const [i, title] of rows.entries()) await expect(hits.nth(i)).toContainText(title);
        await page.keyboard.press("Escape");
    }
    const m = { ...guideOf(await guide(page)), solved: new Set<string>(), read: new Set<string>(), notes: new Map<string, string>(), passed: new Set<string>() };
    const heap = find(m, { q: "heap" });
    expect(heap[0]!.title).toBe("heap0, Protostar");
    const [first, second] = [heap.findIndex((s) => s.priority !== "must"), heap.findIndex((s) => s.title === "heap2, Protostar")];
    expect(heap.slice(first, second).every((s) => s.difficulty <= heap[second]!.difficulty)).toBe(true);
});

test("Back to the map finds the packed byte it was left with", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security");
    const strip = page.locator("canvas[data-strip='6']");
    await strip.focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    const id = (await strip.getAttribute("data-at"))!;
    await page.keyboard.press("Enter");
    await page.locator(`.hx-insp a[href="/security/c/${id}"]`).first().press("Enter");
    await expect(page).toHaveURL(new RegExp(`/security/c/${id}$`));
    await page.goBack();
    await expect(strip).toBeFocused();
    await expect(strip).toHaveAttribute("data-at", id);
    await page.keyboard.press("ArrowRight");
    await expect(strip).not.toHaveAttribute("data-at", id);
});

test("a topic says what only a track has, and has one name for its chip and one for its heading", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const o = await guide(page);
    await page.goto("/security?topic=6");
    await expect(page.getByText(/on the path, .*in libraries and contests\./)).toBeVisible();
    await expect(page.locator("main.hx")).not.toContainText(/\b0 (only )?in (a )?tracks?/);
    await page.goto("/security/lessons");
    const games = page.getByRole("button", { name: /^Games and anti-cheat, \d+ lesson/ });
    await expect(games).toContainText("Games");
    await expect(games).not.toContainText("anti-cheat");
    for (const t of o.topics.filter((t) => o.lessons.some((l) => l.topic.startsWith(t.split(" and ")[0]!)))) await expect(page.getByRole("heading", { level: 2, name: t === "Full CTF sets" ? "Side skills" : t })).toBeVisible();
});

test("Undo in the hex editor brings back what Reset took, also after a reload", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    await page.locator('[data-h="46"]').click();
    await page.keyboard.type("414243");
    const bar = page.locator(".hx-dec");
    await expect(bar).toContainText("3 changed");
    await bar.getByRole("button", { name: "Reset" }).click();
    await expect(bar).toContainText("0 changed");
    await page.reload();
    await bar.getByRole("button", { name: "Undo" }).click();
    await expect(bar).toContainText("3 changed");
    await expect(page.locator('[data-h="46"]')).toHaveText("41");
    await bar.getByRole("button", { name: "Undo" }).click();
    await expect(bar).toContainText("2 changed");
});

test("pages under a list have their title at one height, and no row leaves a gap for what it does not say", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const tops = new Set<number>();
    for (const at of ["tracks/games", "roles/crypto", "skills/pwn-heap", "lessons/asm", "c/hello"]) {
        await page.goto(`/security/${at}`);
        await expect(page.locator("main h1")).toBeVisible();
        await page.waitForTimeout(300);
        tops.add(Math.round((await page.locator("main h1").boundingBox())!.y));
    }
    expect([...tops]).toHaveLength(1);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/roles/crypto?show=core");
    await expect(page.locator(".hx-st").first()).toBeVisible();
    const lefts = await page.locator(".hx-st").evaluateAll((l) => l.flatMap((e) => [...e.querySelectorAll<HTMLElement>(".hx-tags>span")].filter((x) => x.offsetWidth).slice(0, 1).map((x) => Math.round(x.getBoundingClientRect().left))));
    expect(new Set(lefts).size).toBe(1);
});

test("a finished library says so and stands after the others", async ({ page }) => {
    const o = await guide(page);
    const lib = o.groups.find((g) => g.id === "lib-247ctf") ?? o.groups.find((g) => g.kind === "library")!;
    o.progress.solved = Object.fromEntries(o.groups.filter((g) => g === lib).flatMap((g) => g.steps.map((s) => [s.id, "2027-01-01T00:00:00Z"])));
    await page.route("**/api/security", (r) => r.fulfill({ json: o }));
    await page.goto("/security/tracks");
    const row = page.locator(`.hx-lib a[href="/security/tracks/${lib.id}"]`);
    await expect(row).toContainText("Done");
    expect(await row.evaluate((e) => e === e.parentElement!.lastElementChild)).toBe(true);
});

test("with a topic chosen the arrows go from one of its bytes to the next, like the card's buttons", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security?topic=8");
    const first = page.locator('.hx-dump [data-b][tabindex="0"]');
    await first.focus();
    const at = () => page.evaluate(() => (document.activeElement as HTMLElement).dataset.b);
    for (const key of ["ArrowRight", "ArrowRight", "ArrowDown", "ArrowDown", "ArrowUp", "ArrowLeft", "End", "Home"]) {
        const was = await at();
        await page.keyboard.press(key);
        expect(await at(), key).not.toBe(was);
        await expect(page.locator(":focus")).not.toHaveClass(/\boff\b/);
        await expect(page.locator(":focus")).toHaveAttribute("aria-label", /\. Malware, /);
    }
    const from = await at();
    await page.keyboard.press("ArrowRight");
    const right = await at();
    await page.keyboard.press("ArrowLeft");
    expect(await at()).toBe(from);
    await page.locator(".hx-insp").getByRole("button", { name: /Next/ }).first().click();
    await expect(page.locator(".hx-b.sel")).toHaveAttribute("data-b", right!);
});

test("a challenge shows what its skill still needs to be learned", async ({ page }) => {
    const o = await guide(page);
    const k = o.skills.find((x) => x.id === "pwn-stack")!;
    const musts = o.groups.flatMap((g) => g.steps).filter((s) => k.steps.includes(s.id) && s.priority === "must" && !s.repeats).map((s) => s.id);
    const open = async (done: string[]) => {
        const solved = Object.fromEntries(done.map((s) => [s, "2027-01-01T00:00:00Z"]));
        await page.route("**/api/security", (r) => r.fulfill({ json: { ...o, progress: { ...o.progress, solved } } }));
        await page.goto(`/security/c/${musts[0]}`);
    };
    const box = page.locator(".hx-sks1");
    await open([musts[0]!]);
    await expect(box).toContainText(`1 of ${musts.length} must-learns`);
    await expect(box).toContainText(/1 of \d+ solved/);
    await expect(box.locator(".mu i")).toHaveCount(musts.length);
    await expect(box).not.toContainText("Learned");
    await open(musts);
    await expect(box).toContainText("Learned");
    await expect(box).not.toContainText("must-learn");
    await expect(box).toContainText(new RegExp(`${musts.length} of \\d+ solved`));
});

test("every bit of a register is as wide as the others, and the arrow stands clear of its instruction", async ({ page }) => {
    for (const width of [1440, 390]) {
        await page.setViewportSize({ width, height: 900 });
        await page.goto("/security/lessons/keygen");
        await page.getByRole("button", { name: "Step forward" }).click();
        const [bits, gaps] = await page.locator(".hx-bits").first().evaluate((e) => {
            const r = [...e.children].map((x) => x.getBoundingClientRect());
            return [r.map((x) => x.width), r.slice(1).map((x, i) => x.left - r[i]!.right)];
        });
        expect(Math.max(...bits) - Math.min(...bits), `${width}`).toBeLessThan(0.1);
        // the bytes stand apart
        for (const i of [7, 15, 23]) expect(gaps[i]!).toBeGreaterThan(gaps[0]! + 1.5);
        const clear = await page.locator(".asm .nx").evaluate((e) => {
            const s = getComputedStyle(e, "::before");
            const text = document.createRange();
            const walk = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
            let n = walk.nextNode()!;
            while (!n.textContent!.trim()) n = walk.nextNode()!;
            const skip = n.textContent!.search(/\S/);
            text.setStart(n, skip);
            text.setEnd(n, skip + 1);
            return text.getBoundingClientRect().left - e.getBoundingClientRect().left - parseFloat(s.left) - parseFloat(s.width);
        });
        expect(clear, `${width}`).toBeGreaterThan(6);
    }
});

test("a message says what happened before it names the challenge, and the next one is named under its label", async ({ page }) => {
    await clear(page, "t-hex");
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/c/t-hex");
    await page.locator(".hx-act").getByRole("button", { name: "Mark solved" }).click();
    await expect(told(page, "Solved", "Hex editors: see the bytes")).toBeVisible();
    const next = page.locator(".hx-act .hx-onto");
    await expect(next).toContainText("Next");
    const [label, all] = await next.evaluate((e) => [e.querySelector("small")!.getBoundingClientRect().height, e.querySelector("span")!.getBoundingClientRect().height]);
    expect(all).toBeGreaterThan(label * 1.7);
    await page.waitForTimeout(600); // a second press this soon would count as a double click
    await page.locator(".hx-act").getByRole("button", { name: "Mark unsolved" }).click();
    await expect(told(page, "Marked unsolved", "Hex editors: see the bytes")).toBeVisible();
    await clear(page, "t-hex");
});

test("a topic's count and its arrow share a line when the name takes two", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security/skills");
    const row = page.locator(".hx-sks h2 button", { hasText: "Crackmes and keygens" });
    await expect(row).toBeVisible();
    const off = await row.evaluate((e) => {
        const mid = (x: Element) => x.getBoundingClientRect().top + x.getBoundingClientRect().height / 2;
        return Math.abs(mid(e.querySelector("small")!) - mid(e.querySelector("svg")!));
    });
    expect(off).toBeLessThan(2);
});

test("a skill's exercises go from the easiest up over the whole page, with what is around it beside the reading", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    for (const id of ["set-site", "pwn-heap", "cr-classic"]) {
        await page.goto(`/security/skills/${id}?show=all`);
        await expect(page.locator(".hx-exh h2")).toContainText("from the easiest up");
        const hard = await page.locator(".hx-steps").first().locator(".hx-b").evaluateAll((l) => l.map((e) => parseInt(e.textContent!.trim().slice(-1), 16)));
        expect(hard.length).toBeGreaterThan(20);
        expect(hard, id).toEqual([...hard].sort((a, b) => a - b));
        expect((await page.locator(".hx-steps").first().boundingBox())!.width, id).toBeGreaterThan(1380);
    }
    await page.goto("/security/skills/pwn-heap");
    const around = page.locator(".hx-ks");
    expect((await around.boundingBox())!.y).toBeLessThan((await page.locator(".hx-steps").boundingBox())!.y);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect.poll(async () => (await around.boundingBox())!.y > (await page.locator(".hx-steps").boundingBox())!.y).toBe(true);
});

test("Ctrl K answers a short word with the things that have it, not with words it is inside of", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator("[data-b]").first()).toBeVisible();
    const first = async (q: string) => {
        await page.keyboard.press("Control+k");
        await page.getByRole("dialog", { name: "Search" }).getByRole("textbox").fill(q);
        const top = page.locator(".pk-opt.hd-sel .hd-lab");
        await expect(top).toBeVisible();
        const said = await page.locator(".pk-body [role=option] .hd-lab").allTextContents();
        await page.keyboard.press("Escape");
        return said;
    };
    for (const [q, top] of [["rop", "Return-oriented programming"], ["pe", "ELF, PE and Mach-O"], ["uaf", "Use after free"], ["rc4", "CyberDefenders"], ["ram", "CyberDefenders"], ["idor", "Logins and access control"]] as const) {
        const said = await first(q);
        expect(said[0], q).toContain(top);
        expect(said.filter((t) => /Test it properly|Open-source research/.test(t)), q).toEqual([]);
    }
    // a word nothing has is read as the one it was probably meant to be
    expect((await first("stack cnary")).join()).toContain("unlimited subway");
});

test("Ctrl K shows five of a group and then the rest", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator("[data-b]").first()).toBeVisible();
    await page.keyboard.press("Control+k");
    await page.getByRole("dialog", { name: "Search" }).getByRole("textbox").fill("ctf");
    const more = page.getByRole("option", { name: /^\+?\s*Show \d+ more/ });
    await expect(more).toHaveCount(1);
    const n = Number(/Show (\d+)/.exec((await more.textContent())!)![1]);
    const before = await page.locator(".pk-body [role=option]").count();
    for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(page.locator(".pk-body [role=option]")).toHaveCount(before - 1 + n);
    await expect(page.locator(".pk-body [role=option]").nth(5)).toHaveAttribute("aria-selected", "true");
});

test("a row in a list says what its challenge is, also when its difficulty is estimated", async ({ page }) => {
    const o = await guide(page);
    const rough = o.skills.find((k) => k.id === "set-site")!.steps.map((id) => o.groups.flatMap((g) => g.steps).find((s) => s.id === id)!).filter((s) => s.estimated && !s.repeats);
    expect(rough.length).toBeGreaterThan(5);
    await page.goto("/security/skills/set-site?show=all");
    for (const s of rough) await expect(page.locator(`[data-row="${s.id}"]`)).toContainText(s.new.replaceAll("`", ""));
    await expect(page.getByText("Whole sites and contests task")).toHaveCount(0);
});

test("the name of each build stays over its listing once its bar has scrolled away", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const over = () => page.locator(".cnm").evaluateAll((l) => l.map((e) => {
        const r = e.getBoundingClientRect();
        return e.contains(document.elementFromPoint(r.left + 20, r.top + r.height / 2)) ? e.textContent : "";
    }));
    const down = (by: number) => page.evaluate((y) => scrollTo({ top: document.querySelector(".cpane .cout")!.getBoundingClientRect().top + scrollY + y, behavior: "instant" }), by);
    // it takes no room, also among the paragraphs of a lesson
    await page.goto("/security/lessons/asm");
    await expect(page.locator(".cpane .hx-lines").first()).toBeVisible();
    await down(-300);
    expect(await over()).toEqual(["", ""]);
    expect(await page.locator(".cpane").first().evaluate((e) => e.querySelector(".cout")!.getBoundingClientRect().top - e.querySelector(".bar")!.getBoundingClientRect().bottom)).toBe(0);
    await page.goto("/security/c/threechips");
    await expect(page.locator(".cpane .hx-lines").nth(2)).toBeVisible();
    await down(-300);
    expect(await over()).toEqual(["", "", ""]);
    await down(40);
    await expect.poll(over).toEqual(["x64", "x86", "ARM64"]);
    // and under the line to match
    await page.goto("/security/c/hello");
    await page.locator("#cs .cl.s").first().click();
    await down(40);
    await expect.poll(over).toEqual(["-O0", "-O2"]);
    const [line, name] = await Promise.all([page.locator(".hx-cd").boundingBox(), page.locator(".cnm").first().boundingBox()]);
    expect(Math.abs(line!.y + line!.height - name!.y)).toBeLessThan(2);
});

test("a line that is shown has its first instruction in sight in both builds", async ({ page }) => {
    for (const height of [760, 1080])
        for (const line of [10, 12, 13]) {
            await page.setViewportSize({ width: 1440, height });
            await page.goto("/security/c/hello");
            // from the start each time: a line that was shown stays shown
            await page.evaluate(() => localStorage.clear());
            await page.reload();
            await page.locator(`.csrc .cl[data-c="${line}"]`).click();
            await page.locator(".hx-cd").getByRole("button", { name: "Show this line" }).click();
            for (const build of ["#p0", "#p1"]) await expect(page.locator(`${build} .cl.hot`).first(), `line ${line}, ${build} at ${height}`).toBeInViewport({ ratio: 1 });
        }
});

test("after lines were shown, matching them again comes before marking the challenge", async ({ page }) => {
    await clear(page, "hello");
    await page.goto("/security/c/hello");
    await page.locator('.csrc .cl[data-c="8"]').click();
    const said = page.locator(".hx-cd");
    for (let i = 0; i < 6; i++) {
        await said.getByRole("button", { name: "Show this line" }).click();
        if (i < 5) await said.getByRole("button", { name: "Next line" }).click();
    }
    const again = said.getByRole("button", { name: "Match them again" });
    const mark = said.getByRole("button", { name: "Mark done" });
    await expect(again).toHaveClass("hx-btn cag");
    await expect(mark).toHaveClass(/hx-quiet/);
    // one name for the mark wherever it can be made
    await expect(page.getByRole("button", { name: "Mark done" })).toHaveCount(2);
    await mark.click();
    await expect(page.locator(".k-tt")).toContainText(/Done\s*C01/);
    await page.locator(".k-tact").last().click();
    await again.click();
    await page.locator('.csrc .cl[data-c="8"]').click();
    for (let i = 0; i < 6; i++) {
        const line = await page.locator('.csrc .cl[aria-selected="true"]').getAttribute("data-c");
        await page.locator(`#p0 .cl[data-c="${line}"]`).first().click();
        if (i < 5) await said.getByRole("button", { name: "Next line" }).click();
    }
    await expect(said).toContainText("You matched 6 of 6 lines.");
    await expect(again).toHaveClass("hx-lk");
    await expect(mark).not.toHaveClass(/hx-quiet/);
});

test("a lesson that does not exist never reads as a failure of anneal", async ({ page }) => {
    // the list comes late, so only the lesson's own answer can say it
    await page.route("**/api/security", async (route) => {
        await new Promise((done) => setTimeout(done, 1500));
        await route.continue().catch(() => undefined);
    });
    await page.goto("/security/lessons/nope");
    await expect(page.locator(".hx-empty")).toBeVisible();
    expect(await page.locator(".hx-empty").innerText()).toContain("There is no lesson called nope");
});

test("every stage has its bar, and a track's topics have their digits", async ({ page }) => {
    await page.goto("/security/tracks/games");
    const tiles = page.locator(".hx-js button");
    await expect(tiles.first()).toBeVisible();
    await expect(tiles.filter({ hasNot: page.locator("i, .ok") })).toHaveCount(0);
    for (const colorScheme of ["dark", "light"] as const) {
        await page.emulateMedia({ colorScheme });
        await page.goto("/security/roles/malware");
        const keys = page.locator(".hx-rt-key li");
        await expect(keys.first()).toBeVisible();
        for (const t of await keys.allInnerTexts()) expect(t).toMatch(/^[0-9A-F]\s*\S.* ?\d+%$/s);
        await expect(page.locator(".hx-rt-mix.big i").first().locator("b").first()).toHaveText((await keys.first().innerText())[0]!);
    }
});

test("the first run of the lock tries a wrong password", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    await page.locator('[data-h="46"]').click();
    for (const k of "4f70656e6564") await page.keyboard.press(k);
    await page.getByRole("button", { name: "Run lock" }).click();
    await expect(page.locator(".hx-out")).toContainText("Opened");
    await expect(page.locator(".hx-out")).toContainText("You changed what it says, not what it decides.");
    await page.getByLabel("Password to try").fill("");
    await page.getByRole("button", { name: "Run lock" }).click();
    await expect(page.locator(".hx-out")).toContainText("usage: lock");
});

test("a language can be searched for by any of its names, and leads to its skill", async ({ page }) => {
    await page.goto("/security/challenges");
    const box = page.getByLabel("Search challenges");
    const first = page.locator("#res .hx-steps .hx-st").first();
    const line = page.locator("#res .hx-code1");
    for (const [typed, says, skill] of [["go", "Go is a language", "Go"], ["golang", "Go is a language", "Go"], [".net", "These are languages", ".NET"], ["c#", "C# is a language", ".NET"], ["vb6", "Visual Basic 6 is a language", "Old Visual Basic"], ["java", "Java is a language", "Android and Java apps"], ["c language", "C is a language", "Assembly to C"]] as const) {
        await box.fill(typed);
        await expect(line.first(), typed).toContainText(says);
        await expect(line.getByRole("link").first(), typed).toHaveText(skill);
        await expect(first, typed).toBeVisible();
    }
    // the dot is a part of the name, and a word alone is not a language
    await box.fill(".net");
    await expect(first).not.toContainText("net0");
    await box.fill("shell");
    await expect(line.first()).not.toContainText("language");
    await box.fill("go");
    await page.getByRole("button", { name: "Show only Go" }).click();
    await expect(page).toHaveURL(/language=Go$/);
    await expect(box).toHaveValue("");
    await expect(page.getByRole("combobox", { name: "Language" })).toHaveValue("Go");
});

test("challenges can be filtered by the language they are written in", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    await page.getByRole("link", { name: "C", exact: true }).click();
    await expect(page).toHaveURL(/\/security\/challenges\?language=C$/);
    const pick = page.getByRole("combobox", { name: "Language" });
    const total = page.locator(".hx-rh [role=status]");
    const n = async () => Number((await total.textContent())!.replace(/\D/g, ""));
    await expect(pick).toHaveValue("C");
    const said = async () => Number((await pick.locator("option:checked").textContent())!.match(/\((.*)\)/)![1]!.replace(/\D/g, ""));
    expect(await said()).toBe(await n());
    await page.getByLabel("Priority").selectOption("must");
    await expect.poll(async () => (await said()) === (await n())).toBe(true);
    await page.getByRole("button", { name: "Remove C", exact: true }).click();
    await expect(pick).toHaveValue("");
    await page.goto("/security/challenges?language=rust");
    await expect(pick).toHaveValue("Rust");
    await page.goto("/security/challenges?language=Klingon");
    await expect(pick).toHaveValue("");
    await expect(page.locator("#res .hx-st").first()).toBeVisible();
});

test("⌘K reads a misspelt word once, for everything of the section", async ({ page }) => {
    await page.goto("/security");
    await expect(page.locator("[data-b]").first()).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    const box = page.getByRole("dialog", { name: "Search" });
    await box.getByLabel("Search").fill("keygne");
    await expect(box).toContainText("Nothing has “keygne”. These are the results for keygen.");
    await expect(box.getByText("SECURITY SKILLS")).toBeVisible();
    await expect(box.locator("mark").first()).toHaveText(/keygen/i);
    await box.getByLabel("Search").fill(".net");
    await expect(box).toContainText(".NET");
    await expect(box).not.toContainText("net0");
    await expect(box).not.toContainText("Nothing has");
});

test("the way to the hex editor puts the keys on its byte", async ({ page }) => {
    await page.goto("/security/c/t-hex");
    await page.getByRole("button", { name: /^Change the bytes here/ }).click();
    await expect(page.locator("#bench [data-h].sel")).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(page.locator("#bench [data-h].sel")).toBeFocused();
    await expect(page.locator("#bench [data-h].sel")).toHaveAttribute("data-h", "47");
});

test("the card on a phone is small while its byte is behind it", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/security");
    for (const i of [20, 60, 110, 150]) {
        await page.locator("[data-b]").nth(i).click();
        const id = (await page.locator("[data-b]").nth(i).getAttribute("data-b"))!;
        for (const name of ["Names", "Digits"]) {
            await page.getByRole("button", { name, exact: true }).evaluate((e: HTMLElement) => e.click());
            for (const by of [0, 90, 90, 90, -200, -200]) {
                await page.evaluate((top) => scrollBy({ top, behavior: "instant" }), by);
                await page.waitForTimeout(by ? 60 : 800);
                const [low, card, small] = await page.evaluate((b) => {
                    const r = document.querySelector(`[data-b="${b}"]`)!.getBoundingClientRect();
                    return [r.top + r.height / 2, document.querySelector(".hx-sheet")!.getBoundingClientRect().top, !!document.querySelector(".hx-sheet .min")] as const;
                }, id);
                expect(small || low < card + 1, `${id}, ${name}, ${by}: ${low} ${card}`).toBe(true);
            }
        }
    }
});

test("from 1200 pixels what to go on with stands beside the name of a track and of a skill", async ({ page }) => {
    for (const path of ["/security/roles/malware", "/security/tracks/crypto", "/security/tracks/lib-rootme", "/security/skills/lang-go"])
        for (const width of [1440, 1200, 1100, 390]) {
            await page.setViewportSize({ width, height: 900 });
            await page.goto(path);
            const card = (await page.locator(".hx-pick").first().boundingBox())!;
            const text = (await page.locator(".hx-sub").first().boundingBox())!;
            expect(card.x > text.x + 300 && card.y < text.y + text.height, `${path} at ${width}`).toBe(width >= 1200);
            expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
            if (path.includes("roles")) expect((await page.locator(".hx-rt-mix.big").boundingBox())!.width).toBeGreaterThan((await page.locator(".hx-rt-how").boundingBox())!.width - 2);
        }
});

test("on a phone the instruction just chosen comes out from behind the count of the others", async ({ browser, baseURL }) => {
    const page = await browser.newPage({ baseURL, viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
    await page.goto("/security/c/hello");
    for (const line of [8, 10]) {
        await page.locator(`.csrc .hx-lines [data-c="${line}"]`).first().tap();
        const row = page.locator(`.cpane .hx-lines[role=listbox] [data-c="${line}"]:visible`).first();
        await expect(row).toBeVisible();
        await page.waitForTimeout(500);
        await row.evaluate((e) => {
            const dock = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dock-h")) || 0;
            scrollBy({ top: e.getBoundingClientRect().bottom - innerHeight + dock + 14, behavior: "instant" });
        });
        await row.tap();
        const more = page.locator(".cmo.dn:visible");
        await expect(more).toHaveText(/more below$/);
        await expect.poll(async () => (await more.boundingBox())!.y - (await row.boundingBox())!.y - (await row.boundingBox())!.height).toBeGreaterThan(0);
    }
    await page.close();
});

test("a link beside the rows is never under the numbers of the stages when the keyboard comes to it", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security/roles/malware");
    const first = page.locator("#stage-0 > div").first().getByRole("link");
    await expect(first.first()).toBeVisible();
    await page.locator("#stage-0").evaluate((e) => scrollTo({ top: e.getBoundingClientRect().bottom + scrollY - 420, behavior: "instant" }));
    await expect(page.locator(".hx-jmp.on")).toBeVisible();
    await first.last().focus();
    for (let i = (await first.count()) - 2; i >= 0; i--) {
        await page.keyboard.press("Shift+Tab");
        await expect(first.nth(i)).toBeFocused();
        const [top, low] = await page.evaluate(() => [document.activeElement!.getBoundingClientRect().top, document.querySelector(".hx-jmp.on")?.getBoundingClientRect().bottom ?? 0]);
        expect(top, `link ${i}`).toBeGreaterThanOrEqual(low!);
    }
});

test("with the server out of reach only the bar at the top says so, until the page gives up", async ({ page }) => {
    await page.route("**/api/security", (r) => r.abort());
    await page.goto("/security");
    await expect(page.locator(".cn-bar")).toBeVisible({ timeout: 15_000 });
    for (let i = 0; i < 20; i++) {
        expect(await page.locator(".hx-slow").count()).toBe(0);
        await page.waitForTimeout(200);
    }
});

test("what a screen reader says of a byte on the map is not what its label has said", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/security");
    await page.locator("[data-b]").nth(3).click();
    await page.keyboard.press("ArrowRight");
    const name = (await page.locator(":focus").getAttribute("aria-label"))!.split(". ")[0]!;
    const said = page.locator("#said");
    await expect(said).toHaveText(/(Must learn|Practice|Optional)\.$/);
    await expect(said).not.toContainText(name);
    await expect(page.locator(".hx-insp [aria-live], .hx-insp [role=status]")).toHaveCount(0);
    await page.locator(".hx-insp").getByRole("button", { name: "Next byte" }).click();
    await expect(said).toContainText((await page.locator(".hx-insp h3").textContent())!);
});

test("the map's key has the colour and the digit of the chosen topic", async ({ page }) => {
    await page.goto("/security?topic=5");
    const key = page.locator(".hx-key2 i").first();
    await expect(key).toHaveText("51");
    expect(await key.evaluate((e) => (e as HTMLElement).style.getPropertyValue("--t"))).toBe("var(--tp5)");
});

test("what opens has a name that is also true when it is open, and a skill page has one right column", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    for (const path of ["/security/lessons/asm", "/security/lessons/memory", "/security/c/hello", "/security/c/t-gdb"]) {
        await page.goto(path);
        await expect(page.locator("summary").first()).toBeAttached();
        expect((await page.locator("summary").allTextContents()).filter((t) => t.startsWith("Show"))).toEqual([]);
    }
    await page.goto("/security/skills/vm-simple");
    const left = async (q: string) => Math.round((await page.locator(q).first().boundingBox())!.x);
    expect(await left(".hx-two > aside h2")).toBe(await left(".hx-way"));
});
