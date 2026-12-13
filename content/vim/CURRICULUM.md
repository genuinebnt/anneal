# Vim tutor curriculum

The plan for every track of the Vim area: what each lesson teaches, in what order, and where it can run.
The exercises live next to this file (`tracks/…`, one TOML file per lesson); `tools/vim/verify.py` checks
every one of them in a real Neovim.

## Rules

- **Vim and LazyVim are kept apart.** Vim tracks teach stock Vim and Neovim behaviour only: the keys that work
  in any Vim, on any machine, with no config. They are verified in `nvim --clean`. LazyVim tracks teach only what
  LazyVim and the owner's own config add or change (leader menus, plugins, remaps), from the key profile
  `profiles/mine.json`, which `tools/vim/dump_keys.lua` reads out of the owner's Neovim.
- **When the owner's config changes a stock key**, the Vim lesson keeps the stock behaviour and says so in one
  line ("in your LazyVim, `H` and `L` move between windows"); the LazyVim lesson teaches the owner's version.
  The current list is under "Stock keys your config changes" below.
- **Neovim-only built-ins** (`gcc`, `grn`, `gra`, `grr`, `gO`, `[d`, …) belong to the Vim tracks, marked
  *Neovim*, because they work in a plain `nvim --clean`.
- **Where it runs.** `browser`: the tutor's own editor runs and checks it: real Neovim, compiled to WebAssembly,
  with the rep's files, marks and windows set up as the checker sets them up. `neovim`: it needs what that
  Neovim cannot have (the shell, the terminal, quickfix from real tools, sessions, undo files across restarts). Those lessons still teach and score inside anneal as far as they can (a recorded screen, the goal,
  the keys), and the exercise itself runs in the owner's Neovim through a small CLI (proposal:
  `anneal vim`, the way `anneal course` runs BusTub stages), which reports keys, time and the result back.
- **Every track that teaches keys has practice that builds muscle memory**, served from the day its lessons are:

  | Teaching track | Its practice |
  |---|---|
  | Vim Basics | Vim Jungle (levels per section: blocked, serial, mixed, against the ghost) and Get there (navigation) |
  | Vim Power, Underrated Vim | Power Jungle (levels per Power section) |
  | LazyVim Basics | LazyVim Jungle |
  | Coding tracks, Vim config | inside each exercise: one pattern many times, earlier patterns mixed in, three rounds |
  | every track | infinite practice weighted to the weakest keys, and spaced review of every passed key (1, 3, 7, 21 days) |

  Practice exercises are generated (`tools/vim/generate.py`) from real code in this repository and per-key
  generators, and every generated rep passes `verify.py` (and the browser-engine check) before it is served.
- **Practice beats teaching.** Teaching tracks are short; practice tracks are long and mostly generated: about
  10% teaching to 90% practice (research notes: TypingClub's Jungle is about two thirds practice; blocked, then
  serial, then mixed practice retains best; short daily sessions beat long ones).
- **One pattern, many times.** An exercise repeats its pattern several times in one file, then mixes in places
  from earlier exercises (the new pattern 4 times in a row first).
- **Par** is the route that balances easy and fast (key reach plus one decision per command; see README.md),
  not simply the fewest keys.
- **Stars.** 1 finish · 2 keys within 25% of par · 3 within 5% · 4 and under the goal time · 5 and faster than
  the ghost. The ghost types the par keys at 0.2 s a key after 0.6 s of thought; Jungle levels speed it up to
  0.12 s a key with no pause (keystroke-level model times).

## Tracks

