// What of the page can be seen: between the header and the dock.
import { calm } from "./morph";

/** The first and the last line of the window that nothing covers. */
export function sight(): [number, number] {
    const css = getComputedStyle(document.documentElement);
    const px = (name: string) => parseFloat(css.getPropertyValue(name)) || 0;
    return [px("--hdr-h"), innerHeight - px("--dock-h")];
}

/** Moves the page on when a message that has just come up covers the button to the next challenge. */
export function uncover(toast: number): void {
    const said = document.querySelector<HTMLElement>(`[data-toast="${toast}"]`);
    const stack = said?.parentElement?.getBoundingClientRect();
    if (!said || !stack) return;
    const top = stack.bottom - said.offsetHeight;
    for (const e of document.querySelectorAll("[data-next]")) {
        const r = e.getBoundingClientRect();
        if (r.width && r.bottom > top - 8 && r.top < stack.bottom && r.right > stack.left && r.left < stack.right) return void scrollPage(r.bottom - top + 16);
    }
}

export const scrollPage = (by: number) => Math.abs(by) > 1 && scrollBy({ top: by, behavior: calm() ? "instant" : "smooth" });
