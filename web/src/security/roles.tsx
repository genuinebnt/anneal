// What the pages show of the tracks by job (docs/SECURITY.md): what one is made of, and the tracks a challenge is in.
import { Link } from "@tanstack/react-router";
import type { CSSProperties } from "react";
import { Bar, PickStep } from "./bits";
import { MARK, done, nextInRole, tone, type Model, type Role, type Step } from "./model";
import type { Trail } from "./trail";

const share = (r: Role, n: number) => Math.round((100 * n) / r.core.length);
/** A topic is its digit in its colour here too: ten of them are too many to tell apart by a colour alone. */
const digit = (t: number) => t.toString(16).toUpperCase();
const AT = "/security/roles/";
/** The list its challenges are walked in. `steps`: what its page shows of it. */
export const trailOf = (r: Role, steps: Step[] = r.steps): Omit<Trail, "steps"> => ({ to: AT + r.id, label: r.name, within: " in this track", ids: steps.map((s) => s.id) });
/** The track a challenge was opened from. */
const roleOf = (m: Model, trail: Trail | null) => m.roles.find((r) => trail?.to === AT + r.id);

/** One strip, as wide for each topic as the track leans on it, and filled as far as that is solved. `big`: with the digit of each topic in it. */
export const Mix = ({ m, r, big }: { m: Model; r: Role; big?: boolean }) => (
    <div className={`hx-rt-mix${big ? " big" : ""}`} role="img" aria-label={r.mix.map(([t, l]) => `${m.topics[t]} ${share(r, l.length)}%`).join(", ")}>
        {r.mix.map(([t, l]) => <i key={t} style={{ ...tone(t), flex: l.length, "--v": done(m, l) / l.length } as CSSProperties} title={`${m.topics[t]}: ${done(m, l)} of ${l.length} solved`}>{big && <b>{digit(t)}</b>}</i>)}
    </div>
);

export const MixKey = ({ m, r, most }: { m: Model; r: Role; most?: number }) => (
    <ul className="hx-rt-key">{r.mix.slice(0, most).map(([t, l]) => <li key={t} style={tone(t)}><i>{digit(t)}</i>{m.topics[t]} <b>{share(r, l.length)}%</b></li>)}</ul>
);

/** Every track by job that holds a challenge, and how far each is. */
export function InRoles({ m, s }: { m: Model; s: Step }) {
    const roles = m.inRoles.get(s.id);
    if (!roles) return null;
    return (
        <section>
            <h2 className="hx-h2">In {roles.length} {roles.length > 1 ? "tracks" : "track"}{roles.length > 1 && <small>{m.solved.has(s.id) ? "ticked in all of them" : "one tick counts in all of them"}</small>}</h2>
            <ul className="hx-rt-in">
                {roles.map((r) => {
                    const mark = r.mark.get(s.id)!;
                    return <li key={r.id}><Link to="/security/roles/$id" params={{ id: r.id }} search={{ step: s.id }}><strong>{r.name}</strong><span className={`hx-pr hx-rt-${mark}`}>{MARK[mark]}</span><Bar value={done(m, r.core)} of={r.core.length} /><small>{done(m, r.core)}/{r.core.length}</small></Link></li>;
                })}
            </ul>
        </section>
    );
}

/** For a challenge that was opened from a track by job: what counts next there. */
export function NextInRole({ m, s, trail }: { m: Model; s: Step; trail: Trail | null }) {
    const r = roleOf(m, trail);
    const next = r && nextInRole(m, r, s);
    return next ? (
        <section className="hx-rt-nxt">
            <h2 className="hx-h2">Next in {r.name}</h2>
            <PickStep s={next} why={m.topics[next.topic]!} />
        </section>
    ) : null;
}
