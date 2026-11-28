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
every machine. `par_search.py` skips reps that use these fields.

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

## In the app

The Vim area (`/vim`) shows a track only when its `_track.toml` says `published = true` (the default is false;
`ANNEAL_VIM_DRAFTS=1` on the API shows the others too). A practice track (`kind = "practice"`) holds levels in
the lesson format, with `phase` (`blocked`, `serial`, `mixed`, `ghost`), `ghost_key` and `ghost_pause` (seconds
a key and before the first; 0.2 and 0.6 by default) and `unlock` (the lessons that open the level).

Drills run in the browser's Vim engine (CodeMirror with `@replit/codemirror-vim`, made to behave like stock
Neovim where that is cheap: autoindent, tabs of 8, one undo step a command, `G` and `gg` keep the column, `Y` is
`y$`). `node tools/vim/verify_cm.mjs` types every rep's par into it and writes the reps that end differently from
Neovim to `browser_skip.json`; run it after changing reps. Those reps, the `verify = false` ones and the ones that
set up files, marks or windows are shown as reps to do in your own Neovim, with the goal and the keys, and are
not scored. Rep and lesson results, per-key averages and key reviews are stored by rep and lesson id
(migration 0026), so keep ids stable.
