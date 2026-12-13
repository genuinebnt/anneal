import { expect, test, type Page } from "@playwright/test";
import { parKeys } from "../src/vim/par.ts";

// The Vim tutor (pages/vim). The API runs with ANNEAL_VIM_DRAFTS=1 (ci.yml), so Vim Basics is served before it is published.
// The tests share one database, so they read the state they find (a lesson may already be done) rather than assume it.

const noSideScroll = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);

type Rep = { id: string; goal: string; par: string; verify: boolean };

/** Types a par route the way a person would, key by key, once the rep's editor (Neovim, set up for the rep) has the
 *  keyboard. */
async function typePar(page: Page, par: string) {
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    const named: Record<string, string> = { "<Esc>": "Escape", "<CR>": "Enter", "<BS>": "Backspace", "<Tab>": "Tab", "<Space>": " ", "<lt>": "<" };
    for (const k of parKeys(par)) {
        // no faster than a quick typist (the server refuses reps typed faster than a person can)
        await page.waitForTimeout(25);
        const chord = /^<C-(.)>$/.exec(k);
        if (named[k]) await page.keyboard.press(named[k]);
        else if (chord) await page.keyboard.press(`Control+${chord[1]}`);
        else await page.keyboard.type(k);
    }
}

test("the Vim area: its tab in the header, the tracks home and a track card", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto("/vim");
    await expect(page.locator(".hd-areas a.on")).toHaveAttribute("aria-label", "Vim");
    await expect(page.locator(".hd-tabs a")).toHaveText(["Tracks", "Infinite practice", "Speed tests", "Stats"]);
    await expect(page.locator(".hd-tabs .hd-later")).toHaveCount(0);
    await expect(page.getByRole("heading", { level: 1 })).toContainText("Learn Vim by hand");
    const card = page.locator('a.vm-trk[href="/vim/vim-basics"]');
    await expect(card).toBeVisible();
    await expect(page.locator(".vm-lead")).toBeVisible();
    await expect(page.locator(".vm-step").first()).toContainText(/review/i);
    expect(await noSideScroll(page)).toBe(0);
    await card.click();
    await expect(page).toHaveURL(/\/vim\/vim-basics/);
    for (const w of [390, 1280]) {
        await page.setViewportSize({ width: w, height: 900 });
        await page.goto("/vim");
        await expect(card).toBeVisible();
        expect(await noSideScroll(page), `no side scroll at ${w}`).toBe(0);
    }
    expect(errors).toEqual([]);
});

test("a track page: sections, lesson tiles with kind and keys, locks, the kind filter and the section test", async ({ page }) => {
    await page.goto("/vim/vim-basics");
    await expect(page.locator(".vm-navbox li")).not.toHaveCount(0);
    await expect(page.locator(".vm-hero h1")).toHaveText(/\.$/);
    const tiles = page.locator(".vm-ltile");
    expect(await tiles.count()).toBeGreaterThan(3);
    // lesson 1 is open (or done); some later lesson is locked until the ones before it are passed, unless every one is done
    const o = await (await page.request.get("/api/vim")).json();
    const lessons = o.tracks.find((t: { id: string }) => t.id === "vim-basics").sections.flatMap((s: { lessons: unknown[] }) => s.lessons);
    expect(["open", "done"]).toContain(lessons[0].state);
    await page.goto("/vim/vim-basics?s=01");
    await expect(page.locator(".vm-navbox li.on")).toContainText("Moving around");
    await expect(tiles.first()).toContainText("Modes, and how to leave them");
    await expect(tiles.first().locator(".vm-kind")).toHaveText("Learn");
    await expect(tiles.first().locator(".vm-kc").first()).toHaveText("i");
    if (lessons[1].state === "locked") await expect(tiles.nth(1)).toContainText("after lesson 01");
    await page.locator(".vm-chips button", { hasText: "Test" }).click();
    await expect(tiles).toHaveCount(1);
    await expect(tiles.first().locator(".vm-kind")).toHaveText("Test");
    await expect(page.locator(".vm-skip")).toContainText("Section test: skip ahead");
    await page.setViewportSize({ width: 390, height: 900 });
    expect(await noSideScroll(page)).toBe(0);
});

