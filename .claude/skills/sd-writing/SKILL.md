---
name: sd-writing
description: Write, rewrite or review System design content (content/sd: concept pages, HLD, API and LLD drills, behavioural stories) to the owner's standard: dense, rich, short sentences, Hello Interview's delivery framework, researched facts. Use before adding or editing any file in content/sd, and when reviewing it.
---

# System design writing

The owner's verdict on the first version: "a lot of gibberish or straight-out too much text with too little information".
The fix is not shorter pages. It is pages where every sentence carries a fact, a number, a rule, a mechanism or a
consequence, set in short sentences and rich elements. `references/style-study.md` has the measurements behind the
rules (11 Hello Interview pages against ours) and three before/after rewrites. Format: `docs/SYSTEM_DESIGN.md`.

Also read, for your role: the installed `system-design` skill (wondelai) for the design method; `curriculum-review` and
`mentor-teaching` (this repo) for review and for how the owner learns.

## Never break (data and owner rules)

- Concept checks are keyed by index (`check:<concept>:<n>`): never remove, reorder or change the meaning of a check. Append only.
- Drill steps are keyed by `name`, rubric points by `id`: never rename or remove either. Add new ones with new ids.
- File names are ids: never rename. Keep `group` and `order` unless asked.
- Facts are researched and measured, never invented. Open the official doc, paper or engineering post; cite it in
  `[[sources]]` or prose. Write in anneal's own words; never copy Hello Interview, ByteByteGo or Alex Xu. The System
  Design Primer (CC BY 4.0) may be adapted with credit in `credit`.
- Checks are open (explain, predict, design), never multiple choice.
- `cargo run -q -p anneal-cli -- validate` stays at 0 issues.

## Drill shape: Hello Interview's delivery framework

**HLD** (`kind = "hld"`), steps in this order:
1. `Requirements`: three labelled parts. **Functional** (3-4 "Users can…"), **Non-functional** (each with a number:
   latency p99, availability, consistency, scale), **Below the line** (out of scope, said aloud). A quick estimate only
   where it changes a decision. Each part has at least one rubric point.
2. `Core entities`: the nouns with key fields and relationships.
3. `API`: one `http` block per endpoint, request and response; user identity from the auth header, never the body.
4. `Data flow` (only for pipelines: crawler, video upload, notifications).
5. `High-level design`: built one functional requirement at a time; a request traced through the boxes.
6. `Deep dives`: each tied to a non-functional requirement; the heading is the interviewer's question; 2-4 graded
   options `### Bad: …`, `### Good: …`, `### Great: …`, each with **Approach** (≤120 words) then **Challenges** (≤80 words,
   naming the input that breaks it). Bad is the plausible first answer, not a straw man.
7. Level expectations (in the last step's reference): one paragraph each for Mid, Senior, Staff with the breadth/depth
   split (80/20, 60/40, 40/60), who drives, and the bar ("Senior reaches Great on holds plus one more deep dive").
   Rubric point `level` tags agree with these paragraphs.
Then the app's Compare (mark got it / partly / missed) and spaced Review. Probes are the real follow-ups, with answers.

**API** (`kind = "api"`, about 35 minutes): `Clients and use cases`, `Resources`, `Endpoints`, `Errors and idempotency`,
`Lists and limits`, `Evolution`. Rubric: resources not verbs; correct method semantics; stable cursors; idempotency
keys with scope and expiry; 409/412 and ETags for conflicts; 4xx vs 5xx with a stable error body and request id;
additive evolution; auth scopes; rate limits and their headers.

**LLD** (`kind = "lld"`, about 45 minutes): `Requirements`, `Entities and relationships`, `Class design`,
`Implementation`, `Extensibility`. Class design shows Rust (structs, enums, traits) and names the pattern only where it
fits. Implementation shows the 2-3 methods that carry the rules, with a traced scenario and tests. Extensibility is the
interviewer's follow-up (a new rule, persistence, concurrency) and how the design absorbs it without a rewrite.

## Concept page shape

- Opening (lede plus first intro, ≤150 words): when this comes up in an interview, the pain with a number, the scope.
- One section per decision area; each option as `###` with: definition (≤20 words) → "How it works" (3-5 numbered steps
  or a figure) → cost ("The cost is…" / "It breaks when…", a concrete failure) → verdict ("Use it when…").
- Justify each technique against the simpler alternative and give the revisit point (the scale where the simple
  choice stops working). At least two realistic failure scenarios (stampede, hot partition, backlog, split-brain…) with
  how they are handled.
- An "In the interview" section: when to raise it (the signal), what to say (≤6 numbered items), what gets probed
  (1-3 quoted questions, each answered in ≤2 sentences), when not to use it.
- Ending ≤120 words: the decision rule, when to raise it, the common overuse. No repeat of `summary`.

## Sentences and blocks (measured limits)

1. Median sentence 14-18 words; none over 35; at most 1 in 20 over 30. One semicolon per sentence at most.
2. Paragraphs 1-4 sentences, ≤70 words, one idea.
3. 80-250 words between headings (400 max). Longer sections get `###` subheadings. No bold label standing in for a heading.
4. Every section opens with a prose sentence, never a table, list, code, callout or "Label:" fragment.
5. Lists: 3+ parallel items or ordered steps; items ≤25 words; one nesting level.
6. Tables: 3+ rows compared on 2+ attributes, or numbers/config. Cells ≤12 words. A sentence before (what to read) and after (the conclusion).
7. Bold ≤8 per 1,000 words: only a term where it is defined, or the Bad/Good/Great label.
8. Address the reader as "you"; "we" while building a design. Active voice, present tense.
9. Every "fast", "slow", "large", "hot" has a number and unit.
10. ≤2 config keys per sentence; version history, KIP numbers and "how this was checked" go in a table or `:::deeper`.
11. One parenthetical per sentence, ≤8 words.
12. Banned: "it's important/worth noting", "note that", "crucial", "leverage", "robust", "seamless", "simply"/"just"
    to play down, "basically", "obviously", "of course", "very", "really", "a lot", "a number of", "in order to",
    "let's dive in", "as we saw above", emoji.

## Rich elements (the owner wants them, used with purpose)

- `[!INTERVIEW]` what to say or the probe that separates levels; `[!WARNING]` one named common mistake; `[!TIP]` a
  default or rule of thumb; `[!NOTE]` nuance or terminology; `[!ASIDE]` a real incident or engineering post, sourced.
  1-2 per 1,000 words, 1-3 sentences each, never two in a row, never first in a section.
- At least 1 figure per 1,000 words where a mechanism moves (names in `crates/content/src/sd.rs`); `after` puts it right
  after the text that sets it up; caption ≤15 words; the next sentence says what to notice. A missing figure is a spec
  for the figure agent: name, what animates step by step, labels.
- `:::steps` for a race, failover or request path with 3+ actors; a "why it is safe" sentence after.
- Code only when the code is the explanation, ≤20 lines on the main path, runnable; longer goes in `:::deeper`.
- `:::deeper` for whatever a candidate never says aloud. `$$…$$` for formulas. Margin notes `^[…]` for side facts.

## Reviewing

Score each page 1-5 with evidence on: importance, correctness, trade-offs, interview-readiness, readability (the
limits above), richness, checks. Compare the new version with `git show HEAD:<file>` in both orders; if the orders
disagree, call it a tie. Re-verify any fact an upstream agent added: open its source yourself. State disagreements
plainly. A finding names the file, the line or heading, the rule, and the fix.
