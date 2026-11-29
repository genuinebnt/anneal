# System design writing style: what Hello Interview does, what we do, the rules

**Sources.** I fetched the server-rendered HTML of 19 Hello Interview pages and parsed the article body
(paragraphs, list items, headings, callouts, figures, graded-solution accordions) with `scripts/hi_parse.py`.
Eleven were complete: core concepts caching, sharding, consistent hashing and CAP; deep dives Kafka, Redis and
Elasticsearch; the delivery framework; and the Bitly, Ticketmaster and WhatsApp breakdowns. The patterns pages
(scaling reads, contention, real-time updates, long-running tasks) and db-indexing are paywalled, so for those I used only their
heading outlines. Ours: `concepts/caching.toml`, `scaling-reads.toml` and `kafka.toml` (lede plus `sections[].body`)
and `problems/ticketmaster.toml` (`steps[].reference`), parsed with `scripts/ours_parse.py`. Both feed `scripts/stats.py`.
Sentence stats use prose paragraphs only (not lists, tables, code or captions).

## 1. Measurements

| Metric | HI median of 11 [range] | HI caching | HI Kafka | HI Ticketm. | Our caching | Our scaling-reads | Our Kafka | Our Ticketm. drill |
|---|---|---|---|---|---|---|---|---|
| Words (text, code included) | [1,440-7,462] | 3,147 | 4,809 | 7,462 | 2,546 | 2,239 | 1,636 | 1,174 |
| Words/sentence, median | 16 [13-18] | 13 | 16 | 18 | 15.5 | 12.5 | 17.5 | 7* |
| Words/sentence, p90 | 27 [21-30] | 21 | 27 | 30 | **33** | 21 | **36** | 28 |
| Sentences over 30 words | 6% [0-9] | 0% | 6% | 9% | **15%** | 2% | **15%** | 3% |
| Sentences/paragraph, median / p90 / max | 2 / 4 / 6 | 2 / 4 / 5 | 3 / 5 / 6 | 2 / 4 / 8 | 2 / 3 / 4 | 3 / 4 / 6 | 2 / 4 / 4 | 1 / 3 / 4 |
| Words/paragraph, median / p90 | 37 / 69 | 28 / 48 | 45 / 88 | 46 / 82 | 33 / 58 | 35 / 58 | 44 / 71 | 12 / 45 |
| Words per list item, median | 14 | 11 | 55 | 22 | 20 | 16 | 19 | 17 |
| Words: prose / list / table / code (%) | 80 / 19 / **0** / 2 | 93 / 7 / 0 / 0 | 69 / 26 / 0 / 6 | 63 / 36 / 0 / 1 | 46 / 34 / 14 / 4 | 39 / 20 / **37** / 2 | 61 / 24 / 13 / 0 | 30 / 26 / 27 / 18 |
| Words inside callouts | 9% [4-24] | 8% | 10% | 10% | 3% | 10% | 4% | 0% |
| Headings h2 / h3 / h4 | | 6 / 17 / 0 | 4 / 7 / 2 | 5 / 17 / 0 | 10 / 0 / 0 | 10 / 0 / 0 | 8 / 0 / 0 | 5 / 0 / 0 |
| Words between headings, median / p90 | 169 / 381 | 128 / 211 | 169 / 934 | 238 / 582 | 207 / 383 | 204 / 269 | 181 / 263 | 172 / 351 |
| Mean words per heading | | 3.1 | 3.5 | 6.5 | 4.2 | 3.6 | 3.1 | 2.0 |
| Question headings | 0 in concept pages | 0/23 | 0/13 | 6/22 | 0/10 | 0/10 | 0/8 | 0/5 |
| Bold spans per 1,000 words | 4.6 [2-16] | 5.4 | 6.4 | 5.2 | **23** | **17** | **29** | **32** |
| Paragraphs or items that open in bold | 13% [2-34] | 11% | 21% | 19% | **58%** | 39% | 44% | 47% |
| Figures per 1,000 words | 1.5 [0.8-4.0] | 2.9 | 1.9 | 1.3 | 0.8 | 0.5 | 1.2 | 0 |
| Callouts per 1,000 words | 1.5 [0.9-4.4] | 1.9 | 1.5 | 1.6 | 1.2 | 1.8 | 0.6 | 0 |
| "you / your" per 1,000 words | 20 [10-64] | 23 | 21 | 16 | **1.4** | 4.5 | **1.4** | 0 |
| "we / let's / our" per 1,000 words | 16 [6-33] | 6 | 16 | 16 | 0 | 0.8 | 0 | 0 |
| Questions per 100 sentences | 2.4 [1.4-6.5] | 3.9 | 3.0 | 2.4 | 1.5 | 3.0 | 0 | 0 |
| Sections that open with a table or label | 0 | 0 | 0 | 0 | 2/10 | 2/10 | 2/8 | 3/5 |
| Graded options (bad / good / great) | breakdowns only | | | 1 / 4 / 7 | none | none | none | none (one Option/Verdict table) |