test("a drill: typing each rep's par finishes it, the sheet slides up, and the result shows the stars", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/01")).json();
    const reps: Rep[] = view.lesson.reps;
    await page.goto("/vim/vim-basics/01");
    // focus mode: no app header
    await expect(page.locator(".hdr")).toHaveCount(0);
    await expect(page.locator(".vm-dots i")).toHaveCount(reps.length);
    await expect(page.locator(".vm-kb")).toBeVisible(); // the first reps are guided
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]")).toBeVisible();
    for (const [i, rep] of reps.entries()) {
        await expect(page.locator(".vm-goal p").first()).toHaveText(rep.goal.replaceAll("`", ""));
        if (!rep.verify) {
            await page.keyboard.press("Enter");
            continue;
        }
        await typePar(page, rep.par);
        const sheet = page.getByTestId("vim-sheet");
        await expect(sheet).toBeVisible();
        await expect(sheet).toContainText(`Par is ${parKeys(rep.par).length}`);
        if (i === 0) {
            // the keys counted are the keys typed
            await expect(page.getByTestId("vim-count")).toContainText(`${parKeys(rep.par).length} keys`);
            await expect(sheet.locator(".vm-split")).toBeVisible();
            // a part of the time bar shows its label whole or not at all; the tooltip always has it
            const parts = await sheet.locator(".vm-split > span").evaluateAll((spans) =>
                spans.map((s) => {
                    const b = s.querySelector("b")!;
                    const pad = parseFloat(getComputedStyle(s).paddingLeft) + parseFloat(getComputedStyle(s).paddingRight);
                    return { shown: getComputedStyle(b).visibility === "visible", whole: b.offsetWidth + pad <= s.clientWidth + 0.5, title: s.title === b.textContent };
                }),
            );
            expect(parts).toHaveLength(3);
            for (const p of parts) expect(p.title && (!p.shown || p.whole)).toBe(true);
        }
        await page.keyboard.press("Enter");
    }
    const result = page.getByTestId("vim-result");
    await expect(result).toBeVisible();
    await expect(result.locator(".vm-res-hero h1")).toHaveText("Modes, and how to leave them, done.");
    await expect(result.locator(".vm-res-hero .vm-st.on")).not.toHaveCount(0);
    await expect(result.locator(".vm-ladder .got").first()).toContainText("every rep done");
    await expect(result.locator(".vm-tbl tbody tr")).toHaveCount(reps.length);
    await expect(result.getByRole("link", { name: /Next: lesson 02/ })).toBeVisible();
    // the run is stored: lesson 1 is done, lesson 2 open
    const o = await (await page.request.get("/api/vim")).json();
    const lessons = o.tracks.find((t: { id: string }) => t.id === "vim-basics").sections[0].lessons;
    expect(lessons[0].state).toBe("done");
    expect(lessons[0].best.stars).toBeGreaterThanOrEqual(1);
    expect(lessons[1].state).not.toBe("locked");
});

test("a rep over par shows a shorter way; F5 restarts it and, with strict habits, arrow keys do not move the cursor", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/02")).json();
    test.skip(view.state === "locked", "lesson 2 opens once lesson 1 is passed");
    const before = await (await page.request.get("/api/settings")).json();
    await page.request.put("/api/settings/vim", { data: { ...before.vim, block_arrows: true, habits_lessons: "strict" } });
    try {
        await overPar(page, view.lesson.reps[0]);
    } finally {
        await page.request.put("/api/settings/vim", { data: before.vim });
    }
});

async function overPar(page: Page, rep: Rep) {
    await page.goto("/vim/vim-basics/02");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]")).toBeVisible();
    await page.keyboard.press("ArrowDown");
    await expect(page.locator(".vm-sl .stop")).toContainText("1 key stopped");
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    // a key typed, then F5: back to the start with nothing counted
    await page.keyboard.type("l");
    await expect(page.getByTestId("vim-count")).toContainText("1 keys");
    await page.keyboard.press("F5");
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    // two keys that do nothing in Normal mode first, then par: over par
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await typePar(page, rep.par);
    const sheet = page.getByTestId("vim-sheet");
    await expect(sheet).toBeVisible();
    await expect(sheet).toHaveClass(/over/);
    await expect(sheet.locator("h3").nth(1)).toContainText("A shorter way");
    await expect(page.locator(".vm-goal .vm-eb")).toContainText("over par");
}

test("the settings popover: text shared with the editor, drill options, good habits", async ({ page }) => {
    const before = await (await page.request.get("/api/settings")).json();
    try {
        await settingsPopover(page);
    } finally {
        // put them back
        await page.request.put("/api/settings/vim", { data: before.vim });
        await page.request.put("/api/settings/editor", { data: before.editor });
    }
});

async function settingsPopover(page: Page) {
    await page.goto("/vim/vim-basics/01");
    await page.getByRole("button", { name: "Settings and good habits" }).click();
    const pop = page.getByRole("dialog", { name: "Drill settings" });
    await expect(pop).toBeVisible();
    await expect(pop.getByRole("radiogroup", { name: "Font family" }).getByRole("radio")).not.toHaveCount(0);
    await pop.getByRole("group", { name: "Line spacing" }).getByRole("button", { name: "1.8" }).click();
    await pop.getByRole("group", { name: "Sound" }).getByRole("button", { name: "Off" }).click();
    const rel = pop.getByRole("switch", { name: "Relative line numbers" });
    const was = await rel.getAttribute("aria-checked");
    await rel.click();
    await expect(rel).toHaveAttribute("aria-checked", was === "true" ? "false" : "true");
    await expect(pop.getByRole("switch", { name: "Haptics" })).toBeVisible();
    await expect(pop.getByRole("group", { name: "Good habits in lessons" })).toBeVisible();
    await expect.poll(async () => (await (await page.request.get("/api/settings")).json()).editor.line_height).toBe(1.8);
    const s = await (await page.request.get("/api/settings")).json();
    expect(s.vim.sound).toBe("off");
    // Escape closes it
    await page.keyboard.press("Escape");
    await expect(pop).toHaveCount(0);
}

