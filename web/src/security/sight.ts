// What of the page can be seen: between the header and the dock.
import { calm } from "./morph";

/** The first and the last line of the window that nothing covers. */
export function sight(): [number, number] {
    const css = getComputedStyle(document.documentElement);
    const px = (name: string) => parseFloat(css.getPropertyValue(name)) || 0;
    return [px("--hdr-h"), innerHeight - px("--dock-h")];
}

export const scrollPage = (by: number) => Math.abs(by) > 1 && scrollBy({ top: by, behavior: calm() ? "instant" : "smooth" });