| Track | Kind | Size | Runs |
|---|---|---|---|
| Vim Basics | teaches | 100 lessons, 12 sections | browser |
| Vim Jungle | practice | 960 exercises, 60 levels (first plan: 40) | browser |
| Get there | practice | 200 exercises, 10 levels | browser |
| Power Jungle | practice | generated, levels per Vim Power section | browser |
| Vim Power | teaches | 26 sections, about 150 lessons | browser, some neovim |
| Underrated Vim | tips | 60 tips, 5 reps each | browser |
| Vim config and autocmds | coding | 40 exercises, 6 chapters | neovim |
| Real-world edits | coding | 120 exercises, 10 chapters | browser |
| Rust: build a CLI · Rust: refactor a crate · BusTub by hand · Python · Config files · SQL · Markdown · Git | coding | 670 exercises | browser |
| LazyVim Basics | teaches | 60 lessons, 9 sections | browser (look-alike), neovim |
| LazyVim Jungle | practice | 320 exercises, 20 levels | browser (look-alike) |
| Speed tests | test | 1, 3, 5 minutes | browser |

---

## Vim Basics (stock Vim)

### 01 Moving around
1. Modes, and how to leave them: `i` `Esc` `Ctrl-[`
2. Left, down, up, right: `h` `j` `k` `l`
3. Word by word: `w` `b` `e` `ge`
4. Get there in fewer keys (practice)
5. Ends of the line: `0` `^` `$`
6. Top and bottom: `gg` `G` `12G`
7. Counts: `5j` `3w` `2e`
8. Test: moving around

### 02 Small edits
9. Insert at the ends: `I` `A`
10. Open a line: `o` `O`
11. One-key fixes: `x` `r` `~` `X`
12. Undo and redo: `u` `Ctrl-r`
13. Fix the typos (practice)
14. Do it again: `.`
15. Test: small edits

### 03 Operators
16. Delete with a motion: `d` `dw` `dd`
17. Change a word: `c` `cw` `cc`
18. Yank and put: `y` `yy` `p` `P`
19. Operators on real code (practice)
20. Counts with operators: `d3w` `2dd` `c2w`
21. To the end of the line: `D` `C` `Y` (Neovim: `Y` is `y$`)
22. Tidy a function (golf)
23. Test: operators

### 04 Find in a line
24. Find a character: `f` `F`
25. Till a character: `t` `T`
26. Again, and back: `;` `,`
27. Across a long line (practice)
28. Delete and change up to it: `dt)` `df,` `ct_` `cf_` (one segment of `get_user_by_id`)
29. A long signature (golf)
30. Test: find in a line

