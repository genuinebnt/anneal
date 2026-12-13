# Vim tutor content

- `CURRICULUM.md`: every track, section and lesson, and the rules (Vim and LazyVim kept apart, where each
  lesson runs, stars, practice ratio).
- `tracks/<track>/_track.toml`, `tracks/<track>/<section>/_section.toml`, then one TOML file per lesson.
- `profiles/mine.json`: the owner's LazyVim keys, read out of their real Neovim. Refresh it after changing the
  config:

      DUMP_OUT=/tmp/maps.json nvim --headless -c "luafile tools/vim/dump_keys.lua"
      python3 tools/vim/key_profile.py /tmp/maps.json content/vim/profiles/mine.json

## A lesson

```toml
id = "vim-basics/17"
title = "Change a word"
kind = "learn"            # learn | practice | golf | test | tip
new_keys = ["c", "cw", "cc"]
guided = 5                # reps that show the keys; the rest do not
why = "What the keys do and why they matter, in two or three sentences."
config_note = "Only when the owner's config changes one of these keys."
stars = false             # optional: the lesson is practised but not starred against par

[[rep]]
goal = "Change `tmp` on line 2 to `sum`."
start = """..."""         # the file at the start
cursor = [2, 13]          # line, column; both start at 1
expect = """..."""        # the file at the end (edit reps)
target = [3, 5]           # or: where the cursor must end (move reps)
par = 'cw "sum" <Esc>'    # the easiest fast route with what has been taught; typed text in double quotes;
                          # a register prefix outside quotes is written \"a (e.g. '\"ayy j \"ap')
```

## Files, marks and windows

A rep can run on real files, with marks and windows set up first, and check more than the current buffer. All
these fields are optional; a rep without them runs in an unnamed scratch buffer as above.

```toml
[[rep]]
file = "src/main.rs"              # the current buffer's name; `start` is written there, so % and %:h work
alternate = "src/config.rs"       # the alternate file (#) at the start, for Ctrl-^
windows = ["split", "normal! gg"] # Ex commands run before the keys, after the cursor is set; the keys start
                                  # in the window they leave current (for split and vsplit, the new one)
start = """..."""
cursor = [3, 5]
par = "mM 'C `M"
# checks, besides expect and target (which are about the starting buffer and the final cursor):
end_file = "src/main.rs"          # the file in the window at the end (a netrw listing reports its folder)
end_alternate = "src/config.rs"   # the alternate file at the end
layout = ["row", ["leaf", "leaf"]] # winlayout() at the end: "row"/"col" splits, a leaf is a file name or "leaf"
end_window = 2                    # winnr() at the end
tabs = 2                          # number of tab pages
top_line = 5                      # line('w0'): the first line on screen
equal = true                      # every split shares its space evenly (Ctrl-w =)

[rep.files]                       # other files, written next to `file` and loaded as listed buffers
"src/config.rs" = """..."""

[rep.marks]                       # capital marks name a file; lowercase marks are [line, col] in `file`
C = ["src/config.rs", 3, 5]

[rep.expect_files]                # other files' text at the end (their buffers, written or not)
"src/config.rs" = """..."""
```

`verify.py` writes the files to a fresh folder per rep and runs the rep there. The screen is fixed at 24 rows
(the headless default) and 160 columns, so `H` `M` `L`, `Ctrl-d`, `line('w0')` and window sizes are the same on
every machine. `par_search.py` skips reps that use these fields. The app serves the set-up and the checks with the rep, and the
browser's Neovim runs them the same way.

## Checking

`python3 tools/vim/verify.py [track]` runs every rep in `nvim --clean` (stock behaviour, no config): it types
the par keys and compares the text or the cursor, and fails if a rep ends outside Normal mode. Stock Neovim
keeps the column on `G` and `gg` (`startofline` is off), and the content is written for that.

## What par means

Par is the route that balances easy and fast, using only keys taught so far (`tools/vim/effort.py`):
- **Easy:** each key costs by reach: letters 1.0, digits 1.3, capitals 1.5, `$ ^ % * #` 1.8, pinky keys 1.2,
  their shifted forms 1.7, Ctrl/Alt chords 1.6, Esc 1.5, Enter 1.2, Space 0.8; the same key again straight
  away is a quick tap, 0.6.
