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

[[rep]]
goal = "Change `tmp` on line 2 to `sum`."
start = """..."""         # the file at the start
cursor = [2, 13]          # line, column; both start at 1
expect = """..."""        # the file at the end (edit reps)
target = [3, 5]           # or: where the cursor must end (move reps)
par = 'cw "sum" <Esc>'    # the fewest keys with what has been taught; typed text in double quotes
```

## Checking

`python3 tools/vim/verify.py [track]` runs every rep in `nvim --clean` (stock behaviour, no config): it types
the par keys and compares the text or the cursor, and fails if a rep ends outside Normal mode. Stock Neovim
keeps the column on `G` and `gg` (`startofline` is off), and the content is written for that.
