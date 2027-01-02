// A note as it is typed, kept on this device until the server has it, so a failed save, a reload or a closed tab loses nothing.

const KEY = "anneal.security.note.";
interface Draft {
    text: string;
    /** What the server had when the typing began. */
    from: string;
}

/** Keeps the text. False when this browser stores nothing. */
export function keepDraft(id: string, text: string, from: string): boolean {
    try {
        localStorage.setItem(KEY + id, JSON.stringify({ text, from } satisfies Draft));
        return true;
    } catch {
        return false;
    }
}

/** The server has this text: nothing is left to keep, unless more was typed since. */
export function dropDraft(id: string, text: string) {
    try {
        if ((JSON.parse(localStorage.getItem(KEY + id) ?? "null") as Draft | null)?.text === text) localStorage.removeItem(KEY + id);
    } catch {
        // nothing was kept
    }
}

/** What to show for a note: the unsaved text if there is one. When the note also changed on the server since, both are shown. */
export function withDraft(saved: string, draft: Draft | null): string {
    if (!draft || draft.text === saved) return saved;
    if (draft.from === saved || !saved || draft.text.startsWith(saved)) return draft.text;
    return saved.startsWith(draft.text) ? saved : `${saved}\n\n${draft.text}`;
}

export function noteOf(id: string, saved: string): string {
    try {
        return withDraft(saved, JSON.parse(localStorage.getItem(KEY + id) ?? "null") as Draft | null);
    } catch {
        return saved;
    }
}