test("infinite practice draws reps from passed lessons, counts a rep at par, and stops into a summary", async ({ page }) => {
    const pool = await (await page.request.get("/api/vim/practice")).json();
    test.skip(pool.reps.length === 0, "practice needs a passed lesson");
    await page.goto("/vim/practice");
    await expect(page.locator(".hd-areas")).toHaveCount(0);
    await expect(page.getByRole("group", { name: "Mode" }).getByRole("button")).toHaveText(["Endless", /Sprint 2:00/]);
    const flat = (t: string) => t.replaceAll("`", "").replace(/\s+/g, " ").trim();
    const goal = flat(await page.locator(".vm-goal p").first().innerText());
    const rep = pool.reps.find((r: Rep) => flat(r.goal) === goal) as Rep;
    expect(rep, goal).toBeTruthy();
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]")).toBeVisible();
    await typePar(page, rep.par);
    await expect(page.getByTestId("vim-flash")).toContainText("at par");
    await expect(page.getByTestId("vim-session").locator(".vm-stat").first()).toContainText("1");
    await page.keyboard.press("F9");
    await expect(page.locator(".vm-res-hero h1")).toContainText("1 reps, 100% at par.");
});

test("stats: the day streak, the charts and every lesson's stars", async ({ page }) => {
    await page.goto("/vim/stats");
    await expect(page.locator(".hd-tabs a.on")).toHaveText("Stats");
    await expect(page.locator(".vm-stats h1")).toContainText("in a row");
    await expect(page.locator(".vm-panel h2", { hasText: "Speed" })).toBeVisible();
    await expect(page.locator(".vm-lstars a").first()).toContainText("Modes, and how to leave them");
    expect(await noSideScroll(page)).toBe(0);
});

/** Passes the Vim Basics lessons in order up to the last of `ids`, by sending each browser rep at par and finishing the run,
 *  as playing them would (the e2e database only). */
async function pass(page: Page, ids: string[]) {
    const o = await (await page.request.get("/api/vim")).json();
    const order: { id: string; state: string }[] = o.tracks.find((t: { id: string }) => t.id === "vim-basics").sections.flatMap((s: { lessons: unknown[] }) => s.lessons);
    const last = Math.max(...ids.map((id) => order.findIndex((l) => l.id === id)));
    for (const l of order.slice(0, last + 1)) {
        if (l.state === "done") continue;
        const view = await (await page.request.get(`/api/vim/lessons/${l.id}`)).json();
        const run = `e2e-${l.id}-${Date.now()}`;
        for (const r of view.lesson.reps as Rep[]) {
            if (!r.verify) continue;
            const keys = parKeys(r.par).length;
            const res = await page.request.post("/api/vim/reps", { data: { rep_id: r.id, run_key: run, source: "lesson", done: true, keys, effort: 0, ms: Math.max(2000, keys * 100), typed: [] } });
            expect(res.ok(), r.id).toBe(true);
        }
        const done = await (await page.request.post("/api/vim/runs", { data: { run_key: run, lesson_id: l.id } })).json();
        expect(done.completed, l.id).toBe(true);
    }
}

/** Plays every rep of a level in the drill page and returns the result. */
async function playLevel(page: Page, track: string, n: string, { source = true } = {}) {
    const view = await (await page.request.get(`/api/vim/lessons/${track}/${n}`)).json();
    const reps: (Rep & { drill: string; source: string })[] = view.lesson.reps;
    await page.goto(`/vim/${track}/${n}`);
    await expect(page.locator(".vm-dots i")).toHaveCount(reps.length);
    for (const rep of reps) {
        await expect(page.locator(".vm-goal p").first()).toHaveText(rep.goal.replaceAll("`", ""));
        if (!rep.verify) {
            await page.keyboard.press("Enter");
            continue;
        }
        // the buffer line names the file the snippet was cut from
        if (source) await expect(page.locator(".vm-bl span.on")).toHaveText(rep.source.replace(/:\d+$/, "").split("/").pop()!);
        await typePar(page, rep.par);
        await expect(page.getByTestId("vim-sheet")).toBeVisible();
        await page.keyboard.press("Enter");
    }
    const result = page.getByTestId("vim-result");
    await expect(result).toBeVisible();
    return { view, result };
}

