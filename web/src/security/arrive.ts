// Where the keyboard is after a page of the section has turned into the next: on the new page's name, and after Back on the link that
// was followed, so the list goes on from there.
import { useRouter, useRouterState } from "@tanstack/react-router";
import { useEffect, useRef, type MouseEvent, type RefObject } from "react";

/** The link last followed from a page, by the page's address. */
const followed = new Map<string, string>();
/** The page shown last, null before the first. */
let here: string | null = null;
let back = false;

const address = () => location.pathname + location.search;

/** What was opened from this page before. From the map's panel that is its byte, or the block that it is in. */
function opened(main: HTMLElement): HTMLElement | undefined {
    const to = followed.get(address());
    return to ? [...main.querySelectorAll<HTMLElement>(to)].find((e) => e.offsetParent) : undefined;
}

/** For the page's `main`: moves the focus there on arrival, and returns what notes the links that are followed. */
export function useArrival(main: RefObject<HTMLElement | null>) {
    const { history } = useRouter();
    const path = useRouterState({ select: (s) => s.resolvedLocation?.pathname });
    const due = useRef(false);
    useEffect(
        () =>
            history.subscribe(({ action }) => {
                // a page that corrects its own address is still the same visit
                if (action.type !== "REPLACE") back = action.type !== "PUSH";
            }),
        [history],
    );
    useEffect(() => {
        if (!path) return;
        due.current ||= here !== null && here !== path;
        here = path;
    }, [path]);
    // the name can come after the page, with its data
    useEffect(() => {
        if (!due.current) return;
        const at = document.activeElement;
        // the page has put the focus somewhere itself
        if (at && at !== document.body) return void (due.current = false);
        const e = (back && opened(main.current!)) || main.current!.querySelector<HTMLElement>("h1:not([role=status] *)");
        if (!e) return;
        if (e.tagName === "H1") e.tabIndex = -1;
        e.focus({ preventScroll: true });
        due.current = false;
    });
    return (e: MouseEvent) => {
        const a = (e.target as Element).closest("a");
        const href = a?.getAttribute("href");
        if (!a || !href) return;
        const id = CSS.escape(href.split("/").at(-1)!);
        followed.set(address(), a.closest(".hx-insp,.hx-sheet") ? `[data-b="${id}"],[data-at="${id}"]` : `a[href="${CSS.escape(href)}"]`);
    };
}
