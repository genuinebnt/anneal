// One page turns into the next: the byte that was pressed becomes the big opcode of its challenge (styles/security.css, `hx-vt`).

export const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
export const canMorph = () => "startViewTransition" in document && !calm();

let off = 0;
/** Called as a link is followed. `from` is where to look for the byte. */
export function morph(from?: Element | null) {
    if (!canMorph()) return;
    const root = document.documentElement;
    root.classList.add("hx-vt");
    clearTimeout(off);
    off = window.setTimeout(() => root.classList.remove("hx-vt"), 900);
    // between two challenges the opcode is already there, and a name may be used once
    const byte = document.querySelector(".hx-opc") ? null : from?.querySelector<HTMLElement>(".hx-op>b,.hx-b,b");
    if (byte) byte.style.viewTransitionName = "op";
}
