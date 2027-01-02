# The Security section

Reverse engineering and infosec as a part of anneal: `/security`, in the header as its own area. Eight levels on a main path, side
tracks, libraries and contest sets (one *step* per challenge), the same challenges again by skill, and lessons beside them. The challenges are mostly on other sites;
anneal holds the order, the explanation, the progress and the benches.

Design: [the approved mockup](https://claude.ai/artifact/Q2aQB2vgjUVaRLiJPUHqrQ). The real pages have moved on from it since
(several design review rounds); where the two differ, the app is right. New screens are drawn first, as everywhere in anneal.

## Pages

| Address | What it is |
| --- | --- |
| `/security` | The map: a hex dump where each byte is a challenge. First digit topic, second digit difficulty. Solved bytes light up |
| `/security/path` | The eight levels, each a walk with the topics taking turns and then what else belongs to the level; the readiness checks between them, what to skip if you already know it |
| `/security/skills`, `/skills/:id` | Every challenge by what it trains: topic, skill, exercises from the easiest up, with what to read and learn first |
| `/security/tracks`, `/tracks/:id` | The tracks by job, then the tracks by subject (with stages from `routes/`), libraries by kind (`SHELVES` in `model.ts`; a new one goes under By topic until it is listed there), contests |
| `/security/roles/:id` | One track by job: what it is made of, its stages, each challenge as core, extra or needed first. `?show=core` leaves the extras out |
| `/security/challenges` | Search and filters. All of it lives in the address |
| `/security/c/:id` | One challenge: tasks, links, hint, papers, write-ups (shut until asked for or solved), its skill, related challenges, notes, next and previous along the list you came from |
| `/security/lessons`, `/lessons/:id` | The lessons |

Three benches are built in (`web/src/security/bench`): a CPU stepper (lesson `keygen`), a hex editor (challenge `t-hex`) and the
compiler bench (lessons `asm` and `defences`, and several challenges). `pages/security/benches.tsx` says which page holds which.

## Content: `content/security`

Loaded and checked by `crates/content/src/security.rs`; `anneal validate` reports what is wrong.

| File | Written by |
| --- | --- |
| `index.toml` (topics, order of groups, skills and roles), `groups/`, `skills/`, `lessons/`, `routes/`, `roles/`, `snippets/` | `tools/security/import.py` from the guide's `site_data.json`. Don't edit by hand, the next import writes over it |
| `path.toml` | By hand: readiness checks, what to skip, which tracks open |
| `bench/compiled.json`, `bench/compilers.toml` | Recorded GCC, Clang and decompiler output; the compilers that can run live |
| `challenges/<step id>/`, `files/<step id>/` | Our own challenges, built in `security-challenges/`. Not loaded yet |

Rules that protect saved progress:

1. Step and lesson ids never change and are never reused. The import stops if one disappears (`content/security/retired.txt` lists
   those that are meant to).
2. Topics keep their order and new ones go at the end, 16 at most: a topic's position is the first digit of its byte.
   A new one needs a colour too: `--tp<position>` in `web/src/styles/security.css`.

To take in a new version of the guide, one command, as often as you like. It checks the content at the end, and with the same guide
it changes nothing:

```sh
python3 tools/security/import.py <site_data.json>
```

How a challenge is placed:

- A step belongs to one group (where it comes from), one skill (what it trains) and at most one level. `path` in `groups/L*.toml` is
  the level's walk, which borrows steps from any group; the level's own steps follow it. On the map a borrowed step stands on the path,
  and is left out of its track's or library's row.
- Skills may be renamed, split or moved by the guide, so nothing is ever saved against a skill id.
- A track by job (`roles/`, "Malware analyst") holds step ids only, in stages. The same step can count in one, be an `extra` in another and
  be missing from a third; progress is saved by step, so solving it ticks it in all of them. It names the original, never a repeat.
  What a track counts (its bar, its mix by topic, "Next") leaves the extras out. The guide builds them from `src/roles.txt`, a list of
  stages with skills and weights; nothing is saved against a role's id.
- `tags` and `writeups` give the answer away: the app shows them only when asked or once the step is solved.
- What the guide hides (surveys, files of other tasks, plain articles) is left out. It may come back later under its old id.
  A group that holds nothing else is left out too, and a text that points at a hidden article links straight to the article.
- `path.toml` names steps to redo: they have to be met at the level the check goes back to, and `anneal validate` says when a new
  version of the guide has moved one.

## Progress

Four new tables (`migrations/0028_security.sql`): `security_steps` (solved, tasks, note), `security_lessons`, `security_checks` and
`security_events`, where rows are only added. Marking something unsolved keeps the event, the tasks and the note. All four are in
the backup file of `/api/export`.

## API

`crates/api/src/security.rs`: `GET /api/security` (everything the lists need, with progress and your notes), `/count`, `/bench`,
`GET` and `PUT /steps/:id` and `/lessons/:id`, `PUT /checks/:level`, `POST /compile`.

`/compile` sends code to [Compiler Explorer](https://godbolt.org), and only when the owner presses Compile. It accepts the compilers in
`compilers.toml`, limits size and flags, and reads `ANNEAL_COMPILER_EXPLORER` for another address (the tests use a stand-in).
Dogbolt has no public API and can't be embedded, so the bench links to it.

## Rules the pages share

- A skill starts at the level of the path that first asks for it (its earliest must-learn there); its own `level` counts only when the path
  never does. Repeats of a task (`repeats`) are listed but not counted, so every count can reach its end.
- Nothing that was just pressed may move: what appears after solving comes after the button, and the write-ups stay shut.
- "What is next" in a topic (`nextAbout`) is the first unsolved must-learn on the path, then practice, then optional; the map's panel, its
  address and "A change of topic" all use it. "Pick one for me" draws from what can be started now (`within`), unless a difficulty is set,
  never offers a challenge whose "Solve first" is still open (`free`), and without filters leaves out repeats, the optional and what needs
  a contest's server (`worth`).
- A page for reading has two widths: everything that is read (`--read`), and the benches, which take the whole column.
- A track counts the same on the map as on its own page: with the steps it borrows.
- The C of the compiler bench stands beside two builds only when its longest line fits there and leaves room for the longest instruction
  of each; otherwise it goes above them. Three builds always go below it, and show whole functions.
- The bench's editor keeps the indent on Enter, has the height a desktop gives it, and always shows the whole line being typed. Until a
  build has become something, the bench says what has to come first, and no line can be picked.
- A skill is "open to you now" when it is under way, when the path's next step trains it, or when what it needs is learned.
- Lists start with the path, as it is walked. Inside a contest the topics follow their digits, inside a library the order of the skills.
- A line chosen in the compiler bench and what it became are in the window together: the lists and the page scroll only as far as that
  needs, never pushing the chosen line under the header, and a count says what is still out of sight (`sight.ts`).
- What an action brought about is said in text beside its button, never on a dimmed button.
- On a phone, what a press brings about is scrolled into sight when it lands below the fold.
- Every difficulty has its own row in the map's strips for libraries and contests.
- Digits to names is one move: every byte in the window goes from its square to its name and back (`turn` in `SecurityMap.tsx`); with less
  motion it is a plain switch. The page stays with the switch, and a card whose byte went out of sight shrinks and leads to it.
- On a phone or tablet the map's card stays open while the arrows move, and shrinks to one line (`small` in `SecurityMap.tsx`) while its byte
  is out of sight. With the card shut the arrows name each byte they come to (`tell`). With a topic chosen the folded corner is on what is next
  of that topic.
- The lessons stand in the order of the topics, with the same digits (`topicOf` in `model.ts`): Setup first, Lectures last.
- The keyboard goes with the page: on a new page it starts at the page's name, and after Back at what was opened (`arrive.ts`).
- The link up of a page ("All tracks") goes one page back when the page was opened from that list, so the list stands where it was left; the
  trail is noted for the whole tab (`watchWays` in `trail.ts`). Opened directly, it goes to the list's top.
- The challenge a page recommends has the map's folded corner in the page's own list (`NextContext`), the path
  included, and the card for it is the same everywhere (`PickStep`).
- In Ctrl K lessons, skills and tracks come before the challenges, of which five are shown and then the link to them all. The five are
  the first rows of that page: both ask `find` in `model.ts`. Among challenges that answer a search equally well the must-learns come
  first, then the easier ones, and `heap0` counts as the word `heap`.
- In Ctrl K a lesson, skill, track or list answers whole words (`away` in `model.ts`): a word of up to three letters has to be a word of
  the name or start one, and a group with only such longer words comes after the groups that have the word itself. Each group shows five
  and a row for the rest.
- What people write for short (`uaf`, `idor`) is in `SHORT` in `model.ts`; the page, Ctrl K and the skills all read it.
- A topic has its full name in headings and a short one on chips (`split` in `model.ts`).
- A track's stages: the tiles mark the stage you are in (`aria-current="step"`), and once they have scrolled away the same stages stand as
  numbers above the title that sticks in the left column (`Numbers` in `SecurityTrack.tsx`), where the mark is the stage in view. They
  never come up over the first title: when that stage is too short for its text to wait under them, they come after it.
- A challenge whose tool can be replaced by a bench on its page offers it beside the tool (`ON_PAGE` in `benches.tsx`), first on a phone.
- A line of C has one colour per program, whatever it is compared with (`linesOf`, `hues`).
- Code the owner wrote in a bench is changed only the way typing changes it, so the browser's undo works, and a cleared version is kept
  until the next edit.
- "Match the lines" (`covered`) never gives an instruction's line away before it is pressed, and counts what was shown apart. After
  lines were shown, matching them again is the filled button. "Show this line" brings its first instruction in every build into sight.
- A challenge with its exercise on its own page is "done", whatever stands in for its full version (`standIn` in `model.ts`, whose list
  `HERE` has to name it).
- What a track by job is made of is shown with the topics' digits, in the bar and under it (`Mix`, `MixKey`).
- The sentence under two builds (`why`) never names a side after something both share; with the optimisation or the canary changed too,
  it says "the left build".
- A page whose own exercise is a bench shows it before the stand-in, and the bench ends with the way on (`Onward`).
- Colours of the topics work outside the section with the class `hx-ink` (the search bar's tiles).
- While lines are matched, the strip that says what to find and how the guess went (`.hx-cd.on`) sticks under the header.
- "N more above" and "N more below" count the rows that cannot be seen, whether the list or the page has scrolled them away (`topOf` and
  `seenOf` in `Lines.tsx`).
- The page has `scroll-padding` for the header and the dock, so a `scroll-margin-top` here leaves the header's height out.
- Topics stand in the order of their digits everywhere, the sections of the skills page included.
- A challenge has one priority everywhere; "Warm-up" and "Repeat" are notes beside it (`notesOf`).
- What a page shows while it loads has the shape of what comes, so nothing moves when it does. Its classes are its own:
  a class the real page uses brings that page's rules to both (`hx-gc`, `hx-bg`).
- A search (`how`, `inText`) puts a word of its own before the start of a word, that before the inside of one, and a title before the rest.
  Up to three letters the inside of a word does not count, unless nothing else is found. The words are marked in the rows, and a row that
  does not show one says which field has it (`because`).
- A language can be searched for by any of its names (`spoken`, `CALLED` in `model.ts`): what is written in it comes first, and its name
  counts only as a whole word. `c` alone is a topic, and a plain word like `shell` is a language only beside the word "language".
  `SKILL_WORDS` are the other words that find a skill about a language.
- In the section, ⌘K corrects a search that finds nothing once (`fixed`) and uses the corrected words for every group of the section.
- The summary of something that opens is a name that is also true when it is open: "Write-ups", "Hint". `html.tsx` turns the guide's
  "Show the answer" into "The answer".
- A byte of the map is announced in `#said`: with the arrows only what its label has not said, with the card's buttons all of it.
- While the bar at the top says that the server can't be reached, `Waiting` does not say that it takes longer.
- Filters stand in the address through `writeFilters`, so a number is not written in quotes; read them with `readFilters`.
- On a phone the filters shut when the keyboard leaves them, and the phone's Back shuts them before it leaves the page (`useBlocker`).
- "Run" in the CPU stepper leaves each sentence its reading time the first time; "Fast" shows only which letter it is at. On a phone its
  buttons stick above the dock with the sentence of the step over them, and a step brings the registers above that bar.
- While a listing is read, the name of its build stays over it (`.cnm`): it waits under the bar and comes out when that has scrolled away.
- When no build compiles, the compiler's message stands once, under the code, and its places lead into the editor.
  Each build keeps its place and shows, dimmed, what last compiled: from the first key typed until there is something new.
- The name over a bench is the exercise's only while it still shows that exercise; else it says what is compared.
- A bench says how much room it will take (`size` in `benches.tsx`), so the page below it stays where it is.
- The ring of a link that stretches over a card is drawn around the card.
- A reload keeps the place (`reload.ts`): the router's own way back runs before the challenges are there. What the address does not say
  (open levels, rows shown) is kept with it. The stage of a track is in its address, as the level is on the path.
- In the code editor the coloured code and the field over it are one sheet, and only the box around them scrolls.
- What a button turned into keeps the keyboard: one button that changes its words, or the focus is handed on.
- Every list says what to open next (`.hx-way`), chosen as its card on the tracks page or the map chooses it.
- A skill's exercises go from the easiest up; equals keep the order of the guide (`once` in `model.ts`).
- A skill is learned by its must-learns, so a challenge page shows those as squares and how many are solved only as a number.
- With a topic chosen the arrow keys on the map stop only at its bytes.
- A contest or library without a route goes from the easiest up inside each part (`shelves` in `model.ts`), a must-learn first among equals,
  and its card names the easiest must-learn that is left. Tracks and routes keep the order the guide gives them.
- A skill's page is one sequence: how far it is, what to learn first, what to read, the exercises; the one to open has a card when it is not the first row.
- The way back from a challenge names it (`?step=`), and the list lands on its row (`landOn`).
- What can't be saved goes back to what the server has (`change` in `data.tsx`), without asking it: there may be no connection.
- A message has what happened as its first line ("Solved", "Not saved") and the challenge's name as the second, because many names hold a
  colon or end in a verb. One that something was not saved goes once it is saved.
- Solving changes the big byte's fill, never its size. What floats over the map stands beside the block it is about, not on it.
- An answer without a sentence of ours (a proxy's 502) is put in words, never shown.
- "Annealing a new version" is only for a 502, 503 or 504 that isn't JSON. The app's own 502, for Compiler Explorer, stays in the bench.
- The Undo of a message takes back all that the message counts.
- What could not be saved is put back and its message has "Try again". The bar on top then doesn't say that nothing is lost (`markUndone`).
- Every request of the section has a time limit (`SOON` in `api.ts`, 15 s to the first byte; the compiler 30 s), so a stalled connection ends in
  the same messages as a lost one. A save that takes over 2 s shows "Saving…" until it is done (`notice`), a slow page has "Try again", and a
  slow compile can be stopped. A compile without an answer says so in the bench only: it is not a lost connection (`others` in `request`).
- A job card whose next step is not of the job's main topic names the first step that is (`aimOf`).
- `level 3`, `must learn`, `solved` and `unsolved` are one term each in a search and join other words (`PHRASES`, `STATES` in `model.ts`).
- A page shows its name and what it is for at once, and the shape of its own content until that comes (`Intro`, `GHOSTS` in `bits.tsx`).
- In the search bar, levels, lists and skills with the words in their name come before challenges and are never cut off.
- "Not yet" puts the steps a check asks for first in their level (`Redo`), with the way back to the check; they stay until another level is asked for.
- On a phone the switch between the builds stays under the header, and the other build opens at the chosen line.
- While the code is edited "Match the lines" waits: its marks are gone and the text says what ends the wait.
- A failure names who failed: no answer, or one without a sentence of ours, is Anneal's; Compiler Explorer's failures come in Anneal's words.
- "Pick one for me" gives every challenge of its set once before one comes again. The way back on the page it opens names
  the results it was picked from (`whyPicked`).
- What was compiled live is kept on the device (`anneal.security.built`, the last six) and shown as compiled earlier.

## Tests

- `crates/api/tests/security.rs` (progress, backup, compile), `crates/content` (content rules), `web/src/security.test.ts` (search, model).
- `web/e2e/security.spec.ts`: every page, the benches, failed loads.
- `web/e2e/security-shots.spec.ts`: screenshots of fifteen views, dark and light on a desktop and dark on a phone. The guide, clock
  and fonts are fixed (`e2e/fixtures/security.json`, `e2e/fixtures/fonts`), so new challenges don't change them. After a wanted design
  change, update them and look at each one before you commit:

  ```sh
  cd web && pnpm exec playwright test security-shots --update-snapshots=all
  ```

Anneal's stylesheets are global. Classes of this section start with `hx-`; a plain name such as `wrap`, `num` or `m` picks up rules
from elsewhere.

## Next, agreed with the owner

One pull request each, new screens drawn first:

1. Loader for our own challenges: files, answer checker, three hints one at a time, walkthrough.
2. Lab setup pages, five-minute drills with spaced return, boss fights, solve journal, browser debugger, same program with many
   faces, smart next pick.
3. Linked panes, hover decoder, byte ignition, zoomable call graph, rename as you go, live stack view, focus mode, command palette,
   level skins.
4. Patch and diff, malware case files, build it then break it, speedruns, tool twins, research trail, season finale.