\* The drill's prose is mostly label fragments ("Functional:", "Browse (…):"), which pulls the median down.
HI figure captions: median 2 words, max 5. HI uses no HTML tables on any of the 11 pages.

**What the numbers say.** Our sentence median is in their range, but the long sentences are not. On caching and Kafka,
one sentence in seven runs past 30 words, mostly semicolon chains loaded with config names and version notes. We
bold 4 to 6 times as often and start half our paragraphs with a bold label. That label does a heading's job, because
we never use `###`. Tables carry 13 to 37% of our words, and several sections open straight into one. We almost
never address the reader. They write "you" about 20 times per 1,000 words and "we" about 16 times.

**How their pages are built (observed).**
- *Concept page:* 2 to 5 short intro paragraphs (53 to 154 words). They name the interview moment and the pain, with a
  number (a 50 ms disk read against 1 ms from memory), then say what the page covers. One h2 per decision area
  (where, which pattern, eviction, problems), one h3 per option. The page ends with a section on bringing the
  topic up in an interview (when, then how), then a Conclusion of 2 or 3 paragraphs. Those give a one-line definition, "raise it when…, walk through…", and the most common over-use mistake.
- *Pattern page (outline only):* The Problem, then The Solution (h3 per approach, simplest first), then When to Use in
  Interviews (signals, scenarios, when not to), then Common Deep Dives (h3s written as the interviewer's question, in
  quotes), then Conclusion.
- *Breakdown:* follows the delivery framework. Deep dives are numbered question headings. Each offers 2 to 4 accordions
  labelled "Bad / Good / Great Solution: <name>", each split into **Approach** (60 to 320 words) and **Challenges** (30 to 370 words).
  The bad option is presented as what many candidates propose, so it is plausible rather than a straw man. Several
  options can be Great. The page ends with "What is Expected at Each Level?", which has Mid-level, Senior and Staff+ subsections.
  Each gives a breadth/depth split (80/20, 60/40, 40/60), who drives the interview, what gets probed, and a "bar for
  this problem" paragraph naming which tier of which deep dive is enough.
- *Option subsection, in order:* a definition sentence ("X evicts the item…"), then a "How it works:" list of 3 short
  steps, then a figure, then a cost sentence ("The downside is…", "The trade-off is…"), then a verdict ("Use this when…") or a tip callout.