test("Vim Jungle: a map of levels that open with the Basics lessons they use, and a level played to the end", async ({ page }) => {
    const o = await (await page.request.get("/api/vim")).json();
    const jungle = o.tracks.find((t: { id: string }) => t.id === "vim-jungle");
    test.skip(!jungle, "Vim Jungle is not served");
    const first = jungle.sections[0].lessons[0];
    await page.goto("/vim/vim-jungle");
    await expect(page.locator(".vm-jhero h1")).toHaveText("Vim Jungle.");
    await expect(page.locator(".vm-phase")).toHaveCount(4);
    await expect(page.locator(".vm-lvl")).toHaveCount(jungle.lessons);
    await expect(page.locator(".vm-lvl").first().locator(".vm-ex")).toHaveCount(first.reps);
    if (first.state === "locked") await expect(page.locator(".vm-lvl").first()).toContainText("opens with lesson");
    expect(await noSideScroll(page)).toBe(0);
    // the lessons a level requires open it
    const view = await (await page.request.get(`/api/vim/lessons/${first.id}`)).json();
    await pass(page, view.lesson.requires);
    await page.goto("/vim/vim-jungle");
    await expect(page.locator(".vm-lvl").first()).not.toHaveClass(/locked/);
    const { result } = await playLevel(page, "vim-jungle", first.n);
    await expect(result.locator(".vm-res-hero h1")).toContainText(first.title);
    await expect(result.getByRole("button", { name: `Retry level ${first.n}` })).toBeVisible();
    // the map shows the stars of every exercise played
    await page.goto("/vim/vim-jungle");
    await expect(page.locator(".vm-lvl").first().locator(".vm-ex.s1, .vm-ex.s2, .vm-ex.s3, .vm-ex.s4, .vm-ex.s5")).not.toHaveCount(0);
    await page.setViewportSize({ width: 390, height: 900 });
    expect(await noSideScroll(page)).toBe(0);
});

test("Get there: navigation levels with a target to land on, played to the end", async ({ page }) => {
    const o = await (await page.request.get("/api/vim")).json();
    const there = o.tracks.find((t: { id: string }) => t.id === "get-there");
    test.skip(!there, "Get there is not served");
    const first = there.sections[0].lessons[0];
    const view = await (await page.request.get(`/api/vim/lessons/${first.id}`)).json();
    await pass(page, view.lesson.requires);
    await page.goto("/vim/get-there");
    await expect(page.locator(".vm-jhero h1")).toHaveText("Get there.");
    await expect(page.locator(".vm-lvl").first()).not.toHaveClass(/locked/);
    await page.goto(`/vim/get-there/${first.n}`);
    // a move rep underlines its target
    await expect(page.locator(".vm-ed .vd-nvim[data-target]")).toHaveCount(1);
    const { result } = await playLevel(page, "get-there", first.n);
    await expect(result.locator(".vm-res-hero h1")).toContainText(`${first.title}, done.`);
});

test("focus mode is one screen: the bars stay in view and the editor scrolls inside", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 600 });
    await page.goto("/vim/vim-basics/01");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollHeight - window.innerHeight)).toBeLessThanOrEqual(0);
    const bar = (await page.locator(".vm-sl").boundingBox())!;
    expect(bar.y + bar.height).toBeLessThanOrEqual(600);
    expect((await page.locator(".vm-dbar").boundingBox())!.y).toBeGreaterThanOrEqual(0);
});

test("trying a rep again from the sheet starts it over, and the guide and info buttons leave the keys with the editor", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/01")).json();
    const rep: Rep = view.lesson.reps[0];
    await page.goto("/vim/vim-basics/01");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]")).toBeVisible();
    // the toggles do not take the keyboard away from the editor
    await page.getByRole("button", { name: "Keyboard guide" }).click();
    await page.getByRole("button", { name: "About this lesson" }).click();
    await typePar(page, rep.par);
    const sheet = page.getByTestId("vim-sheet");
    await expect(sheet).toBeVisible();
    const start = (await page.locator(".vm-ed .vd-text").textContent())!.trim();
    await sheet.getByRole("button", { name: /Try rep 1 again/ }).click();
    await expect(sheet).toHaveCount(0);
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    expect((await page.locator(".vm-ed .vd-text").textContent())!.trim()).not.toBe(start);
    await typePar(page, rep.par);
    await expect(page.getByTestId("vim-sheet")).toBeVisible();
    // F5 on the sheet does the same
    await page.keyboard.press("F5");
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    // closing the settings with Escape gives the keys back to the editor
    await page.getByRole("button", { name: "Settings and good habits" }).click();
    await expect(page.getByRole("dialog", { name: "Drill settings" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
});

test("a locked lesson does not open by its address", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/100")).json();
    test.skip(view.state !== "locked", "lesson 100 is open in this database");
    await page.goto("/vim/vim-basics/100");
    await expect(page.getByTestId("vim-locked")).toContainText("Not open yet");
    await expect(page.locator(".vm-ed")).toHaveCount(0);
});

test("good habits: strict stops an arrow key, coach lets it through and marks it", async ({ page }) => {
    const before = await (await page.request.get("/api/settings")).json();
    try {
        await page.request.put("/api/settings/vim", { data: { ...before.vim, block_arrows: true, habits_lessons: "coach" } });
        await page.goto("/vim/vim-basics/01");
        await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
        await page.keyboard.press("ArrowRight");
        await expect(page.getByTestId("vim-habits")).toContainText("1 slow key let through");
        await expect(page.getByTestId("vim-count")).toContainText("1 keys");
    } finally {
        await page.request.put("/api/settings/vim", { data: before.vim });
    }
});