- **Fast:** every separate command adds 0.3 for deciding on it; a run of one key (`jjj`) is one decision.
  Counts on word and character motions stop at 5 (nobody counts 25 words at a glance); line counts are read
  off the relative numbers, so they go up to 30.
- A route only replaces par when it is at least 0.5 easier; smaller differences are noise, and both are fine.

`python3 tools/vim/par_search.py [track]` looks for a clearly easier motion route in every rep.

## Practice

Vim Jungle (`tracks/vim-jungle`) and Get there (`tracks/get-there`) are generated, not written by hand:
`tools/vim/generate.py` cuts snippets of real code out of this repository (the globs in `tools/vim/corpus.py`:
the BusTub reference, track solutions, cookbook examples, the crates, the tools, Cargo and CI files,
migrations, docs and the web app; no lock files, nothing that looks like a secret), and a drill per pattern
(`tools/vim/drills.py` for Basics 01-05, `tools/vim/drills2.py` for 06-12, named like the `new_keys` of Vim
Basics: `cw`, `{n}dd`, `ci"`, `f`, `qa`, `:%s`) turns one into a rep: it decides the edit and the text it
leaves, or, for a move, picks a target. The routes come from the same motion search `par_search.py` uses
(`tools/vim/motion_search.lua`), with the keys the level allows, so a par balances easy and fast by
construction. On top of par_search's motions the generator's search (`tools/vim/generate.lua`) proposes typed
searches (`/pat<CR>`, `?pat<CR>`, then `n`; `/pat/e`, `/pat/+2`; the typed text costs its keys), marks set in
the rep (`` `a `` `'a`), and the keys that go back (`''` ``` `` ```, `Ctrl-o`, `g;` `` `. ``, `n` after an
earlier search). A command that is the easy route only beyond a few places (a macro, `:g`, `:%s`, `:norm`,
a Visual block, a register) comes with the plain way as another variant; the cheaper one is par, so a rep
is kept only where the drill's command wins. A rep is kept only if Neovim ends with the drill's text,
the par uses the drill's key, `verify.py`'s runner passes it and `par_search.py` finds no clearly easier
route (par_search skips reps on files, marks or windows, as it does for lessons; verify.py checks them with
its fixtures). Window, buffer and file reps (section 12) run on real files, and their pars are worked out in
the generator: the window or buffer command and the cheapest line jump. Regenerate (about an hour on eight
cores; the output is deterministic for a seed and a state of the repository):

    python3 tools/vim/generate.py levels                       # both tracks, seed 1
    python3 tools/vim/generate.py levels --track get-there --seed 2
    python3 tools/vim/generate.py levels --track vim-jungle --only /11-,/12-04   # just these levels
    python3 tools/vim/verify.py vim-jungle && python3 tools/vim/par_search.py vim-jungle
    python3 tools/vim/verify.py get-there && python3 tools/vim/par_search.py get-there

A level is a lesson file with `kind = "practice"` and these fields:

```toml
id = "vim-jungle/03-02"
title = "Blocked: cw · c3w · cc · C"
phase = "blocked"         # blocked | serial | mixed | ghost
requires = ["vim-basics/14", "vim-basics/17", "vim-basics/20", "vim-basics/21"]   # it opens when these pass
drills = ["cw", "c{n}w", "cc", "C"]
keys = ["i", "Esc", "h", ...]   # every key Basics has taught by the last lesson in `requires`; pars use only these
ghost_per_key = 0.192     # the ghost types the par at this many seconds a key
ghost_pause = 0.58        # after this long to think
seed = 1234

[[rep]]
drill = "cw"              # the pattern this rep practises
source = "courses/bustub/reference/src/buffer/lru_k_replacer.rs:40"   # where the snippet comes from
goal = "Rename `path` to `file`."
start = """..."""
cursor = [1, 1]
expect = """..."""        # or target = [line, col] for a move
par = 'k k 5w cw "file" <Esc> j b . j b .'
```

