import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

// Screenshot tests of the Security section: each view in both themes and on a phone, against the pictures in security-shots.spec.ts-snapshots.
// The guide, the clock and the fonts are fixed (fixtures/security.json, fixtures/fonts), so new challenges don't change a picture, only the design does.
// After a wanted change: pnpm exec playwright test security-shots --update-snapshots=all, and look at every picture before you commit it.
const at = (path: string) => new URL(`fixtures/${path}`, import.meta.url);
const fixed = JSON.parse(readFileSync(at("security.json"), "utf8")) as { overview: object; bench: object; steps: Record<string, object>; lessons: Record<string, object> };
const font = (file: string) => `url(data:font/woff2;base64,${readFileSync(at(`fonts/${file}.woff2`)).toString("base64")}) format("woff2")`;
const FONTS = `@font-face{font-family:"Fira Code";font-weight:300 700;src:${font("fira-code")}}@font-face{font-family:Inter;font-weight:100 900;src:${font("inter")}}@font-face{font-family:"JetBrains Mono";font-weight:100 800;src:${font("jetbrains-mono")}}`;

const VIEWS: [name: string, path: string, ready: string][] = [
    ["map", "", "[data-b]"],
    ["path", "/path?level=2", "#level-2"],
    ["skills", "/skills", "h1"],
    ["skill", "/skills/vm-simple", ".hx-exh"],
    ["write-ups", "/c/xuiuctf-2023-vmwhere1", ".hx-wri"],
    ["tracks", "/tracks", "h1"],
    ["track", "/tracks/games", "h1"],
    ["role", "/roles/malware", ".hx-rt-mix"],
    ["challenges", "/challenges?topic=6", "#res .hx-st"],
    ["lessons", "/lessons", "h1"],
    ["lesson", "/lessons/http", "h2"],
    ["stepper", "/lessons/keygen", ".hx-bench.cpu"],
    ["compiler", "/lessons/asm", ".hx-bench.cmp"],
    ["hex-editor", "/c/t-hex", ".hx-bench"],
    ["challenge", "/c/phx345", "h1"],
];

async function open(page: Page, path: string, ready: string) {
    await page.clock.setFixedTime(new Date("2027-01-01T12:00:00Z"));
    await page.route("https://fonts.googleapis.com/**", (r) => r.fulfill({ contentType: "text/css", body: FONTS }));
    await page.route(/\/api\/security(\/.*)?$/, (r) => {
        const [kind, id] = new URL(r.request().url()).pathname.replace(/^\/api\/security\/?/, "").split("/");
        const json = !kind ? fixed.overview : kind === "bench" ? fixed.bench : kind === "steps" ? fixed.steps[id!] : kind === "lessons" ? fixed.lessons[id!] : undefined;
        return json ? r.fulfill({ json }) : r.fallback();
    });
    await page.goto(`/security${path}`);
    await expect(page.locator(`main.hx ${ready}`).first()).toBeVisible();
    // the top bar and the dock have their own state and their own tests
    await page.addStyleTag({ content: ".hdr, .hd-dock { visibility: hidden !important }" });
    await page.evaluate(() => document.fonts.ready);
}

// a browser that fits letters to whole pixels sets every line a little wider; the default differs between systems
test.use({ launchOptions: [({ launchOptions }, use) => use({ ...launchOptions, args: [...(launchOptions.args ?? []), "--font-render-hinting=none"] }), { scope: "worker" }] });

for (const [size, scheme, width, height] of [["desktop", "dark", 1440, 1300], ["desktop", "light", 1440, 1300], ["phone", "dark", 390, 1700]] as const)
    test.describe(`${size}, ${scheme}`, () => {
        test.use({ viewport: { width, height }, colorScheme: scheme, contextOptions: { reducedMotion: "reduce" }, timezoneId: "Asia/Kolkata", locale: "en-GB" });
        for (const [name, path, ready] of VIEWS)
            test(name, async ({ page }) => {
                await open(page, path, ready);
                const bench = page.locator("main.hx .hx-bench");
                const options = { threshold: 0.3, maxDiffPixelRatio: 0.003 };
                if (ready.includes("hx-bench")) return expect(bench).toHaveScreenshot(`${name}-${size}-${scheme}.png`, options);
                const y = Math.max(0, Math.round((await page.locator("main.hx").boundingBox())!.y));
                await expect(page).toHaveScreenshot(`${name}-${size}-${scheme}.png`, { clip: { x: 0, y, width, height: height - y }, ...options });
            });
    });
