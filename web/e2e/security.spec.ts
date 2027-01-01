import { expect, test, type Page } from "@playwright/test";
import type { SecOverview } from "../src/api";
import { find, guideOf } from "../src/security/model.ts";

// The Security section (docs/SECURITY.md). Progress made here is undone at the end of each test.
const guide = async (page: Page) => (await (await page.request.get("/api/security")).json()) as SecOverview;
const noSideways = async (page: Page) => expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBeLessThanOrEqual(1);
const clear = async (page: Page, id: string) => page.request.put(`/api/security/steps/${id}`, { data: { solved: false, tasks: [], note: "" } });

test("every page opens, fits a phone and a desktop, and logs no error", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    for (const width of [390, 820, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        for (const at of ["", "/path", "/tracks", "/tracks/games", "/challenges", "/lessons", "/lessons/keygen", "/lessons/asm", "/c/t-hex", "/c/hello"]) {
            await page.goto(`/security${at}`);
            await expect(page.locator("main.hx h1")).toBeVisible();
            await noSideways(page);
        }
    }
    expect(errors).toEqual([]);
});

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
    const m = { ...g, solved: new Set<string>(), read: new Set<string>(), passed: new Set<number>() } as Parameters<typeof find>[0];
    expect(g.steps.filter((s) => !find(m, { q: s.title }).slice(0, 8).some((x) => x.title === s.title)).map((s) => s.title)).toEqual([]);
    expect(find(m, { q: "63" }).filter((s) => s.topic === 6 && s.difficulty === 3).length).toBe(g.steps.filter((s) => s.topic === 6 && s.difficulty === 3).length);
    expect(find(m, { q: "6" }).every((s) => s.topic === 6)).toBe(true);
    expect(find(m, { q: "level 3 must learn" }).some((s) => s.group.number === 3)).toBe(true);
    expect(find(m, { q: "rootme" })[0]!.title).toMatch(/^Root-Me/);
    expect(find(m, { q: "stack 0" })[0]!.title).toMatch(/Stack Zero/);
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
    await clear(page, "phx345");
    await page.goto("/security/path?level=3");
    await page.locator("#level-3").getByRole("link", { name: /Phoenix/ }).first().click();
    const url = page.url();
    await page.getByPlaceholder(/What the check does/).fill("offset 72");
    await expect(page.getByText("Saved", { exact: true })).toBeVisible();
    await page.reload();
    await expect(page.getByPlaceholder(/What the check does/)).toHaveValue("offset 72");
    await expect(page.getByRole("link", { name: "Back to the path" }).or(page.getByRole("link", { name: /^Level 3/ }))).toBeVisible();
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
    await expect(bench.locator(".hx-out")).toContainText("You changed bytes since this run");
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
    await expect(bench.locator("#p1")).toContainText("Compile sends the C on the left and these flags to Compiler Explorer, a public website.");
    expect(sent).toEqual([]);
    await bench.locator("#p1").getByRole("button", { name: "Compile", exact: true }).click();
    await expect(bench.locator("#p1")).toContainText("Compiled live with x64 msvc");
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ compiler: "vc_v19_latest_x64", flags: "/O2 /GS-" });
});

test("the whole path solved ends it, and nothing breaks", async ({ page }) => {
    const o = await guide(page);
    const solved = Object.fromEntries(o.groups.filter((g) => g.kind !== "contest").flatMap((g) => g.steps.map((s) => [s.id, "2027-01-01T00:00:00Z"])));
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
        fail = false;
        await page.getByRole("button", { name: "Try again" }).click();
        await expect(page.locator("main.hx h1")).toBeVisible();
    }
});