test("good habits: once counts are learned, the fourth j in a second is stopped, and the switch turns that off", async ({ page }) => {
    const before = await (await page.request.get("/api/settings")).json();
    try {
        await pass(page, ["vim-basics/07"]);
        await page.request.put("/api/settings/vim", { data: { ...before.vim, limit_repeats: true, habits_lessons: "strict" } });
        await openLesson(page, "vim-basics/07");
        for (let i = 0; i < 4; i++) await page.keyboard.press("j");
        const stopped = page.getByTestId("vim-stopped");
        await expect(stopped).toContainText("The 4th j did nothing.");
        await expect(stopped.getByLabel("Faster")).toContainText("4j");
        await expect(page.getByTestId("vim-count")).toContainText("3 keys");
        await expect(page.getByTestId("vim-habits")).toContainText("1 key stopped");
        // the next key takes the sheet away
        await page.keyboard.press("k");
        await expect(stopped).toHaveCount(0);

        await page.request.put("/api/settings/vim", { data: { ...before.vim, limit_repeats: false, habits_lessons: "strict" } });
        await openLesson(page, "vim-basics/07");
        for (let i = 0; i < 4; i++) await page.keyboard.press("j");
        await expect(page.getByTestId("vim-count")).toContainText("4 keys");
        await expect(stopped).toHaveCount(0);
    } finally {
        await page.request.put("/api/settings/vim", { data: before.vim });
    }
});

test("good habits: a slow pattern is named after the rep", async ({ page }) => {
    const before = await (await page.request.get("/api/settings")).json();
    try {
        await page.request.put("/api/settings/vim", { data: { ...before.vim, slow_hints: true, habits_lessons: "coach" } });
        const reps = await openLesson(page, "vim-basics/07");
        const rep = reps[0]!;
        // to the end of the line and append, then back to where the rep starts, and par from there
        await page.keyboard.type("$a");
        await page.keyboard.press("Escape");
        await page.keyboard.type(`${rep.cursor[0]}G${rep.cursor[1]}|`);
        await typePar(page, rep.par);
        await expect(page.getByTestId("vim-sheet").getByTestId("vim-hint")).toContainText("is A");
    } finally {
        await page.request.put("/api/settings/vim", { data: before.vim });
    }
});

test("a speed test: the clock starts with the first key, and only a test that runs its time is recorded", async ({ page }) => {
    await pass(page, ["vim-basics/07"]);
    const taken = async () => (await (await page.request.get("/api/vim/speed")).json()).tests as { minutes: number; edits: number; skipped: number; at_par: number }[];
    const before = (await taken()).length;
    await page.clock.install();
    await page.goto("/vim");
    const drawn = page.waitForResponse((r) => r.url().endsWith("/api/vim/speed") && r.request().method() === "GET");
    await page.getByRole("link", { name: /Speed test/ }).click();
    const reps = (await (await drawn).json()).reps as Rep[];
    await expect(page.locator(".vm-speed h1")).toHaveText("One number: edits a minute.");
    await expect(page.locator(".hd-tabs a.on")).toHaveText("Speed tests");
    await page.getByRole("radio", { name: /1 min/ }).click();
    expect(await noSideScroll(page)).toBe(0);
    await page.getByRole("button", { name: /Start 1:00/ }).click();

    // focus mode: no app header, no ghost, and the clock waits for a key
    await expect(page.locator(".hd-areas")).toHaveCount(0);
    await expect(page.locator(".vm-race")).toHaveCount(0);
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    await page.clock.fastForward(5_000);
    await expect(page.getByTestId("vim-clock")).toHaveText("1:00");
    await typePar(page, reps[0]!.par);
    await expect(page.locator(".vm-goal .vm-eb")).toHaveText("Rep 2");
    await expect(page.getByTestId("vim-edits")).toHaveText("1 edit");
    await page.keyboard.press("F6");
    await expect(page.locator(".vm-goal .vm-eb")).toHaveText("Rep 3");
    await expect(page.getByTestId("vim-edits")).toHaveText("1 edit");

    await page.clock.fastForward(61_000);
    await expect(page.locator(".vm-speed h1")).toHaveText("1.0 edits a minute.");
    await expect(page.locator(".vm-speed-lead")).toContainText("1 edit, 1 of them at par.");
    await expect.poll(async () => (await taken()).length).toBe(before + 1);
    expect((await taken()).at(-1)).toMatchObject({ minutes: 1, edits: 1, at_par: 1, skipped: 1 });

    // another, ended early: shown, not recorded
    const again = page.getByRole("button", { name: /Test again/ });
    await expect(again).toBeEnabled();
    await again.click();
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    await page.keyboard.press("F9");
    await expect(page.locator(".vm-speed-lead")).toContainText("Ended early, so it is not recorded");
    await page.getByRole("button", { name: "Back to Speed tests" }).click();
    await expect(page.getByRole("radio", { name: /1 min/ })).toContainText("best 1.0 · today");
    await page.setViewportSize({ width: 390, height: 800 });
    expect(await noSideScroll(page)).toBe(0);
    expect((await taken()).length).toBe(before + 1);
});

