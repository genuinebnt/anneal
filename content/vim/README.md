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
