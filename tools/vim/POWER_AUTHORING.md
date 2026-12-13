# Writing a Vim Power section

A section is 5 lessons (4 that teach, then a test) in `content/vim/tracks/vim-power/NN-name/`, plus its drills for Power
Jungle in `tools/vim/power_drills/sNN.py`. Read first: `content/vim/README.md` (lesson format, par), `content/vim/CURRICULUM.md`
(rules, the Power outline), `content/vim/tracks/vim-power/01-*` and `02-*` (finished sections to copy the style from) and
`content/vim/tracks/vim-basics` (what is already taught: do not teach it again; check `new_keys` there).

## Rules

- **Stock Vim and Neovim only**, checked in `nvim --clean`. Say nothing you did not see Neovim do: probe each key in headless
  Neovim before you write about it. The owner's LazyVim keys are in `content/vim/profiles/mine.json`; put a `config_note` on a
  lesson only when one of its keys is changed by that config (and then say what it does there), otherwise leave it empty.
- **Practice beats teaching.** A lesson is a short `why` (2 to 4 sentences: what the keys do and why they matter, no history) and
  5 to 7 reps. The test lesson has 6 reps, uses no hints, and mixes the section's keys. `guided = 2` or `3`.
- **Real work, not toys.** Reps are small pieces of real code or config in several languages (Rust, Python, TypeScript, SQL, TOML,
  shell, Markdown), 5 to 30 lines, written inline (`text=`), or cut from this repository (`src=`, `at=`, `n=`).
- **Par** is the route that balances easy and fast, using only keys taught so far (Basics + earlier Power lessons + this one).
  `par_search.py` must report 0 shorter routes. If it finds one, change the rep so the lesson's key is the easy way.
- **Goal text** says what to achieve, never which keys to press.
- **Every outcome must be deterministic across engines**: the same in `nvim --clean` and in the browser's Neovim (wasm). So: no
  shell (`:!`), no spell files, no clipboard, no timing, no reliance on a terminal's width. A rep that depends on the screen
  (`top_line`, `H M L`, `Ctrl-f`) needs every line to be at most 78 columns, because the checker's window is 80 wide.
  Real files, marks, windows and the like are supported (README, "Files, marks and windows"); you give the outcome yourself.
- **Lesson ids are fixed**: `vim-power/NN`, five per section, so a section's ids are `5*(j-1)+1` to `5*j` where j is the section's
  ordinal in the build order (sections 01 and 02 are j = 1 and 2). Your section directory is `JJ-name` with the same two digits j.
  Lesson file names `NN-title.toml` use the lesson id's number. Never reuse or skip an id.
- Do not edit `power_jungle.py`, `power_lib.py`, `CURRICULUM.md`, `README.md`, `docs/PROGRESS.md`, another section's files or the
  generated `content/vim/tracks/power-jungle/`. If you need a change there, say so in your report.

- **Options must not leak between reps.** `verify.py` runs every rep in one Neovim, the browser starts a fresh one, so a global option set by
  one rep would change the next only in the checker. Use `:setl` (`setl sw=4 et`, `setl tw=40`, `setl fdm=indent`), never `:set`, and
  turn off what a rep switches on (`virtualedit`, `scrollbind`) in the same par or in `windows`. `=` in `nvim --clean` indents C-like
  code from its braces even with no filetype. A command in `windows` that contains `res` counts as a resize (keep "address" out).

## Tools

Authoring (outcomes computed by Neovim, so `expect` and `target` cannot disagree with the par):

    import sys; sys.path.insert(0, "tools/vim"); from power_author import *      # run from the repo root
    write_section("03-precise-text-objects", "Precise text objects", "one-line blurb", [
        ("11-brackets-by-other-names", dict(id="vim-power/11", title="...", new_keys=["ib", "iB"], guided=2,
                                            why="...", config_note=""), reps), ...])

See the docstring of `tools/vim/power_author.py` for the rep fields. Keep the script outside the repo (scratchpad) or delete it; the
content files are what is committed. `new_keys` names the keys a lesson adds (`ib`, `Ctrl-a`, `{n}Ctrl-a`, `gUU`); par_search reads them.

Checking (all must pass before you finish):

    python3 tools/vim/verify.py vim-power/JJ-         # every rep runs in nvim --clean and ends as declared
    python3 tools/vim/par_search.py vim-power/JJ-     # no shorter route, no count above 5 on word motions
    python3 tools/vim/power_jungle.py --only JJ-      # generates your section's Power Jungle levels from your drills
    python3 tools/vim/verify.py power-jungle/JJ-      # and checks them
    python3 tools/vim/par_search.py power-jungle/JJ-

(the filter is a substring of the file path; `JJ-` is the two digits and a dash). `cargo run -q -p anneal-cli -- validate` should
report 0 issues (it reads every track).

## Power Jungle drills

`tools/vim/power_drills/s01.py` and `s02.py` show the shape. A module defines `SECTION = dict(dir=, title=, summary=, drills=[Drill(name,
title, [lesson numbers], build)])`. `build(rng, corpus)` returns a `Rep(drill, goal, snippet, cursor, par, edit=, top=, want=)` or raises
`Skip`; `want(out)` rejects an outcome that does not mean what the goal says. The generator runs the par in Neovim for the outcome
and keeps a rep only if verify and par_search accept it, so write builders that usually succeed (a few `Skip`s are fine).
Aim for one drill per key group of a lesson, 3 to 5 drills a section, and drill names unique across the whole track (prefix with the key).
Use `corpus.snippet(rng, langs, lo, hi)` for real code; a screen drill needs `anywhere=True` and snippets of 50+ lines.

## Finish

Commit on your branch only the section's lesson files and its `tools/vim/power_drills/sNN.py` (not `power-jungle/`), with a message ending
in the `Co-Authored-By` line given in your instructions. Report: what you wrote (lessons and keys), what verify and par_search said, any
change you need elsewhere, and anything you could not make deterministic.