test("a speed test names the reps furthest over par and takes their keys to practice", async ({ page }) => {
    await pass(page, ["vim-basics/07"]);
    const drawn = page.waitForResponse((r) => r.url().endsWith("/api/vim/speed") && r.request().method() === "GET");
    await page.clock.install();
    await page.goto("/vim/speed");
    const rep = ((await (await drawn).json()).reps as (Rep & { keys: string[] })[])[0]!;
    await page.getByRole("button", { name: /Start [135]:00/ }).click();
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    // two keys that leave the cursor where it was, then par
    await page.keyboard.press("l");
    await page.waitForTimeout(100);
    await page.keyboard.press("h");
    await typePar(page, rep.par);
    await expect(page.getByTestId("vim-edits")).toHaveText("1 edit");
    await page.clock.fastForward(181_000);
    await expect(page.locator(".vm-speed h2", { hasText: "Where the keys went" })).toBeVisible();
    await expect(page.locator(".vm-speed .vm-tbl tbody tr")).toHaveCount(1);
    await page.getByRole("link", { name: "Practise these keys" }).click();
    await expect(page).toHaveURL(/\/vim\/practice\?keys=/);
    await expect(page.locator(".vm-goal")).toContainText("from your speed test");
});

test("Underrated Vim: listed under tips, and a tip's reps are drilled to the end", async ({ page }) => {
    await page.goto("/vim");
    const card = page.locator('a.vm-trk[href="/vim/vim-underrated"]');
    await expect(card).toContainText("Tips");
    await expect(card).toContainText("60 lessons · 6 sections");
    // a tips track comes after the teaching tracks, so it is never what "Continue" offers first
    await expect(page.locator(".vm-lead")).not.toContainText("Underrated Vim");
    const { result } = await playLevel(page, "vim-underrated", "01", { source: false });
    await expect(result.getByRole("img", { name: /of 5 stars/ }).first()).toBeVisible();
});

test("F7 plays par as the ghost, mid-rep and from the sheet, and nothing of it is counted", async ({ page }) => {
    const reps = await openLesson(page, "vim-basics/01");
    const watching = page.getByTestId("vim-watching");
    // mid-rep: the ghost types par, then the rep starts again for you
    await page.keyboard.press("F7");
    await expect(watching).toBeVisible();
    await expect(page.getByTestId("vim-count")).toContainText(`${parKeys(reps[0]!.par).length} keys`);
    await expect(page.getByTestId("vim-sheet")).toHaveCount(0);
    await expect(watching).toHaveCount(0);
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    // Esc stops it
    await page.keyboard.press("F7");
    await expect(watching).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(watching).toHaveCount(0);
    // from the sheet: it goes while the ghost plays and comes back after
    await typePar(page, reps[0]!.par);
    const sheet = page.getByTestId("vim-sheet");
    await sheet.getByRole("button", { name: /Watch the ghost/ }).click();
    await expect(sheet).toHaveCount(0);
    await expect(watching).toBeVisible();
    await expect(sheet).toBeVisible();
    await expect(page.locator(".vm-dots i.ok")).toHaveCount(1);
});

test("F7 in infinite practice: the ghost plays, then the rep starts again for you", async ({ page }) => {
    await pass(page, ["vim-basics/01"]);
    await page.goto("/vim/practice");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    const goal = await page.locator(".vm-goal p").first().innerText();
    await page.keyboard.press("F7");
    const watching = page.getByTestId("vim-watching");
    await expect(watching).toBeVisible();
    await expect(watching).toHaveCount(0, { timeout: 20_000 });
    await expect(page.locator(".vm-goal p").first()).toHaveText(goal);
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    await expect(page.getByTestId("vim-session").locator(".v").first()).toHaveText("0");
});

test("the drill runs real Neovim: a rep set up on split windows ends on the layout it checks", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/94")).json();
    const rep = view.lesson.reps[0];
    expect(rep.fixtures.windows).toEqual(["split"]);
    expect(rep.verify).toBe(true);
    await pass(page, ["vim-basics/93"]);
    await page.goto("/vim/vim-basics/94");
    await typePar(page, rep.par);
    const sheet = page.getByTestId("vim-sheet");
    await expect(sheet).toBeVisible();
    await expect(sheet).not.toHaveClass(/over/);
});