### 05 Text objects
31. A word, inner and around: `iw` `aw`, and a WORD: `iW` `aW` (`ciW` on `user.profile.avatarUrl`)
32. Strings: `i"` `a"` `i'` `` i` ``
33. Brackets: `i(` `a(` `i[` `i{` `a{` (also `ib` `iB`)
34. Arguments (practice): swap two with `daw` `b` `P`
35. Tags: `it` `at`
36. Paragraphs: `ip` `ap` (`dip` a block of declarations, `yap` a function)
37. Change inside, delete around: `ci"` `da(`; the object is found forward on the line
38. Rewrite a call (golf)
39. Test: text objects

### 06 Search and jumps
40. Search forward and back: `/` `?` `Enter`
41. Next and previous: `n` `N`
42. The word under the cursor: `*` `#`
43. The matching bracket: `%`
44. Paragraph hops: `{` `}`
45. Screen jumps: `H` `M` `L`, `Ctrl-d` `Ctrl-u`, `zz` `zt` `zb` — *your LazyVim: `H`/`L` move between windows*
46. Marks: `ma` `'a` `` `a ``, `''` `` `` ``
47. Fix a far-away bug (golf)
48. Test: search and jumps

### 07 Visual mode
49. Select characters: `v`
50. Select lines: `V`
51. Select a block: `Ctrl-v`
52. The other end: `o` `O`, and again: `gv`
53. Indent and case: `>` `<` `gU` `gu` `~`
54. Insert on many lines: `Ctrl-v` `I` `A` `$A`
55. Align a table (golf)
56. Test: visual mode

### 08 Insert mode keys
57. Delete back: `Ctrl-w` `Ctrl-u` `Ctrl-h`
58. One Normal command: `Ctrl-o`
59. Paste a register: `Ctrl-r "` `Ctrl-r 0`
60. Indent while typing: `Ctrl-t` `Ctrl-d`
61. Complete from the buffer: `Ctrl-n` `Ctrl-p`
62. Complete a line, a path: `Ctrl-x Ctrl-l` `Ctrl-x Ctrl-f`
63. Repeat the last insert: `Ctrl-a`, and `gi`
64. Test: insert mode keys

### 09 Registers and macros
65. Where yanks go: `""` `"0` `"1`–`"9`
66. Named registers: `"ayy` `"ap`, append with `"Ayy`
67. The black hole: `"_d`
68. Record and replay: `qa` `q` `@a`
69. Replay again: `@@` `10@a`
70. One edit, many lines (practice)
71. A macro (golf)
72. Test: registers and macros

### 10 The command line
73. Substitute on a line: `:s/old/new/`
74. Every line, and flags: `:%s///g` `c` `i`
75. Ranges: `:3,9` `:.,+5` `:'<,'>`
76. Global: `:g/pat/d`, inverse `:v/pat/d`
77. Normal on many lines: `:norm` `:'<,'>norm A;`
78. Move and copy lines: `:m +1` `:m -2` `:t .` `:'<,'>m 'a`
79. The word under the cursor: `Ctrl-r Ctrl-w` on the command line
80. Rename everywhere (golf)
81. Test: the command line

### 11 Jump and change lists
82. Back and forward: `Ctrl-o` `Ctrl-i` — *your LazyVim: `Tab` is the next buffer, use `gb` `gB`*
83. Where you last edited: `g;` `g,`
84. Where you last inserted: `gi`, and `` `. `` `` `^ ``
85. Global marks: `mA` `'A`
86. Search offsets: `/pat/e` `/pat/+2`
87. Undo in time: `:earlier 10m` `:later` `g-` `g+`
88. Counted undo: `5u`, `U`
89. Practice: find it, fix it, come back
90. Read a stack trace and walk it (golf)
91. Test: jump and change lists

### 12 Windows, buffers and files (neovim for the window keys)
92. Split and move: `Ctrl-w s` `Ctrl-w v` `Ctrl-w h/j/k/l`
93. Close, only, equalize: `Ctrl-w c` `Ctrl-w o` `Ctrl-w =`
94. Move and maximise windows: `Ctrl-w H/J/K/L` `Ctrl-w T` `Ctrl-w _` `Ctrl-w |`
95. Buffers: `:ls` `:b part` `Ctrl-^`
96. Go to a file: `gf` `Ctrl-w f`
97. Files from the command line: `%` `%:h` `%:r`, `:e %:h/new.rs`
98. A tour of a project (practice)
99. Three files, one fix (golf)
100. Test: windows, buffers and files

## Vim Jungle (stock Vim, generated)

Each level is 16 exercises, generated from the keys of one Basics section plus everything before it
(`tools/vim/generate.py`; README.md, "Practice"). Within a section the levels go: blocked (four drills a
level, each four times in a row, so a section with more drills gets more blocked levels), serial (every drill
of the section in a fixed order), mixed (shuffled, 6 of the 16 drawn from earlier sections), against the
ghost (mixed again, with a faster ghost). A level opens when the Basics lessons in its `requires` are passed.
The first plan said 40 levels; the drills per section came to these:

| Basics section | Drills | Levels | Reps |
|---|---|---|---|
| 01 Moving around | 8 (`h j k l` `w` `b` `e` `0 ^ $` `gg G 12G` `5j 3k` `3w 2e`) | 2 blocked, serial, mixed, ghost: 5 | 80 |
| 02 Small edits | 8 (`A` `I` `o` `O` `x` `X` `r` `~`) | 2 blocked, serial, mixed, ghost: 5 | 80 |
| 03 Operators | 12 (`dw` `d2w` `dd` `3dd` `cw` `c3w` `cc` `C` `D` `yy p, dd p` `yy P, dd P` `x p`) | 3 blocked, serial, mixed, ghost: 6 | 96 |
| 04 Find in a line | 8 (`f` `F` `t T` `; ,` `dt)` `df, df_` `ct_` `cf_`) | 2 blocked, serial, mixed, ghost: 5 | 80 |
| 05 Text objects | 10 (`ciw` `daw` `ciW` `ci" di"` `` ci' ci` `` `ci( di(` `da(` `ci{` `dap` `cit dit`) | 3 blocked, serial, mixed, ghost: 6 | 96 |
| 06 Search and jumps | 9 (`/ ?` `/ n .` `* #` `%` `{ }` `H M L` `Ctrl-d Ctrl-u` `` `a `` `'a` `''` ``` `` ```) | 3 blocked, serial, mixed, ghost: 6 | 96 |
| 07 Visual mode | 5 (`V >` `v U` `Ctrl-v I` `Ctrl-v $A` `Ctrl-v d`) | 2 blocked, serial, mixed, ghost: 5 | 80 |
| 08 Insert mode keys | 3 (`A Ctrl-w` `Ctrl-r "` `Ctrl-n`) | 1 blocked, serial, mixed, ghost: 4 | 64 |
| 09 Registers and macros | 2 (`qa 5@a` `"0p "_d`) | 1 blocked, serial, mixed, ghost: 4 | 64 |
| 10 The command line | 7 (`:s` `:%s` `:3,9 :'<,'>` `:g :v` `:norm` `:m :t` `Ctrl-r Ctrl-w`) | 2 blocked, serial, mixed, ghost: 5 | 80 |
| 11 Jump and change lists | 2 (`Ctrl-o` `` g; `. ``) | 1 blocked, serial, mixed, ghost: 4 | 64 |
| 12 Windows, buffers and files | 6 (`Ctrl-w s v h j k l` `Ctrl-w c o = T H J K L` `:b part` `Ctrl-^` `gf Ctrl-w f` `:e %:h`) | 2 blocked, serial, mixed, ghost: 5 | 80 |
| All | 80 | 60 | 960 |

The ghost's speed runs along the level number, from 0.2 s a key after 0.6 s on level 1 to 0.12 s a key and
no pause on the last level. A drill only makes a rep where its own command is the easy route (the plain way
is always a variant), so a drill that rarely wins leaves its slots to the other drills of the level.

Keys of Basics with no drill yet, and why:

- 06: `zz` `zt` `zb` (they scroll; the cursor does not move); `Enter` (part of the search drills).
- 07: Visual `o` `O` and `gv` (never the easiest route in the effort model); `gu` `~` in Visual mode come in
  only through the `v U` / `v u` drill.
- 08: `Ctrl-u` `Ctrl-h` (`cc` and `x` are easier); Insert-mode `Ctrl-o`, `Ctrl-a`, `gi` (never the easiest
  route); `Ctrl-t` `Ctrl-d` (stock shiftwidth 8 indents with tabs); `Ctrl-x Ctrl-l` `Ctrl-x Ctrl-f` (`yy p`
  and typing win).
- 09: `"ayy` `"Ayy` `"ap` (gathering lines: plain `yy p` trips with `''` or `g;` back were always cheaper),
  `"1`, `@@` (`{n}@a` is cheaper).
- 10: the `c` and `i` flags of `:s` (confirm is interactive).
- 11: `Ctrl-i` (needs a jump list to go forward in), `mA` `'A` (global marks: across files), `/pat/e`
  `/pat/+2` (the search is offered, but `/pat<CR> e` and `/pat<CR> j j` always cost less), `:earlier`
  `:later` `g-` `g+` `{n}u` `U` (a rep starts with no undo history).
- 12: `:ls` (it only lists), `Ctrl-w _` `Ctrl-w |` (no check for window sizes).

## Get there (stock Vim, generated)

Navigation only: the cursor must land on a highlighted target. Par is the easiest route from the keys passed
so far. 20 targets a level: lines (`5j` `12G` `gg` `G`), words (`w` `b` `e`, counts), the ends of the line
(`0` `^` `$`), find (`f` `F` `t` `T` `;` `,`), brackets and paragraphs (`%` `{` `}`), the word under the
cursor (`*` `#`), search (`/` `?` `n`, up to 40 lines), the screen (`H` `M` `L` `Ctrl-d` `Ctrl-u`, 30 to 40
lines), marks (marks set in the rep: `` `a `` `'a`), anywhere so far: 10 levels, 200 reps. Not generated: the jump list
(a rep starts with an empty one, and the fixtures cannot fill it) and search offsets (never the cheapest).

## Vim Power (stock Vim, the ideas beyond Basics)

1. **No counting lines** (built; Basics 45 already teaches `H` `M` `L` `Ctrl-d` `Ctrl-u` `zz` `zt` `zb`): counts read off the margin (`23j`, `d4j`, `y3j`), `Ctrl-f` `Ctrl-b`, `Ctrl-e` `Ctrl-y`, `z<CR>` `z.` `z-` and `{n}z<CR>`
2. **Places you have been** (built; the plan's old 2 and 3 in one section, because Basics 11 already teaches `Ctrl-o`, `g;`,
   `` `. `` and `` `^ ``): round trips with `{n}Ctrl-o` and `{n}Ctrl-i`, `gd` and back, `gi`, `` `[ `` `` `] `` and `:'[,']`
3. *(merged into 2)*
4. **Precise text objects** (built): `ci(` from before the bracket, `da{`, `ci[`, `cit` `dat`, `dip` `yap`, `df,` on one argument
5. **Case** (built): `~` `g~iw` `gUiw` `guiw` `gUU`, `g?` (ROT13)
6. **Numbers** (built): `Ctrl-a` `Ctrl-x` (hex, negative), `g Ctrl-a` for a sequence over a `Ctrl-v` column
7. **Search like a pro** (built): `*` `cgn` `.`, `/pat/e`, `\zs` `\ze`, `\<` `\>`, `\_s` across lines, `\%V`, `\%10l`, `\%>80c`
8. **Substitute with expressions** (built): `&` `g&`, `\=line('.')`, `\=submatch(0)`, `toupper()`, `printf('%03d', …)`
9. **Global and normal** (built): `:g/console\.log/d`, `:v/ERROR/d`, `:g/pat/norm A;`, `:'<,'>norm I// `, `:norm @a`
10. **Moving code** (built): `:m` `:t`, `V}` then `:m 12`, `=a{` `==` `gg=G`, wrap a block (`>` `O` … `=a{`)
11. **Visual power** (built): `gv`, `o` `O`, `Ctrl-v c`, `Ctrl-v $A`, `:'<,'>s/\%Vold/new/`
12. **Registers in depth** (built): `"0p` after a delete, `"A` gathering lines, `"_`, `Ctrl-r =` maths, `:reg`
13. **Macros in depth** (built): recursive macros, `:norm @a` over a range, edit a macro (`"ap` … `"ay$`), `:@a`
14. **Insert mode in depth** (built): `Ctrl-o zz`, `Ctrl-r Ctrl-w`, `Ctrl-k` digraphs (`Ctrl-k ->` gives →), `Ctrl-v` literal
15. **Forced motions** (built): `dV}` `dvj`; sentences `(` `)`; sections `[[` `]]` `[m` `]m`
16. **The command-line window** (built): `q:` `q/`, `@:`, history, `Ctrl-r Ctrl-w`, `%` `%:h` `%:r`, `:find **` with `path+=**`
17. **Undo tree** (not built: Basics 87 and 88 teach `:earlier`, `:later`, `g-`, `g+`, `{n}u`): `:undolist`, `g-` `g+`, `:earlier 3f`, `undofile` (neovim)
18. **Folds** (built): `zf` `za` `zo` `zc` `zR` `zM` `zj` `zk`, `foldmethod=indent`, markers `{{{`
19. **Prose and comments** (built): `gq` `gw`, `textwidth`; spell `]s` `[s` `z=` `zg` (neovim)
20. **Inspecting text** (built): `ga` `g8`, `:digraphs`, `virtualedit=all` and `block`
21. **Windows in depth** (built) (neovim): `Ctrl-w H/J/K/L` `T` `=` `_` `|`, `scrollbind` `cursorbind`, `:windo`
22. **Buffers, args and files** (built) (neovim): `:args src/*.rs`, `:argdo %s/…/…/ge | update`, `:b part`, `Ctrl-^`
23. **Quickfix and grep** (built) (neovim): `:vimgrep`, `:copen`, `]q` `[q`, `:cdo` `:cfdo`, `:make`
24. **Diff** (built) (neovim): `vim -d`, `:diffthis`, `]c` `[c`, `dp` `do`
25. **The shell** (neovim; not built: needs a process the browser's Neovim does not have): `!ip sort`, `:%!sort -u`, `:'<,'>!jq .`, `:r !git log`, `:w !cmd`, `:terminal` and
    `Ctrl-\ Ctrl-n`, hex editing with `:%!xxd` and `:%!xxd -r`
26. **Sessions and the rest** (neovim; not built: sessions, netrw over `scp://` and tags need the shell or a real file system): `:mksession`, `vim -S`, scratch buffers, `scp://` and archives (netrw),
    tags (`ctags -R`, `Ctrl-]` `Ctrl-t` `:ts` `Ctrl-w }`)

## Underrated Vim (stock Vim)

Built 2026-12-13 (`tracks/vim-underrated`, six sections of ten), without `ga` (nothing to score) and `zz` `zt` `zb` (Basics 45).
One tip a lesson, five reps each, taken from Vim Power: `* cgn .`, `gi`, `gv`, `g;` `g,`, `g Ctrl-a`,
`Ctrl-a` on numbers, `zz` `zt` `zb`, `Ctrl-r "` and `Ctrl-r 0`, `q:`, `:m` and `:t`, `:earlier 10m`, `@:`, `&`,
`ciW`, `ct_`, `dvj`, `ga`, `Ctrl-k` digraphs, `:v/pat/d`, `\zs`, `:norm @a`, `"Ayy`, `Ctrl-r =`, `gq`, `=a{`,
`o` in Visual mode, `]p`, `Ctrl-x Ctrl-l`, `Ctrl-w T`, … (60 in all).

## Vim config and autocmds (Neovim, Lua; coding track, neovim)

1. **Options that matter**: `relativenumber`, `scrolloff`, `undofile`, `path+=**`, `wildmenu`, `virtualedit`
2. **Keymaps**: `vim.keymap.set`, `desc` for which-key, buffer-local maps, `expr` maps, dot-repeatable maps
3. **Autocmds**: highlight on yank (`TextYankPost`, `vim.hl.on_yank`), trim trailing space (`BufWritePre`),
   back to the last place (`BufReadPost`), filetype rules (`FileType yaml` tab width, `spell` for markdown and
   gitcommit), `q` and `Esc` close help and quickfix windows
4. **User commands**: `nvim_create_user_command`
5. **Custom text objects and operators**: `ae` (whole buffer), `ii` (indent level), `in(` (next parentheses),
   `operatorfunc`
6. **Read the owner's config**: walk `~/.config/nvim` (keymaps, autocmds, plugins) and change one thing

## Real-world edits (stock Vim; the scenarios)

Move a function (`V}` then `:m`), wrap a block in a new one, swap arguments, turn a list of names into code
(`Ctrl-v I`, `:norm A`, a macro), comment jagged lines (`:norm I// `), number mock records (`g Ctrl-a`), rename
in one function only (`*` `cgn` `.`, skipping one), strip debug prints (`:g/println!(/d`), format a JSON payload
(`!jq .`, neovim), walk compiler errors (`]q` and `.`, neovim), test beside its code (splits, neovim).

---

## LazyVim Basics (LazyVim and the owner's config, from `profiles/mine.json`)

1. **The leader and which-key**: `Space`, reading groups, `Space ?`, `Space s k`; the owner's groups
   (`a` AI, `b` buffer, `c` code, `d` debug, `f` file/find, `g` git, `o` workspace, `q` session, `r` refactor,
   `R` rest, `s` search, `t` test, `u` ui/undotree, `W` windows, `x` diagnostics, `Tab` tabs)
2. **Find**: `Space Space`, `Space /`, `Space ,`, `Space f r`, `Space s w`, `Space e`, `Space f m` (mini.files),
   `Space s g`, `Space s R` (resume)
3. **Buffers and windows, your way**: `Tab` `Shift-Tab`, `H` `L` and `Ctrl-h/j/k/l`, `Alt-j` `Alt-k`, `Space -`
   `Space |`, `Space W d` `Space W m` `Space W =`, `Space b d` `Space Q`, `Esc` closes a split or a buffer,
   arrow keys resize
4. **Harpoon**: `Space H` add, `Space h` menu, `Space 1`–`9`
5. **Code with the LSP**: `gd` `gr` `K` `gI` `gy`, `gb` `gB` back and forward, `Space c a`, `Space c r`
   (inc-rename), `Space c f`, `Space w` format and save, `]d` `[d` `]e` `]w`, `Space c d`, `Space c s` (Aerial),
   `Space x x`, `Space r f` `Space r x` (refactoring)
6. **Faster edits**: leap `s` `S` `gs`; surround `gza` `gzd` `gzr` (on `gz`, because leap has `gs`);
   mini.ai objects `af` `if` `ac` `ia` `an` `il`; mini.move `Alt-h` `Alt-l` `Alt-Up` `Alt-Down`; duplicate
   `Alt-Shift-Up/Down`; dial `Ctrl-a` on `true`, dates, words; yanky `p` then `[y` `]y`, `Space p`
7. **Git**: `]h` `[h`, `gh` apply and `gH` reset a hunk (mini.diff), `Space g o` overlay, `Space g b` blame,
   `Space g g` GitUi, `Space g V` diffview, Octo `Space g p` `Space g i`
8. **Run, test, debug**: `Ctrl-/` terminal, `Alt-t` floaterm, `Space f t`, `Space t t` `Space t r`, `Space d b`
   `Space d c`, Rust local leader `\ r` `\ t` `\ e` `\ m`
9. **The rest of your setup**: `Space u` undotree, `Space .` scratch, `Space q l` sessions, `Space o` workspace
   folders, `Space a` Claude Code

## Stock keys your config changes

| Stock Vim | In your LazyVim | Vim lesson that notes it |
|---|---|---|
| `H` `L` screen top and bottom | move to the left and right window | 45 |
| `s` `S` substitute | leap forward and back | 11 (`s` mentioned) |
| `gs` sleep | leap from windows | — |
| `Ctrl-i` jump forward (same key as `Tab`) | `Tab` next buffer; use `gB` | 82 |
| `Esc` in Normal mode does nothing | clears highlights, closes a split or a buffer | 1 |
| arrow keys move | resize the window | 2 |
| `Ctrl-a` `Ctrl-x` numbers | dial: numbers, booleans, dates, words | Power 6 |
| `p` `P` put | yanky: put, then `[y` `]y` cycle the history | 18 |
| `Ctrl-h` `Ctrl-j` `Ctrl-k` `Ctrl-l` | move between windows and tmux panes | 92 |
| `i` `a` text objects (`i"` `a(` `it` …) | mini.ai: the same objects, plus `f` function, `c` class, `a` argument, `n`/`l` next and last | 32, 33, 35, 37 |

## Open follow-ups

- Lowercase `a` (append after the cursor) is not taught in 01-05; add it to lesson 9 and re-check later pars.
- `W` `B` `E` (WORD motions) are taught only as objects (`iW` `aW`); add them as motions, probably to lesson 3,
  and re-run the par search on everything after it.
- Lesson 12 (`u`, `Ctrl-r`) reps script a mistake first, because a rep starts with no undo history; skipping
  the scripted mistake beats par. For now the lesson has `stars = false` (practised, not starred) and each goal
  says the mistake is part of the exercise; starring it needs a rep mode with a prepared undo history.
- Lesson 34 swaps words separated by spaces (`daw b P`); comma-separated arguments are covered with `ci(`,
  `daW` and `df<Space>`.