Each Basics section gets blocked levels (four drills a level, each four times in a row), one serial level
(the section's drills in a fixed order), one mixed level (shuffled, about a third of the reps from earlier
sections) and one mixed level against a faster ghost: from 0.2 s a key after 0.6 s on level 1 to 0.12 s a
key and no pause on the last level. Get there levels go by tool (lines, words, the ends of the line, find,
brackets and paragraphs, the word under the cursor, search, the screen, marks, search offsets, anywhere so
far), 20 targets each. Search, screen and mark reps use snippets of up to 40 lines. CURRICULUM.md lists the
levels per section and the keys no drill covers.

Power Jungle (`tracks/power-jungle`, practice for Vim Power) is generated by `tools/vim/power_jungle.py` in the same
level format (blocked, serial, mixed, against the ghost), from the same corpus. Its drills are about one key each (`23j`,
`d4j`, `<C-f>`, `z<CR>`, `gd`, `gi`, `` `[ ``), so the par is fixed by the drill instead of searched; the script keeps a rep
only when Neovim's outcome means what the goal says (`gd` lands on the line that declares the name), then `verify.py` and
`par_search.py` check it like any other. Add a drill for every Vim Power lesson that adds keys, then regenerate:

    python3 tools/vim/power_jungle.py [--only 01-,02-03] [--seed N]
    python3 tools/vim/verify.py power-jungle && python3 tools/vim/par_search.py power-jungle

Fresh reps for infinite practice come from the same generator:

    python3 tools/vim/generate.py reps --drill cw --drill dd --drill f --upto vim-basics/26 \
        --count 10 --seed 42 --weights cw=3,dd=1,f=2
    python3 tools/vim/generate.py drills    # every drill: name, title, kind, lessons, section

`reps` prints a JSON list of checked reps in the format above (without `_` fields), for the drills given
that the lessons up to `--upto` unlock; `--weights` draws a drill more often (the app passes higher weights
for the keys a learner is slow or wrong on, Keybr-style), and `--seed` makes the list repeatable. It needs
`nvim` on the PATH and takes from half a second a rep (Basics 01-05) to several seconds (long snippets, all
of Basics), so the app should keep a small pool per drill and
refill it in the background (or port the drills and the search; the browser engine cannot run the search,
but it can serve reps that were checked here).

## In the app

The Vim area (`/vim`) shows a track only when its `_track.toml` says `published = true` (the default is false;
`ANNEAL_VIM_DRAFTS=1` on the API shows the others too). A practice track (`kind = "practice"` in `_track.toml`)
is shown as a map of levels (the fields under "Practice"); the ghost types at the level's `ghost_per_key` after
`ghost_pause` (0.2 and 0.6 s when a lesson has none), and a level opens when the lessons in `requires` pass.

Drills run on real Neovim in the browser: the same Neovim compiled to WebAssembly (`tools/nvim-wasm/build.sh`,
built and cached by CI and served from `web/public/nvim`), a fresh one for every rep (the next boots while a rep runs,
so nothing of one rep reaches the next). A rep is set up by `web/src/vim/neovim/rep.lua`, the module
`tools/vim/run_reps.lua` runs for the checker (files, marks,
windows; a rep whose result depends on the screen's size runs on the checker's 24 by 160 screen) and is done when
what `verify.py` checks holds. `node tools/vim/verify_engine.mjs` (CI's "Vim drills on the browser's Neovim") types
every published rep's par into that engine in a headless Chrome and fails on any rep that ends differently;
`--native` also compares every field with a native `nvim --clean`. Only `verify = false` reps are shown as reps to do
in your own Neovim, not scored. Rep and lesson results, per-key averages and key reviews are stored by rep and lesson id
(migration 0026), so keep ids stable.
