// Infinite practice: which rep comes next. Like Keybr, it leans on the slowest key: each key keeps a moving average of the
// time a rep that uses it takes (alpha 0.1), the slowest key (or one due for review, or one never practised) is the focus,
// and most reps use it.

export type KeyStat = { ema_ms: number; samples: number };
export type PoolRep = { id: string; keys: string[] };

export const ALPHA = 0.1;
/** How often the next rep uses the focus key. */
export const FOCUS_SHARE = 0.7;
/** How many of the last reps are not drawn again. */
const RECENT = 4;

/** A key's average after a rep that took `ms`. */
export function updated(stat: KeyStat | undefined, ms: number, alpha = ALPHA): KeyStat {
    if (!stat || stat.samples === 0) return { ema_ms: ms, samples: 1 };
    return { ema_ms: stat.ema_ms * (1 - alpha) + ms * alpha, samples: stat.samples + 1 };
}

/** The keys from slowest to fastest, among those the pool uses. A key never practised comes first. */
export function weakest(pool: PoolRep[], stats: Record<string, KeyStat>): string[] {
    const keys = [...new Set(pool.flatMap((r) => r.keys))];
    const ema = (k: string) => (stats[k]?.samples ? stats[k]!.ema_ms : Infinity);
    return keys.sort((a, b) => ema(b) - ema(a) || a.localeCompare(b));
}

/** The key to work on: the first due review the pool can practise, else the slowest. */
export function focusKey(pool: PoolRep[], stats: Record<string, KeyStat>, due: string[]): string | null {
    const used = new Set(pool.flatMap((r) => r.keys));
    return due.find((k) => used.has(k)) ?? weakest(pool, stats)[0] ?? null;
}

/** The next rep: most of the time one that uses the focus key, otherwise any, the slower its keys the likelier. Reps drawn
 *  in the last few turns wait unless nothing else is left. `rand` returns [0, 1). */
export function pick<R extends PoolRep>(pool: R[], stats: Record<string, KeyStat>, due: string[], recent: string[], rand: () => number = Math.random): { rep: R; focus: string | null } | null {
    if (!pool.length) return null;
    const last = new Set(recent.slice(-RECENT));
    const fresh = pool.filter((r) => !last.has(r.id));
    const from = fresh.length ? fresh : pool;
    const focus = focusKey(from, stats, due);
    const withFocus = focus ? from.filter((r) => r.keys.includes(focus)) : [];
    if (withFocus.length && rand() < FOCUS_SHARE) return { rep: withFocus[Math.floor(rand() * withFocus.length)]!, focus };
    const known = Object.values(stats).filter((s) => s.samples > 0);
    const slowest = known.length ? Math.max(...known.map((s) => s.ema_ms)) : 1000;
    const weight = (r: R) => r.keys.reduce((n, k) => n + (stats[k]?.samples ? stats[k]!.ema_ms : slowest), 0) / Math.max(1, r.keys.length);
    const total = from.reduce((n, r) => n + weight(r), 0);
    let at = rand() * total;
    for (const r of from) {
        at -= weight(r);
        if (at <= 0) return { rep: r, focus };
    }
    return { rep: from[from.length - 1]!, focus };
}