test("a rep that depends on the screen's height (Ctrl-d) finishes at par on the checker's 24-row screen", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/45")).json();
    const rep = view.lesson.reps[4];
    expect(rep.id).toBe("vim-basics/45#5");
    expect(rep.screen).toBe(true);
    await pass(page, ["vim-basics/44"]);
    await page.goto("/vim/vim-basics/45");
    // skip to rep 5
    for (let i = 0; i < 4; i++) {
        await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
        await page.keyboard.press("F6");
    }
    await expect(page.locator(".vm-goal p").first()).toHaveText(rep.goal.replaceAll("`", ""));
    await typePar(page, rep.par);
    const sheet = page.getByTestId("vim-sheet");
    await expect(sheet).toBeVisible();
    await expect(sheet).not.toHaveClass(/over/);
    await expect(page.getByTestId("vim-count")).toContainText(`${parKeys(rep.par).length} keys`);
});

/** Opens a lesson's first rep (passing the lessons before it through the API) and waits for its Neovim. */
async function openLesson(page: Page, id: string) {
    const view = await (await page.request.get(`/api/vim/lessons/${id}`)).json();
    if (view.state === "locked") {
        const o = await (await page.request.get("/api/vim")).json();
        const order: { id: string }[] = o.tracks.find((t: { id: string }) => t.id === "vim-basics").sections.flatMap((s: { lessons: unknown[] }) => s.lessons);
        const before = order[order.findIndex((l) => l.id === id) - 1];
        if (before) await pass(page, [before.id]);
    }
    await page.goto(`/vim/${id}`);
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    return (await (await page.request.get(`/api/vim/lessons/${id}`)).json()).lesson.reps as (Rep & { cursor: [number, number]; start: string })[];
}

/** Clicks the cell of a line and column (both from 1) in the drill's Neovim. */
async function clickCell(page: Page, line: number, col: number) {
    const box = page.locator(".vm-ed .vd-nvim");
    const [w, h] = (await box.getAttribute("data-cell"))!.split(",").map(Number);
    const c = (await page.locator(".vm-ed .vd-canvas").boundingBox())!;
    await page.mouse.click(c.x + (4 + col - 0.5) * w!, c.y + (line - 0.5) * h!);
}

test("a click does not leave a rep unfinishable: the coach passes it, and the par still ends the rep", async ({ page }) => {
    const before = await (await page.request.get("/api/settings")).json();
    try {
        await page.request.put("/api/settings/vim", { data: { ...before.vim, block_mouse: true, habits_lessons: "coach" } });
        const reps = await openLesson(page, "vim-basics/03");
        expect(reps[0]!.cursor).toEqual([1, 1]);
        await clickCell(page, 1, 1);
        await expect(page.getByTestId("vim-habits")).toContainText("1 slow key let through");
        await typePar(page, reps[0]!.par);
        await expect(page.getByTestId("vim-sheet")).toBeVisible();
    } finally {
        await page.request.put("/api/settings/vim", { data: before.vim });
    }
});

test("an Alt chord (Meta) in Insert mode does not leave a rep unfinishable", async ({ page }) => {
    const reps = await openLesson(page, "vim-basics/01");
    // Alt-j in Insert mode is Esc then j in Neovim: one key typed, two keys run
    await page.keyboard.press("i");
    await page.keyboard.press("Alt+j");
    await page.keyboard.press("F5");
    await typePar(page, reps[0]!.par);
    await expect(page.getByTestId("vim-sheet")).toBeVisible();
});

test("nothing of a rep reaches the next: a mode, recording, and . start fresh", async ({ page }) => {
    const reps = await openLesson(page, "vim-basics/01");
    const start = reps[0]!.start.replace(/\n$/, "");
    const text = () => page.locator(".vm-ed .vd-text").textContent();
    // Insert mode, then F5: the rep starts in Normal mode, so x deletes
    for (const leftover of [["i"], ["q", "q"], [":", "e", "c"], ["d"], ["v"]]) {
        for (const k of leftover) await page.keyboard.press(k);
        await page.keyboard.press("F5");
        await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
        await expect(page.locator(".vm-ed .vd-nvim")).toHaveAttribute("data-mode", "normal");
        expect(await text(), `after ${leftover.join("")} and F5`).toBe(start);
    }
    // . after the rep before deleted a word: nothing to repeat in a fresh Neovim
    await page.keyboard.press("d");
    await page.keyboard.press("w");
    await expect.poll(text).not.toBe(start);
    await page.keyboard.press("F5");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    await page.keyboard.press(".");
    await page.waitForTimeout(200);
    expect(await text()).toBe(start);
    await typePar(page, reps[0]!.par);
    await expect(page.getByTestId("vim-sheet")).toBeVisible();
});

test(":q in a drill says so and starts the rep again on a fresh Neovim", async ({ page }) => {
    const reps = await openLesson(page, "vim-basics/01");
    for (const k of [":", "q"]) await page.keyboard.press(k);
    await page.keyboard.press("Enter");
    await expect(page.locator(".vm-ed .vd-notice")).toContainText("Neovim quit (:q), so the rep starts again.");
    await expect(page.getByTestId("vim-count")).toContainText("0 keys");
    await typePar(page, reps[0]!.par);
    await expect(page.getByTestId("vim-sheet")).toBeVisible();
});

