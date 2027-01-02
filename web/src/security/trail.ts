// Where a challenge was opened from. The list stays with it, so its page can lead back to the same place and its Previous and Next
// follow the map, the results or the track it came from. It lives as long as the tab.
import { createContext, useContext } from "react";

export interface Trail {
    /** The address of the page with the list. */
    to: string;
    /** `the map`, `12 results`. */
    label: string;
    /** What Previous and Next say after the word: ` on the map`. */
    within: string;
    ids: string[];
    /** How many challenges were opened since the list, so the back link knows whether it is one page back. */
    steps: number;
}

const KEY = "anneal.security.trail";
let trail: Trail | null = (() => {
    try {
        return JSON.parse(sessionStorage.getItem(KEY) ?? "null") as Trail | null;
    } catch {
        return null;
    }
})();

function keep(t: Trail | null) {
    trail = t;
    try {
        sessionStorage.setItem(KEY, JSON.stringify(t));
    } catch {
        // storage can be refused; the trail then ends with a reload
    }
}

/** The list a page shows, for the challenges opened from it. Null on a page that is not a list. */
export const TrailContext = createContext<Omit<Trail, "steps"> | null>(null);

/** Called when a challenge is opened: from a list, the list is remembered; from another challenge, it is one page further on.
 *  `own`: the list of the page itself, which stands above what it gives to its rows. */
export function useFollow(own?: Omit<Trail, "steps">) {
    const around = useContext(TrailContext);
    const list = own ?? around;
    return (id: string) => {
        if (list) keep({ ...list, steps: 1 });
        else if (trail?.ids.includes(id)) keep({ ...trail, steps: trail.steps + 1 });
        else keep(null);
    };
}

/** The trail that leads to this challenge, if it was opened from a list. */
export const trailTo = (id: string) => (trail?.ids.includes(id) ? trail : null);
export const dropTrail = () => keep(null);
