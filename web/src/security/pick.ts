// "Pick one for me": what it chose from and gave last, so the next pick is another one. It lives as long as the tab.
const KEY = "anneal.security.pick";
/** What the choice was narrowed to: what suits the level reached, a difficulty that was asked for, or nothing because all are solved. */
export type Why = "level" | "asked" | "solved";
let last: { from: string[]; ids: string[]; why?: Why; set?: string } = (() => {
    try {
        return JSON.parse(sessionStorage.getItem(KEY) ?? "null") as typeof last | null;
    } catch {
        return null;
    }
})() ?? { from: [], ids: [] };

/** One of these at random. The same one comes again only when every other has been. `set`: the results it stands for, in words. */
export function pick(from: string[], why?: Why, set?: string): string {
    const ids = last.ids.filter((id) => from.includes(id));
    const seen = from.every((id) => ids.includes(id)) ? ids.slice(-1).filter(() => from.length > 1) : ids;
    const left = from.filter((id) => !seen.includes(id));
    const id = left[Math.floor(Math.random() * left.length)]!;
    last = { from, ids: [...seen, id], why, set };
    try {
        sessionStorage.setItem(KEY, JSON.stringify(last));
    } catch {
        // storage can be refused; after a reload the same one may then come again
    }
    return id;
}

/** What the next pick can be from, if this challenge is the one picked last: the rest of what it was chosen from, and after that `all`. */
export function others(id: string, all: string[]): string[] | null {
    if (last.ids.at(-1) !== id || all.length < 2) return null;
    return last.from.some((x) => !last.ids.includes(x)) ? last.from : all;
}

/** Why this challenge, and from what, if it is the one picked last. */
export const whyPicked = (id: string): { why?: Why; set?: string } => (last.ids.at(-1) === id ? last : {});