- *Section openers:* an option opens with a definition. A group of options opens with a framing claim that names the
  tension (the caching page opens one with "Not all caching works the same way."). An interview section opens with advice
  (don't jump straight to X). No section opens with a list, table or callout.
- *Figures:* 51 of 71 come right after a paragraph that ends in a full stop, and 9 after a colon ("How it works:"). So the
  figure follows the text that sets it up, its caption is just the concept's name, and an interpreting paragraph follows.
- *Callouts:* tip is the most common (interview advice, often opening "In interviews, …"), warning marks a named candidate
  mistake, and info holds nuance or terminology. Each is 1 to 3 sentences.
- *Voice:* second person, plus a first-person interviewer ("the mistake I see most…"), and "we" while building
  the design. It is chatty in places (emoji, "Sweet", "Ok, that was a lot"). **Don't copy that part.**

## 2. Style guide (checkable rules)

1. **Sentence length.** Aim for a median of 14 to 18 words. No sentence over 35 words, and at most 1 in 20 over 30. Use at most one semicolon per sentence. If a sentence needs a second one, split it.
2. **Paragraph length.** 1 to 4 sentences and no more than 70 words. One idea per paragraph.
3. **Words between headings.** Aim for 80 to 250, with 400 as the maximum (code not counted). A TOML section whose body runs past 400 words gets `###` subheadings.
4. **Heading depth.** The TOML `heading` is the h2. Give each option, mechanism or failure mode its own `###`, and use `####` only inside a long deep dive. Headings are 2 to 5 words and name the thing ("Write-through"). Don't use a bold label at the start of a paragraph in place of a heading. In drills, phrase each deep dive as the interviewer's question, ending in "?".
5. **Open every section with a sentence.** The first block under any heading is a full prose sentence, never a table, list, code block, callout, `:::steps` or "Label:" fragment. An option opens with a definition of 20 words or fewer ("X is…" or "X does…"). A group opens with one claim that names the tension.
6. **Every option in a concept page, in order:** definition, then mechanism, then cost, then verdict. The mechanism is a numbered "How it works" list (3 to 5 items, each 15 words or fewer) or a figure. The cost is a sentence that starts "The cost is…" or "It breaks when…" and names a concrete failure. The verdict starts "Use it when…". No option is missing its cost sentence.
7. **Graded options in drills.** Each deep dive presents 2 to 4 options under `###` headings such as "Bad: hold a row lock while the user pays" or "Good: status and expiry, swept by a cron job". Each one has **Approach** (2 to 4 sentences, 120 words or fewer) and then **Challenges** (1 to 3 sentences, 80 words or fewer, naming the input that breaks it). Bad is the plausible first answer, not a straw man. A Great option still lists its challenges. An Option/Verdict table may follow as a recap, but it never replaces the graded options.
8. **Lists.** Use a list only for 3 or more parallel items, or for steps that happen in order (numbered). Each item carries one idea in 25 words or fewer, and lists nest at most one level deep. If an item needs two sentences, it belongs in prose.
9. **Tables.** Use a table only to compare 3 or more rows on the same 2 or more attributes, or to hold numbers or config values. Cells are 12 words or fewer. One sentence before the table says what to read from it, and one after states the conclusion. Tables hold no more than 20% of a page's words.
10. **Bold.** No more than 8 bold spans per 1,000 words. Bold a term only where it is defined, or the Bad/Good/Great label. Never bold for emphasis mid-sentence. No more than 15% of paragraphs open in bold.
11. **Diagrams.** A concept page has at least 1 figure per 1,000 words. Set `after` so the figure lands after the paragraph or "How it works" list that describes it, never before the text introduces it. The caption names what it shows in 15 words or fewer. The next paragraph says what to notice.
12. **Callouts.** Use 1 or 2 per 1,000 words, each 1 to 3 sentences and 60 words or fewer. Never place two in a row, and never make one the first block of a section. The types:
    `[!INTERVIEW]` what to say, or what the interviewer will probe. `[!WARNING]` one named, common mistake.
    `[!TIP]` a default or rule of thumb. `[!NOTE]` nuance or terminology. `[!ASIDE]` production or history detail you don't need in order to answer.
13. **Voice.** Address the reader as "you", 10 to 30 times per 1,000 words. Use "we" while walking through a design. Write in the active voice and present tense. Use at most one rhetorical question per section, and only when the next sentence answers it.
14. **Numbers, not adjectives.** Every "fast", "slow", "large" or "hot" carries a number with a unit ("a Redis hit costs under 1 ms; a Postgres read about 10 ms").
15. **Keep trivia out of running prose.** Running prose names at most 2 config keys per sentence. Version history (KIP numbers, release versions, changed defaults) and notes on how a figure was checked go in a table or a `:::deeper` block.
16. **Parentheses.** At most one parenthetical per sentence, 8 words or fewer. A longer aside becomes its own sentence.
17. **Page opening.** The lede plus the first section's intro come to 150 words or fewer. They cover when this comes up in an interview, the pain with a number, and the page's scope.
18. **"In the interview" section** (every concept page) has four parts:
    - When to raise it: the signal in the requirements, in 1 or 2 sentences.
    - What to say: a numbered list of 6 items or fewer.
    - What gets probed: 1 to 3 interviewer questions in quotes, each answered in 2 sentences or fewer.
    - When not to use it: 1 or 2 sentences.
19. **Level expectations** (every drill, and wherever a concept says "senior"). Write one paragraph each for Mid, Senior and Staff, 2 to 4 sentences each, covering:
    - the breadth/depth balance and who drives;
    - "the bar": which graded option of which deep dive is enough (for example, Mid reaches Good on holds, Senior reaches Great on holds plus one more deep dive, Staff takes 2 or 3 deep dives to Great and raises the on-sale spike unprompted).

    Describe behaviour you can observe, not adjectives ("strong", "deep understanding"). The `level` of each `[[steps.points]]` entry must agree with these paragraphs.
20. **Page ending.** The last section has 3 paragraphs or fewer and 120 words or fewer. It covers the one decision rule, when to raise the topic, and the most common way candidates overuse it. Don't repeat the `summary` bullets, and no sign-off.
21. **`:::steps`** for a race, a failover or a request path with 3 or more actors or steps. Put one sentence before it and a "why it is safe" sentence after it. **`:::deeper`** for anything a candidate never says aloud.
22. **Code** only when the code is the explanation (an atomic SQL update, cache-aside). 20 lines or fewer, with one sentence before it and one after giving its consequence.
23. **Banned filler.** Never write any of these:
    - "it's important to note", "it's worth noting", "note that", "needless to say";
    - "plays a crucial role", "leverage" (write "use"), "robust", "seamless(ly)", "powerful and versatile", "game-changer";
    - "simply" or "just" used to play something down, "basically", "obviously", "of course", "very", "really", "incredibly";
    - "a lot", "a wide variety of", "a number of", "in order to" (write "to"), "at the end of the day";
    - "let's dive in", "dive deep into", "as we saw above", "Congrats!", emoji, "Sweet", "Ok, that was a lot".

## 3. Before and after (from our pages)

**A. Caching, the write-through paragraph.** Breaks rules 1, 4, 6, 10 and 16. One sentence runs 40 words with three
parentheticals, the paragraph opens with a bold label, and it has no verdict.

> *Before:* **Write-through**: the application writes to the cache, and the cache writes to the database synchronously
> before returning. Reads of recently written data are fast and never stale. Writes are slower (users tolerate slow
> writes better than slow reads), a new cache node holds nothing until entries are written again (combine with
> cache-aside for reads), and much of what is written may never be read (add a TTL).

> *After:*
> `### Write-through`
> With write-through, the application writes to the cache, and the cache writes to the database before it returns.
> Reads of recent writes are fast and never stale.
>
> The cost lands on writes: each one waits for two stores. A new cache node starts empty until entries are
> written again, and much of what you write may never be read, so give entries a TTL.
>
> Use it when data is read soon after it is written, and pair it with cache-aside for reads.

**B. Kafka, durability after the settings table.** Breaks rules 1, 14 and 15. A 47-word sentence, four config names
in one paragraph, and the reason ("consistency over availability") left as a fragment.

> *Before:* With 3, `all` and 2, one broker can fail with no loss and writes continue. With two down, the partition
> **rejects writes** (`NotEnoughReplicas`) rather than accept ones it could lose: consistency over availability.
> `acks=1` is faster but loses records the leader acknowledged before followers copied them.
> `unclean.leader.election.enable=true` lets an out-of-date replica lead, trading acknowledged records for
> availability; it is off by default.

> *After:* With these three settings, you can lose one broker without losing a record, and writes continue. Lose a
> second, and the partition refuses writes with `NotEnoughReplicas`. Kafka is choosing consistency here: it would
> rather reject a write than accept one it might lose.
>
> Two settings trade that safety for speed or uptime. With `acks=1`, the leader answers before followers copy the
> record, so a leader crash loses it. With unclean leader election on, an out-of-date replica may take over. It is
> off by default, so leave it off.

**C. Scaling reads, the closing interview callout.** Breaks rules 1, 12 and 19. A 70-word quoted answer and the
level probe are packed into one callout, and the only level named is "senior", described by what it lists rather
than by a bar.

> *Before:* > [!INTERVIEW] "Profile reads are 2,000 times writes. Each is one primary-key lookup. The CDN serves
> public profiles with a one-minute TTL and a purge on edit; Redis takes 95% of the rest; two replicas serve
> misses, with a third so a cache flush doesn't take us down. Follower counts are maintained on write, sharded for
> celebrities." The probe that separates levels: "the cache cluster restarts at peak; what happens?" A senior answer
> gives the cold-start numbers and the plan (stale-if-error, rate-limited refill, coalesced misses).

> *After:*
> > [!INTERVIEW]
> > Open with the ratio and the path: "Profile reads are 2,000 times writes, each a primary-key lookup. The CDN
> > serves public profiles for a minute and is purged on edit. Redis answers 95% of the rest, and replicas take the misses."
>
> Then expect the probe: "the cache cluster restarts at peak; what happens?" A mid-level answer sees that the
> database takes every read. A senior answer works out that load and gives the plan: serve stale on error,
> refill at a limited rate, and coalesce misses for the same key. A staff answer sized a spare replica for this
> before being asked.
