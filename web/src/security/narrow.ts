import { useSyncExternalStore } from "react";

/** Whether the window is at most this wide, as the stylesheet's own breakpoints ask it. */
export function useNarrow(width: number): boolean {
    const query = `(max-width:${width}px)`;
    return useSyncExternalStore(
        (on) => {
            const q = matchMedia(query);
            q.addEventListener("change", on);
            return () => q.removeEventListener("change", on);
        },
        () => matchMedia(query).matches,
    );
}