test("text from an input method (no keydown) is typed into Neovim", async ({ page }) => {
    const reps = await openLesson(page, "vim-basics/01");
    await page.keyboard.press("i");
    await page.keyboard.insertText("mut ");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("vim-sheet")).toBeVisible();
    expect(reps[0]!.par).toBe('i "mut " <Esc>');
});

test("the drill looks like the mockup: one file name, no empty Neovim lines, the command line only in use, the theme at once", async ({ page }) => {
    await openLesson(page, "vim-basics/01");
    // the tab names the file; Neovim's own status line is not shown for one window
    await expect(page.locator(".vm-bl span.on")).toHaveText("main.rs");
    await expect(page.locator(".vm-ed .vd-cmd")).toBeHidden();
    await page.keyboard.press(":");
    await expect(page.locator(".vm-ed .vd-cmd")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator(".vm-ed .vd-cmd")).toBeHidden();
    // the owner's font size, not shrunk
    const size = await page.locator(".vm-win").evaluate((e) => parseFloat(getComputedStyle(e).getPropertyValue("--vd-size")));
    await expect(page.locator(".vm-ed .vd-nvim")).toHaveAttribute("data-font-size", String(size));
    // a theme change repaints the editor at once
    const corner = () => page.locator(".vm-ed .vd-canvas").evaluate((c: HTMLCanvasElement) => [...c.getContext("2d")!.getImageData(c.width - 2, c.height - 2, 1, 1).data].slice(0, 3).join(","));
    const before = await corner();
    const light = await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme.includes("light"));
    await page.evaluate((to) => document.documentElement.setAttribute("data-theme", to), light ? "dark" : "light");
    await expect.poll(corner).not.toBe(before);
});

test("a split-window rep keeps the owner's font size", async ({ page }) => {
    const view = await (await page.request.get("/api/vim/lessons/vim-basics/94")).json();
    await pass(page, ["vim-basics/93"]);
    await page.goto("/vim/vim-basics/94");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    expect(view.lesson.reps[0].fixtures.windows).toEqual(["split"]);
    const size = await page.locator(".vm-win").evaluate((e) => parseFloat(getComputedStyle(e).getPropertyValue("--vd-size")));
    await expect(page.locator(".vm-ed .vd-nvim")).toHaveAttribute("data-font-size", String(size));
});

/** Reddish pixels (the target's undercurl) along the bottom of grid row `row`, columns `from` to `to` (from 0). */
async function redUnder(page: Page, row: number, from: number, to: number) {
    return page.locator(".vm-ed .vd-canvas").evaluate((c: HTMLCanvasElement, [row, from, to]) => {
        const [w, h] = c.closest<HTMLElement>(".vd-nvim")!.dataset.cell!.split(",").map(Number);
        const d = c.width / c.getBoundingClientRect().width;
        const x = Math.floor(from * w! * d);
        const px = c.getContext("2d")!.getImageData(x, Math.floor((row + 1) * h! * d - 6 * d), Math.ceil((to + 1) * w! * d) - x, Math.ceil(6 * d)).data;
        let n = 0;
        for (let i = 0; i < px.length; i += 4) if (px[i]! > px[i + 1]! + 60 && px[i]! > px[i + 2]! + 60) n++;
        return n;
    }, [row, from, to]);
}

test("the target is marked only in the current window, not in another window on the same file", async ({ page }) => {
    await pass(page, ["vim-basics/93"]);
    await page.goto("/vim/vim-basics/94");
    await expect(page.locator(".vm-ed .vd-nvim[data-ready]:focus-within")).toHaveCount(1);
    // two stacked windows, the cursor on the target (line 2, the a at column 5): move it off so the mark shows
    await page.keyboard.press("k");
    await expect(page.locator(".vm-ed .vd-nvim")).toHaveAttribute("data-mode", "normal");
    await expect.poll(() => redUnder(page, 1, 8, 8)).toBeGreaterThan(0);
    // side by side: the left window shows the same file, without the mark; the right one, current, keeps it
    await page.keyboard.press("Control+w");
    await page.keyboard.press("Shift+L");
    const cols = Number((await page.locator(".vm-ed .vd-nvim").getAttribute("data-grid"))!.split("x")[0]);
    await expect.poll(() => redUnder(page, 1, Math.floor(cols / 2) + 1, cols - 1)).toBeGreaterThan(0);
    expect(await redUnder(page, 1, 0, Math.floor(cols / 2) - 2)).toBe(0);
});

test("without cross-origin isolation the drill says what it needs instead of failing", async ({ page }) => {
    await page.route("**/vim/vim-basics/01", async (route) => {
        const res = await route.fetch();
        const headers = { ...res.headers() };
        delete headers["cross-origin-opener-policy"];
        delete headers["cross-origin-embedder-policy"];
        await route.fulfill({ response: res, headers });
    });
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto("/vim/vim-basics/01");
    await expect(page.locator(".vm-ed .vd-error")).toContainText("Open anneal in Chrome, Edge or Firefox for the drills.");
    await page.keyboard.press("F5");
    await page.waitForTimeout(300);
    expect(errors).toEqual([]);
});
