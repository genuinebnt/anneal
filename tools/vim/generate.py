#!/usr/bin/env python3
"""Generate Vim practice reps from real code: the Vim Jungle and Get there levels, and fresh reps on demand.

    python3 tools/vim/generate.py levels               # rewrite content/vim/tracks/{vim-jungle,get-there}
    python3 tools/vim/generate.py levels --track get-there --seed 7
    python3 tools/vim/generate.py reps --drill cw --drill dd --upto vim-basics/21 --count 8 --seed 42
    python3 tools/vim/generate.py drills               # every drill: its kind, lessons and section, as JSON

How a rep is made. A drill (tools/vim/drills.py) takes a snippet of real code from this repository
(tools/vim/corpus.py) and decides an edit and the text it leaves, or, for a move drill, nothing yet.
tools/vim/generate.lua then routes it in a clean Neovim with the motion search par_search uses
(tools/vim/motion_search.lua), restricted to the keys the level allows: for an edit, the easiest route to
where each command can start; for a move, the easiest route to every position, of which generate.py picks
a target whose route uses the drill's key. The par is that route and the commands. A rep is kept only when
the text Neovim ends with is the text the drill worked out, the par uses the drill's key, verify.py's
runner passes it and par_search finds no clearly easier motion run. Everything is deterministic for a seed
and a state of the repository (the snippets come from its files).

Levels follow the research on practice: blocked (one drill four times in a row, then the next), serial
(the section's drills in a fixed order), mixed (the section's drills shuffled in with older ones), then
mixed against a faster ghost. A level opens when the Basics lessons in its `requires` are passed, and its
pars use only the keys in `keys` (every key Vim Basics has taught up to there).

`reps` is the interface for infinite practice: it prints a JSON list of fresh, checked reps for the drills
asked for (`--weights cw=3,dd=1` draws the weak ones more often), using the keys of Vim Basics up to the
lesson in `--upto`. It needs `nvim` on the PATH.
"""
import argparse
import concurrent.futures
import json
import os
import pathlib
import random
import re
import subprocess
import sys
import tempfile
import tomllib
import zlib
from dataclasses import dataclass

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import drills as D  # noqa: E402
import drills2 as D2  # noqa: E402
import par_search  # noqa: E402
import verify  # noqa: E402
from corpus import Corpus, cls, words  # noqa: E402
from effort import DECIDE, MARGIN, effort10  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[2]
TRACKS = ROOT / "content" / "vim" / "tracks"
LUA = ROOT / "tools" / "vim" / "generate.lua"
BASICS = "vim-basics"

# ---------------------------------------------------------------------------------------------------------
# Drills


@dataclass
class Drill:
    name: str
    kind: str              # move | edit
    lessons: list[str]     # Vim Basics lessons (by number) whose keys it needs
    focus: str             # a par token that must match (regex), so the rep practises the drill
    build: object = None   # edit drills: drills.b_* ; move drills: None
    all_tokens: bool = False  # move drills: every route token must match (hjkl)
    title: str = ""


def _d(name, kind, lessons, focus, build=None, title="", all_tokens=False):
    return Drill(name, kind, [f"{BASICS}/{n:02d}" for n in lessons], focus, build, all_tokens, title or name)


DRILLS = {d.name: d for d in [
    _d("hjkl", "move", [2], r"^[hjkl]$", title="h j k l", all_tokens=True),
    _d("w", "move", [3], r"^\d*w$"),
    _d("b", "move", [3], r"^\d*b$"),
    _d("e", "move", [3], r"^\d*e$"),
    _d("0^$", "move", [5], r"^(0|\^|\d*\$)$", title="0 ^ $"),
    _d("G", "move", [6], r"^\d*(G|gg)$", title="gg G 12G"),
    _d("{n}j", "move", [7], r"^\d+[jk]$", title="5j 3k"),
    _d("{n}w", "move", [7], r"^\d+[wbe]$", title="3w 2e"),
    _d("A", "edit", [9, 14], r"^A$", D.b_append),
    _d("I", "edit", [9, 14], r"^I$", D.b_insert),
    _d("o", "edit", [10, 14], r"^o$", D.b_o),
    _d("O", "edit", [10, 14], r"^O$", D.b_O),
    _d("x", "edit", [11], r"^x$", D.b_x),
    _d("X", "edit", [11], r"^X$", D.b_X),
    _d("r", "edit", [11], r"^r.$", D.b_r),
    _d("~", "edit", [11], r"^~$", D.b_tilde),
    _d("dw", "edit", [14, 16], r"^dw$", D.b_dw),
    _d("d{n}w", "edit", [14, 20], r"^d\d+w$", D.b_dnw, title="d2w"),
    _d("dd", "edit", [14, 16], r"^dd$", D.b_dd),
    _d("{n}dd", "edit", [20], r"^\d+dd$", D.b_ndd, title="3dd"),
    _d("cw", "edit", [14, 17], r"^cw$", D.b_cw),
    _d("c{n}w", "edit", [14, 20], r"^c\d+w$", D.b_cnw, title="c3w"),
    _d("cc", "edit", [14, 17], r"^cc$", D.b_cc),
    _d("C", "edit", [14, 21], r"^C$", D.b_C),
    _d("D", "edit", [14, 21], r"^D$", D.b_D),
    _d("p", "edit", [18], r"^p$", D.b_p, title="yy p, dd p"),
    _d("P", "edit", [18], r"^P$", D.b_P, title="yy P, dd P"),
    _d("xp", "edit", [11, 18], r"^x p$|^p$", D.b_xp, title="x p"),
    _d("f", "move", [24], r"^\d*f"),
    _d("F", "move", [24], r"^\d*F"),
    _d("t", "move", [25], r"^\d*[tT]", title="t T"),
    _d(";", "edit", [14, 26], r"^[;,]$", D.b_semicolon, title="; ,"),
    _d("dt)", "edit", [14, 28], r"^dt\)$", D.b_dt),
    _d("df", "edit", [14, 28], r"^df", D.b_df, title="df, df_"),
    _d("ct_", "edit", [14, 28], r"^ct_$", D.b_ct),
    _d("cf_", "edit", [14, 28], r"^cf_$", D.b_cf),
    _d("ciw", "edit", [14, 31], r"^ciw$", D.b_ciw),
    _d("daw", "edit", [14, 31], r"^daw$", D.b_daw),
    _d("iW", "edit", [14, 31], r"^ciW$", D.b_ciW, title="ciW"),
    _d('i"', "edit", [14, 32, 37], r'^[cd]i"$', D.b_quote, title='ci" di"'),
    _d("i'", "edit", [14, 32], r"^[cd]i['`]$", D.b_squote, title="ci' ci`"),
    _d("i(", "edit", [14, 33], r"^[cd]i\($", D.b_ci_paren, title="ci( di("),
    _d("a(", "edit", [14, 37], r"^da\($", D.b_da_paren, title="da("),
    _d("i{", "edit", [33], r"^ci\{$", D.b_block, title="ci{"),
    _d("ap", "edit", [14, 36], r"^dap$", D.b_paragraph, title="dap"),
    _d("it", "edit", [14, 35], r"^[cd]it$", D.b_tag, title="cit dit"),
    _d("/", "move", [40], r"^[/?]$", title="/ ?"),
    _d("n", "edit", [14, 17, 40, 41], r"^[nN]$", D2.b_search_rename, title="/ n ."),
    _d("*#", "move", [42], r"^\d*[*#]$", title="* #"),
    _d("%", "move", [43], r"^%$"),
    _d("{}", "move", [44], r"^\d*[{}]$", title="{ }"),
    _d("HML", "move", [45], r"^\d*[HML]$", title="H M L"),
    _d("Ctrl-d", "move", [45], r"^\d*<C-[du]>$", title="Ctrl-d Ctrl-u"),
    _d("`a", "move", [46], r"^[`'][a-z]$", title="`a 'a"),
    _d("''", "edit", [31, 46], r"^(''|``)$", D2.b_back, title="'' ``"),
    _d("V", "edit", [50, 53], r"^V$", D2.b_visual_shift, title="V >"),
    _d("v", "edit", [49, 53], r"^v$", D2.b_visual_case, title="v U"),
    _d("Ctrl-v I", "edit", [14, 51, 54], r"^<C-v>$", D2.b_block_insert, title="Ctrl-v I"),
    _d("Ctrl-v $A", "edit", [14, 51, 54], r"^<C-v>$", D2.b_block_append, title="Ctrl-v $A"),
    _d("Ctrl-v d", "edit", [14, 51], r"^<C-v>$", D2.b_block_delete, title="Ctrl-v d"),
    _d("Ctrl-w", "edit", [14, 57], r"^<C-w>$", D2.b_ctrl_w, title="A Ctrl-w"),
    _d('Ctrl-r "', "edit", [31, 59], r'^<C-r>"$', D2.b_ctrl_r, title='Ctrl-r "'),
    _d("Ctrl-n", "edit", [61], r"^<C-[np]>$", D2.b_ctrl_n),
    _d('"0', "edit", [65, 67], r'^\\"(0|_)', D2.b_replace_line, title='"0p "_d'),
    _d("qa", "edit", [43, 68, 69], r"^qa$", D2.b_macro, title="qa 5@a"),
    _d(":s", "edit", [73], r'^"s/', D2.b_subst_line),
    _d(":%s", "edit", [74], r'^"%s/\w', D2.b_subst_all),
    _d(":range", "edit", [75], r'^"(\d+,\d+|\.,\+\d+)s/|^V$', D2.b_subst_range, title=":3,9 :'<,'>"),
    _d(":g", "edit", [76], r'^"[gv]/', D2.b_global, title=":g :v"),
    _d(":norm", "edit", [77], r"norm", D2.b_norm),
    _d(":m", "edit", [78], r'^"[mt]\d', D2.b_move_line, title=":m :t"),
    _d("Ctrl-r Ctrl-w", "edit", [74, 79], r"^<C-r><C-w>$", D2.b_ctrl_r_ctrl_w),
    _d("Ctrl-o", "edit", [31, 82], r"^<C-o>$", D2.b_ctrl_o),
    _d("g;", "edit", [59, 83, 84], r"^(g;|`\.|`\^)$", D2.b_change_back, title="g; `."),
    _d("Ctrl-w s", "edit", [92], r"^<C-w>[sv]$", D2.b_win_split, title="Ctrl-w s v h j k l"),
    _d("Ctrl-w o", "edit", [93, 94], r"^<C-w>", D2.b_win_arrange, title="Ctrl-w c o = T H J K L"),
    _d(":b", "edit", [95], r'^"b ', D2.b_buffer, title=":b part"),
    _d("Ctrl-^", "edit", [95], r"^<C-\^>$", D2.b_alternate),
    _d("gf", "edit", [96], r"^(gf|<C-w>f)$", D2.b_gf, title="gf Ctrl-w f"),
    _d(":e %:h", "edit", [97], r"%:[hr]", D2.b_edit_near, title=":e %:h"),
]}

# Snippet sizes for move drills that need room: (shortest, longest).
MOVE_SIZE = {"G": (8, 15), "{n}j": (8, 15), "{}": (8, 15), "/": (12, 40), "HML": (30, 40),
             "Ctrl-d": (30, 40), "`a": (15, 40)}

SECTIONS = [
    ("01-moving-around", "Moving around", ["hjkl", "w", "b", "e", "0^$", "G", "{n}j", "{n}w"]),
    ("02-small-edits", "Small edits", ["A", "I", "o", "O", "x", "X", "r", "~"]),
    ("03-operators", "Operators", ["dw", "d{n}w", "dd", "{n}dd", "cw", "c{n}w", "cc", "C", "D", "p", "P", "xp"]),
    ("04-find-in-a-line", "Find in a line", ["f", "F", "t", ";", "dt)", "df", "ct_", "cf_"]),
    ("05-text-objects", "Text objects", ["ciw", "daw", "iW", 'i"', "i'", "i(", "a(", "i{", "ap", "it"]),
    ("06-search-and-jumps", "Search and jumps", ["/", "n", "*#", "%", "{}", "HML", "Ctrl-d", "`a", "''"]),
    ("07-visual-mode", "Visual mode", ["V", "v", "Ctrl-v I", "Ctrl-v $A", "Ctrl-v d"]),
    ("08-insert-mode-keys", "Insert mode keys", ["Ctrl-w", 'Ctrl-r "', "Ctrl-n"]),
    ("09-registers-and-macros", "Registers and macros", ["qa", '"0']),
    ("10-the-command-line", "The command line", [":s", ":%s", ":range", ":g", ":norm", ":m", "Ctrl-r Ctrl-w"]),
    ("11-jump-and-change-lists", "Jump and change lists", ["Ctrl-o", "g;"]),
    ("12-windows-buffers-and-files", "Windows, buffers and files",
     ["Ctrl-w s", "Ctrl-w o", ":b", "Ctrl-^", "gf", ":e %:h"]),
]

# Get there: navigation only. (file, title, drills a rep may use, the lesson whose keys par may use, why)
GET_THERE = [
    ("01-lines", "Lines", ["{n}j", "G"], 7,
     "Up and down: read the count off the relative numbers (`5j`, `12k`) or jump to the line (`12G`, `gg`, `G`)."),
    ("02-words", "Words", ["w", "b", "e", "{n}w"], 7,
     "Along the line and the next ones by word: `w` `b` `e`, with a count when the target is a few words away."),
    ("03-line-ends", "Ends of the line", ["0^$"], 7,
     "`0` `^` `$` with the rest: the start, the first character and the end of a line are one key away."),
    ("04-find", "Find in a line", ["f", "F", "t"], 26,
     "Two keys to any character on the line: `f` `F` `t` `T`, and `;` `,` to go on."),
    ("05-brackets-paragraphs", "Brackets and paragraphs", ["%", "{}"], 44,
     "`%` to the matching bracket, `{` `}` from block to block: the shape of the code is the map."),
    ("06-word-under-cursor", "The word under the cursor", ["*#"], 44,
     "`*` and `#` jump to the next and the previous place the word under the cursor appears."),
    ("07-search", "Search", ["/"], 41,
     "Type a few letters of the target: `/` forward, `?` back, `n` `N` to the next one. The shortest piece of text that gets there wins."),
    ("08-screen", "The screen", ["HML", "Ctrl-d"], 45,
     "In a long file: `H` `M` `L` to the top, middle and bottom of the screen, `Ctrl-d` `Ctrl-u` half a screen."),
    ("09-marks", "Marks", ["`a"], 46,
     "The rep has marks set: `` `a `` to the exact spot, `'a` to its line, then the last few keys."),
    ("10-anywhere", "Anywhere so far", ["hjkl", "w", "b", "e", "0^$", "G", "{n}j", "{n}w", "f", "F", "t", "%",
                                        "{}", "*#", "/", "HML", "Ctrl-d", "`a"], 86,
     "Any target, any of the motions so far: pick the easiest route before you start typing."),
]



def basics_lessons() -> list[tuple[str, list[str]]]:
    out = []
    for path in sorted((TRACKS / BASICS).rglob("*.toml"), key=par_search.natural):
        if path.name.startswith("_"):
            continue
        lesson = tomllib.loads(path.read_text())
        out.append((lesson["id"], lesson.get("new_keys", [])))
    return out


def keys_upto(lesson: str) -> list[str]:
    """Every key Vim Basics teaches up to and including `lesson`, in teaching order."""
    keys = []
    for lid, new in basics_lessons():
        keys += [k for k in new if k not in keys]
        if lid == lesson:
            return keys
    raise SystemExit(f"no lesson {lesson} in {BASICS}")


def lesson_num(lid: str) -> int:
    return int(lid.rsplit("/", 1)[1])


# ---------------------------------------------------------------------------------------------------------
# Par effort and tokens


tokens, par_cost = D.tokens, D.par_cost


# Motions a generated par may give a count: the ones Basics teaches with counts (`5j`, `3w`, `2e`), their
# mirrors and paragraph hops (`2}`). par_search allows a count on more (`3$`); a rep where one of those is clearly easier is dropped.
COUNTED = ["h", "j", "k", "l", "w", "b", "e", "{", "}", "H", "L"]


def vocab(keys: list[str]) -> dict:
    v = par_search.vocab_for(set(keys), False)
    v["repeat_find"] = ";" in keys
    v["counted"] = COUNTED
    v["count_max"] = {"{": 5, "}": 5, "H": 5, "L": 5}
    # What generate.lua may add on top: typed searches and the keys that go back to where you were. Lesson
    # 82 teaches `Ctrl-o` in Normal mode (`Ctrl-i` comes with it; lesson 58's `Ctrl-o` is Insert mode).
    v["search"] = "/" in keys
    v["search_back"] = "?" in keys
    v["search_n"] = "n" in keys
    v["search_offset"] = "/pat/e" in keys
    v["context"] = "''" in keys
    v["jumpback"] = "Ctrl-i" in keys
    v["changes"] = "g;" in keys
    v["change_marks"] = "`." in keys
    return v


# ---------------------------------------------------------------------------------------------------------
# Running Neovim


def run_lua(jobs: list[dict], workers: int | None = None) -> dict:
    """Run generate.lua on jobs, split over a few Neovim processes; results by job id."""
    if not jobs:
        return {}
    workers = workers or min(8, os.cpu_count() or 4)
    chunks = [jobs[i::workers] for i in range(workers) if jobs[i::workers]]

    def one(chunk):
        with tempfile.TemporaryDirectory() as d:
            inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
            inp.write_text(json.dumps(chunk))
            subprocess.run(["nvim", "--clean", "--headless", "-l", str(LUA), str(inp), str(out)], check=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3600)
            return json.loads(out.read_text())

    results = {}
    with concurrent.futures.ThreadPoolExecutor(len(chunks)) as ex:
        for part in ex.map(one, chunks):
            for r in part:
                results[r["id"]] = r
    return results


def check_reps(reps: list[dict], together: bool = False) -> set[str]:
    """Run reps through verify.py's runner and par_search (a shorter route, or a count above 5 on a word or
    character motion); the ids of the ones that fail either."""
    if not reps:
        return set()
    vreps, preps = [], []
    for r in reps:
        keys, count = verify.par_keys(r["par"])
        lines = verify.lines_of(r["start"])
        expect = verify.lines_of(r["expect"]) if "expect" in r else None
        fixtures = any(k in r for k in verify.FIXTURES)
        vreps.append({"id": r["_id"], "path": "generated", "lines": lines, "cursor": r["cursor"], "keys": keys,
                      "count": count, "expect": expect, "target": r.get("target"), "declared": None,
                      "fixtures": fixtures, "file": r.get("file", "scratch.txt") if fixtures else None,
                      "files_text": r.get("files", {}), "alternate": r.get("alternate"), "marks": r.get("marks"),
                      "windows": r.get("windows"), "checks": {k: r[k] for k in verify.CHECKS if k in r}})
        if fixtures or any(k in r for k in verify.CHECKS):
            continue  # par_search skips reps on files, marks or windows, as it does in lessons
        preps.append({"id": r["_id"], "path": "generated", "par": r["par"], "lines": lines, "cursor": r["cursor"],
                      "segs": par_search.segments(r["par"]), "vocab": par_search.vocab_for(set(r["_keys"]), False),
                      "expect": expect, "target": r.get("target")})
    bad = {r["id"] for r, _ in verify.check(vreps)} | {r["_id"] for r in reps if par_search.over_cap(r["par"])}
    workers = 1 if together else min(8, os.cpu_count() or 4)
    parts = [preps[i::workers] for i in range(workers) if preps[i::workers]]
    if not parts:
        return bad
    with concurrent.futures.ThreadPoolExecutor(len(parts)) as ex:
        for res in ex.map(par_search.search, parts):
            for rid, got in res.items():
                if not got["ok"] or got["finds"]:
                    bad.add(rid)
    return bad


# ---------------------------------------------------------------------------------------------------------
# Building reps

EXPAND_LIMIT = 90
ROUTE_LIMIT = 150


def describe_target(lines: list[str], li: int, ci: int) -> str:
    line = lines[li]
    ch = line[ci]
    text = "\n".join(lines)
    for s, e in words(line):
        if s <= ci < e:
            w = line[s:e]
            many = len(re.findall(rf"(?<![\w]){re.escape(w)}(?![\w])" if w[0].isalnum() or w[0] == "_" else re.escape(w), text)) > 1
            where = f" on line {li + 1}" if many else ""
            if len(w) == 1:
                return f"Onto the {D.code(ch)}{where}." if many else f"Onto the {D.code(ch)}."
            if ci == s:
                return f"Onto {D.code(w)}{where}."
            if ci == e - 1:
                return f"Onto the end of {D.code(w)}{where}."
            return f"Onto the {D.code(ch)} in {D.code(w)}{where}."
    return f"Onto line {li + 1}, column {ci + 1}."


class Builder:
    """Fills slots (drill names) with checked reps, a few candidates per slot at a time."""

    def __init__(self, corpus: Corpus, keys: list[str], rng: random.Random, tag: str, langs=None):
        self.corpus, self.keys, self.rng, self.tag = corpus, keys, rng, tag
        self.vocab = vocab(keys)
        self.ctx = D.Ctx(rng, corpus, set(keys))
        self.n = 0
        self.seen: set[str] = set()

    def vocab_for(self, lines: list[str]) -> dict:
        """The level's vocabulary; on a buffer longer than the screen the search treats views that differ
        only in scrolling as one, which keeps it fast."""
        if len(lines) <= 22:
            return self.vocab
        return {**self.vocab, "merge_topline": True}

    def _id(self) -> str:
        self.n += 1
        return f"{self.tag}#{self.n}"

    # Candidates ------------------------------------------------------------------------------------------

    def move_candidates(self, drill: Drill, k: int) -> list[dict]:
        out = []
        for _ in range(k * 4):
            if len(out) >= k:
                break
            lo, hi = MOVE_SIZE.get(drill.name, (4, 15))
            sn = self.ctx.snippet(lo=lo, hi=hi)
            if not sn:
                continue
            cur = D.start_cursor(self.rng, sn.lines)
            if drill.name in ("G", "{n}j", "HML", "Ctrl-d", "`a") and self.rng.random() < 0.5:
                cur = (self.rng.randrange(len(sn.lines)), 0)
            job = {"id": self._id(), "kind": "expand", "vocab": self.vocab_for(sn.lines), "lines": sn.lines,
                   "cursor": [cur[0] + 1, cur[1] + 1], "limit": EXPAND_LIMIT}
            marks = None
            if drill.name == "`a":
                spots = [(l, m.start()) for l, line in enumerate(sn.lines) if abs(l - cur[0]) >= 8
                         for m in re.finditer(r"\b\w", line)]
                if not spots:
                    continue
                marks = {}
                for name in "ab"[:self.rng.choice([1, 2])]:
                    l, c = self.rng.choice(spots)
                    marks[name] = [l + 1, c + 1]
                job["marks"] = marks
            out.append({"drill": drill, "sn": sn, "cursor": cur, "marks": marks, "job": job})
        return out

    def edit_candidates(self, drill: Drill, k: int) -> list[dict]:
        out = []
        for _ in range(k * 15):
            if len(out) >= k:
                break
            try:
                plan = drill.build(self.ctx)
            except (ValueError, IndexError):
                plan = None
            if not plan or (plan.keep_expect and plan.lines == plan.expect) or "\n".join(plan.lines) + "\n" in self.seen:
                continue
            if plan.fixed is not None:
                out.append({"drill": drill, "plan": plan, "jobs": []})
                continue
            jobs = []
            for variant in plan.variants:
                steps = []
                for alts in variant:
                    js = []
                    for a in alts:
                        legs = a.all_legs()
                        if not all(leg.cols for leg in legs):
                            continue
                        js.append({"legs": [{"targets": [[l + 1, c + 1] for l, c in leg.cols],
                                             "keys": verify.par_keys(leg.par)[0] if leg.par else "",
                                             "jump": leg.jump}
                                            for leg in legs],
                                   "cost": sum(par_cost(leg.par) for leg in legs if leg.par)})
                    steps.append({"alts": js})
                if all(s["alts"] for s in steps):
                    job = {"id": self._id(), "kind": "route", "vocab": self.vocab_for(plan.lines), "lines": plan.lines,
                           "cursor": [plan.cursor[0] + 1, plan.cursor[1] + 1], "limit": ROUTE_LIMIT,
                           "steps": steps}
                    if plan.extra.get("marks"):
                        job["marks"] = plan.extra["marks"]
                    jobs.append(job)
            if jobs:
                out.append({"drill": drill, "plan": plan, "jobs": jobs})
        return out

    # Evaluation ------------------------------------------------------------------------------------------

    def eval_move(self, cand: dict, res: dict) -> dict | None:
        drill, sn = cand["drill"], cand["sn"]
        rx = re.compile(drill.focus)
        options = []
        for l, c, cost, path in sorted(res.get("reach", [])):
            li, ci = l - 1, c - 1
            if (li, ci) == cand["cursor"] or ci >= len(sn.lines[li]) or sn.lines[li][ci] == " ":
                continue
            toks = tokens(path)
            commands = [t for t in toks if not t.startswith('"') and t != "<CR>"]
            if not (2 <= len(toks) <= 7 and len(commands) <= 5) or cost > 85:
                continue
            if drill.all_tokens:
                if not all(rx.match(t) for t in toks) or len(toks) > 4:
                    continue
            elif not any(rx.match(t) for t in toks):
                continue
            if drill.name in ("G", "{n}j") and abs(li - cand["cursor"][0]) < 3:
                continue
            # Targets are where a word or a run of punctuation starts or ends, as an eye picks them.
            line = sn.lines[li]
            here, prev, nxt = cls(line[ci]), cls(line[ci - 1]) if ci else 0, cls(line[ci + 1]) if ci + 1 < len(line) else 0
            if here == prev and here == nxt:
                continue
            options.append((li, ci, path, 3 if here != prev else 1))
        if not options:
            return None
        li, ci, path, _ = self.rng.choices(options, weights=[o[3] for o in options])[0]
        rep = {"drill": drill.name, "goal": describe_target(sn.lines, li, ci), "source": sn.source,
               "start": sn.text(), "cursor": [cand["cursor"][0] + 1, cand["cursor"][1] + 1],
               "target": [li + 1, ci + 1], "par": path}
        if cand.get("marks"):
            rep["marks"] = cand["marks"]
            rep["goal"] = rep["goal"][:-1] + " " + D.and_list(
                [f"Mark `{k}` is on line {v[0]}" for k, v in sorted(cand["marks"].items())]) + "."
        return rep

    def eval_edit(self, cand: dict, results: dict) -> dict | None:
        plan, drill = cand["plan"], cand["drill"]
        options = []
        if plan.fixed is not None:
            options.append((par_cost(plan.fixed), 0, plan.fixed))
        for job in cand["jobs"]:
            res = results.get(job["id"])
            if not res or not res["ok"] or res["mode"] not in ("n", "nt") or res["lines"] != plan.expect:
                continue
            variant = plan.variants[[j["id"] for j in cand["jobs"]].index(job["id"])]
            parts = []
            for step, routes, pick in zip(variant, res["routes"], res["picks"]):
                alts = [a for a in step if all(leg.cols for leg in a.all_legs())]
                for leg, route in zip(alts[pick - 1].all_legs(), routes):
                    if route:
                        parts.append(route)
                    if leg.par:
                        parts.append(leg.par)
            if plan.suffix:
                parts.append(plan.suffix)
            par = " ".join(parts)
            options.append((par_cost(par), len(options), par))
        if not options:
            return None
        low = min(o[0] for o in options)
        par = next(p for c, i, p in options if c < low + MARGIN)
        rx = re.compile(drill.focus)
        if not any(rx.search(t) for t in tokens(par)):
            return None
        if len(verify.par_keys(par)[0]) > 90:
            return None
        rep = {"drill": drill.name, "goal": plan.goal, "source": plan.source,
               "start": "\n".join(plan.lines) + "\n", "cursor": [plan.cursor[0] + 1, plan.cursor[1] + 1]}
        if plan.keep_expect:
            rep["expect"] = "\n".join(plan.expect) + "\n"
        rep.update(plan.extra)
        rep["par"] = par
        return rep

    # Filling ---------------------------------------------------------------------------------------------

    def fill(self, slots: list[str], rounds: int = 6, spare: list[str] | None = None) -> list[dict | None]:
        """Reps for the slots. A slot still empty after half the rounds takes the next drill of `spare`
        instead (a drill whose own key is rarely the easiest route with these keys)."""
        reps: list[dict | None] = [None] * len(slots)
        slots = list(slots)
        swaps = 0
        for rnd in range(rounds):
            pending = [i for i, r in enumerate(reps) if r is None]
            if not pending:
                break
            if spare and rnd >= rounds // 2:
                for i in pending:
                    slots[i] = spare[swaps % len(spare)]
                    swaps += 1
            k = 3 + 2 * (rnd % (rounds // 2 if spare else rounds))
            cands = {}
            jobs = []
            for i in pending:
                drill = DRILLS[slots[i]]
                cs = self.move_candidates(drill, k) if drill.kind == "move" else self.edit_candidates(drill, k)
                cands[i] = cs
                for c in cs:
                    jobs += [c["job"]] if "job" in c else c["jobs"]
            results = run_lua(jobs)
            chosen = {}
            for i in pending:
                for c in cands[i]:
                    rep = self.eval_move(c, results[c["job"]["id"]]) if "job" in c else self.eval_edit(c, results)
                    if rep and rep["start"] not in self.seen:
                        rep["_id"], rep["_keys"] = self._id(), self.keys
                        chosen.setdefault(i, []).append(rep)
            # Check the best candidate of each slot, and a spare in case it fails.
            trial = [r for i in chosen for r in chosen[i][:2]]
            bad = check_reps(trial)
            for i, rs in chosen.items():
                for r in rs[:2]:
                    if r["_id"] not in bad and r["start"] not in self.seen:
                        reps[i] = r
                        self.seen.add(r["start"])
                        break
        return reps


# ---------------------------------------------------------------------------------------------------------
# Levels


def seed_for(seed: int, name: str) -> int:
    return zlib.crc32(f"{seed}:{name}".encode())


def balanced(items: list, size: int) -> list[list]:
    n = -(-len(items) // size)
    k, r = divmod(len(items), n)
    out, i = [], 0
    for j in range(n):
        m = k + (1 if j < r else 0)
        out.append(items[i:i + m])
        i += m
    return out


def blocked_slots(drills: list[str], count: int) -> list[str]:
    per = [count // len(drills) + (1 if i < count % len(drills) else 0) for i in range(len(drills))]
    return [d for d, n in zip(drills, per) for _ in range(n)]


def mixed_slots(rng: random.Random, new: list[str], old: list[str], count: int) -> list[str]:
    n_new = count if not old else (count * 5 + 7) // 8
    picked = rng.sample(old, min(len(old), count - n_new)) if old else []
    pool = [new[i % len(new)] for i in range(n_new)] + [picked[i % len(picked)] for i in range(count - n_new)]
    for _ in range(200):
        rng.shuffle(pool)
        if all(not (pool[i] == pool[i + 1] == pool[i + 2]) for i in range(len(pool) - 2)):
            break
    return pool


def ghost(n: int, total: int) -> tuple[float, float]:
    """Seconds a key and seconds of thought for the ghost on Jungle level n (1-based) of total: from 0.2 and
    0.6 on the first level to 0.12 and none on the last."""
    f = (n - 1) / (total - 1)
    return round(0.20 - 0.08 * f, 3), round(0.6 * (1 - f), 2)


def jungle_levels(seed: int) -> list[dict]:
    levels, older = [], []
    for sec, title, drills in SECTIONS:
        chunks = balanced(drills, 4)
        specs = []
        for j, chunk in enumerate(chunks, 1):
            specs.append(("blocked", f"0{j}-blocked", f"Blocked: {' · '.join(DRILLS[d].title for d in chunk)}",
                          chunk, blocked_slots(chunk, 16)))
        specs.append(("serial", f"0{len(chunks) + 1}-serial", f"Serial: {title.lower()} in order", drills,
                      [drills[i % len(drills)] for i in range(16)]))
        n = len(chunks) + 2
        for phase, label in (("mixed", "Mixed"), ("ghost", "Against the ghost")):
            rng = random.Random(seed_for(seed, f"{sec}-{phase}-slots"))
            slots = mixed_slots(rng, drills, older, 16)
            what = f"{title.lower()} with what came before" if older else title.lower()
            specs.append((phase, f"0{n}-{phase}", f"{label}: {what}", sorted(set(slots), key=slots.index), slots))
            n += 1
        for phase, fname, ltitle, used, slots in specs:
            req = sorted({l for d in set(slots) for l in DRILLS[d].lessons}, key=lesson_num)
            levels.append({"track": "vim-jungle", "section": sec, "section_title": title, "file": fname,
                           "title": ltitle, "phase": phase, "slots": slots, "requires": req,
                           "keys": keys_upto(req[-1]), "drills": sorted(set(slots), key=slots.index)})
        older += drills
    for i, lv in enumerate(levels, 1):
        lv["number"] = i
        lv["ghost_per_key"], lv["ghost_pause"] = ghost(i, len(levels))
    return levels


def get_there_levels(seed: int) -> list[dict]:
    levels = []
    for i, (fname, title, drills, upto, why) in enumerate(GET_THERE, 1):
        rng = random.Random(seed_for(seed, f"get-there-{fname}-slots"))
        slots = [drills[j % len(drills)] for j in range(20)]
        if len(drills) > 1:
            rng.shuffle(slots)
        req = sorted({l for d in drills for l in DRILLS[d].lessons} | {f"{BASICS}/{upto:02d}"}, key=lesson_num)
        levels.append({"track": "get-there", "section": None, "file": fname, "title": title, "phase": "mixed",
                       "slots": slots, "requires": req, "keys": keys_upto(f"{BASICS}/{upto:02d}"),
                       "drills": drills, "number": i, "ghost_per_key": 0.2, "ghost_pause": 0.6, "why": why})
    return levels


PHASE_WHY = {
    "blocked": "One pattern at a time, four reps in a row, until the keys come without thinking.",
    "serial": "Every pattern of the section in a fixed order: you know what comes next, so go for speed.",
    "mixed": "The section's patterns shuffled in with older ones: choose the keys for each rep, then type them.",
    "ghost": "Mixed reps against a faster ghost: it types the par keys with less time to think.",
}

# ---------------------------------------------------------------------------------------------------------
# TOML


def t_str(s: str) -> str:
    if "'" not in s and "\n" not in s:
        return f"'{s}'"
    return json.dumps(s)


def t_multi(s: str) -> str:
    if "'''" not in s:
        return "'''\n" + s + "'''"
    return '"""\n' + s.replace("\\", "\\\\").replace('"""', '\\"\\"\\"') + '"""'


def t_list(xs) -> str:
    return "[" + ", ".join(t_str(x) if isinstance(x, str) else json.dumps(x) for x in xs) + "]"


def level_toml(lv: dict, reps: list[dict], seed: int) -> str:
    out = [f"id = {t_str(lv['id'])}", f"title = {t_str(lv['title'])}", 'kind = "practice"',
           f"phase = {t_str(lv['phase'])}", f"requires = {t_list(lv['requires'])}", f"drills = {t_list(lv['drills'])}",
           f"keys = {t_list(lv['keys'])}", f"ghost_per_key = {lv['ghost_per_key']}",
           f"ghost_pause = {lv['ghost_pause']}", f"seed = {seed}",
           f"why = {t_str(lv.get('why') or PHASE_WHY[lv['phase']])}",
           "# Generated by tools/vim/generate.py; regenerate instead of editing by hand."]
    for r in reps:
        out += ["", "[[rep]]", f"drill = {t_str(r['drill'])}", f"goal = {t_str(r['goal'])}",
                f"source = {t_str(r['source'])}", f"start = {t_multi(r['start'])}",
                f"cursor = {json.dumps(r['cursor'])}"]
        if "expect" in r:
            out.append(f"expect = {t_multi(r['expect'])}")
        for k in ("target", "file", "alternate", "marks", "windows", "end_file", "end_alternate", "layout",
                  "end_window", "tabs", "top_line", "equal"):
            if k in r:
                v = r[k]
                if isinstance(v, dict):
                    v = "{ " + ", ".join(f"{a} = {json.dumps(b)}" for a, b in sorted(v.items())) + " }"
                elif isinstance(v, str):
                    v = t_str(v)
                else:
                    v = json.dumps(v)
                out.append(f"{k} = {v}")
        out.append(f"par = {t_str(r['par'])}")
        if "files" in r:
            out.append("[rep.files]")
            out += [f"{json.dumps(name)} = {t_multi(text)}" for name, text in sorted(r["files"].items())]
        if "expect_files" in r:
            out.append("[rep.expect_files]")
            out += [f"{json.dumps(name)} = {t_multi(text)}" for name, text in sorted(r["expect_files"].items())]
    text = "\n".join(out) + "\n"
    parsed = tomllib.loads(text)
    assert [x["par"] for x in parsed["rep"]] == [r["par"] for r in reps]
    assert [x["start"] for x in parsed["rep"]] == [r["start"] for r in reps]
    return text


TRACK_TOML = {
    "vim-jungle": '''id = "vim-jungle"
title = "Vim Jungle"
kind = "practice"
practice_for = "vim-basics"
summary = "Muscle memory for every Vim Basics section: each pattern blocked, then in order, then mixed with older ones, then against the ghost."
engine = "browser"
stock = true   # stock Vim and Neovim behaviour only; verified in `nvim --clean`
generated = "python3 tools/vim/generate.py levels --track vim-jungle"
''',
    "get-there": '''id = "get-there"
title = "Get there"
kind = "practice"
practice_for = "vim-basics"
summary = "Navigation only: land on the highlighted target with the easiest route the motions so far allow."
engine = "browser"
stock = true   # stock Vim and Neovim behaviour only; verified in `nvim --clean`
generated = "python3 tools/vim/generate.py levels --track get-there"
''',
}

SECTION_SUMMARY = {
    "01-moving-around": "h j k l, words, the ends of the line, top and bottom, counts.",
    "02-small-edits": "Insert at the ends, open lines, one-key fixes, and `.` to repeat them.",
    "03-operators": "Delete, change, yank and put with motions, counts and to the end of the line.",
    "04-find-in-a-line": "f t and their repeats, then deleting and changing up to a character.",
    "05-text-objects": "Words, WORDs, strings, brackets, blocks, paragraphs and tags.",
    "06-search-and-jumps": "Search, the word under the cursor, brackets, paragraphs, the screen, marks and `''`.",
    "07-visual-mode": "Lines, characters and blocks: indent, change case, insert and append on many lines.",
    "08-insert-mode-keys": "Delete a word back, paste a register and complete a word while typing.",
    "09-registers-and-macros": "A macro over jagged lines, and a yank that survives a delete.",
    "10-the-command-line": "Substitute on a line, in a range and everywhere, `:g`, `:norm`, `:m` and `:t`.",
    "11-jump-and-change-lists": "Back with `Ctrl-o` and `g;`, and search offsets.",
    "12-windows-buffers-and-files": "Splits, closing and moving windows, buffers, the alternate file, `gf` and `%:h`.",
}


def write_levels(track: str, seed: int, corpus: Corpus, log=print, only: str | None = None) -> int:
    levels = jungle_levels(seed) if track == "vim-jungle" else get_there_levels(seed)
    base = TRACKS / track
    base.mkdir(parents=True, exist_ok=True)
    (base / "_track.toml").write_text(TRACK_TOML[track])
    total = 0
    for lv in levels:
        sec = lv["section"]
        lid = f"{track}/{sec[:2]}-{lv['file'][:2]}" if sec else f"{track}/{lv['file'][:2]}"
        if only and not any(o in lid for o in only.split(",")):
            continue
        folder = base / sec if sec else base
        folder.mkdir(exist_ok=True)
        if sec:
            (folder / "_section.toml").write_text(
                f'id = "{sec[:2]}"\ntitle = {t_str(lv["section_title"])}\nsummary = {t_str(SECTION_SUMMARY[sec])}\n')
            lv["id"] = f"{track}/{sec[:2]}-{lv['file'][:2]}"
        else:
            lv["id"] = f"{track}/{lv['file'][:2]}"
        lseed = seed_for(seed, lv["id"])
        b = Builder(corpus, lv["keys"], random.Random(lseed), lv["id"])
        reps = b.fill(lv["slots"], spare=lv["drills"])
        # Check the level the way the CLI checks a track: all its reps in one Neovim, one after another.
        # A rep that only fails there (state one rep leaves for the next) is made again.
        for _ in range(2):
            bad = check_reps([r for r in reps if r], together=True)
            redo = [i for i, r in enumerate(reps) if r and r["_id"] in bad]
            if not redo:
                break
            for i in redo:
                b.seen.discard(reps[i]["start"])
            again = b.fill([reps[i]["drill"] for i in redo], spare=lv["drills"])
            for i, r in zip(redo, again):
                reps[i] = r
        missing = [lv["slots"][i] for i, r in enumerate(reps) if r is None]
        got = [r for r in reps if r]
        if not got:
            log(f"{lv['id']}: no reps, not written")
            continue
        (folder / f"{lv['file']}.toml").write_text(level_toml(lv, got, lseed))
        total += len(got)
        log(f"{lv['id']}: {len(got)}/{len(reps)} reps" + (f" (missing {', '.join(missing)})" if missing else ""))
    return total


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    lv = sub.add_parser("levels", help="rewrite the practice tracks")
    lv.add_argument("--track", choices=["vim-jungle", "get-there"], action="append")
    lv.add_argument("--seed", type=int, default=1)
    lv.add_argument("--only", help="regenerate just these levels: comma-separated parts of level ids (11-, 12-04)")
    rp = sub.add_parser("reps", help="print fresh checked reps as JSON")
    rp.add_argument("--drill", action="append", required=True)
    rp.add_argument("--upto", required=True, help="the last Vim Basics lesson passed, e.g. vim-basics/21")
    rp.add_argument("--count", type=int, default=10)
    rp.add_argument("--seed", type=int, default=0)
    rp.add_argument("--weights", default="", help="drill=weight,... (weak drills higher)")
    sub.add_parser("drills", help="list the drills as JSON")
    args = ap.parse_args()
    if args.cmd == "drills":
        print(json.dumps([{"name": d.name, "title": d.title, "kind": d.kind, "lessons": d.lessons,
                           "section": next((s for s, _, ds in SECTIONS if d.name in ds), "06-search-and-jumps")}
                          for d in DRILLS.values()],
                         indent=1))
        return 0
    corpus = Corpus()
    if args.cmd == "levels":
        total = 0
        for track in args.track or ["vim-jungle", "get-there"]:
            total += write_levels(track, args.seed, corpus, log=lambda s: print(s, flush=True), only=args.only)
        print(f"{total} reps written")
        return 0
    unknown = [d for d in args.drill if d not in DRILLS]
    if unknown:
        raise SystemExit(f"unknown drills: {', '.join(unknown)} (see `generate.py drills`)")
    keys = keys_upto(args.upto)
    taught = {l for l, _ in basics_lessons()[:[l for l, _ in basics_lessons()].index(args.upto) + 1]}
    drills = [d for d in args.drill if set(DRILLS[d].lessons) <= taught]
    if not drills:
        raise SystemExit("none of these drills is unlocked by " + args.upto)
    weights = dict((kv.split("=")[0], float(kv.split("=")[1])) for kv in args.weights.split(",") if kv)
    rng = random.Random(args.seed)
    slots = rng.choices(drills, weights=[weights.get(d, 1.0) for d in drills], k=args.count)
    reps = Builder(corpus, keys, rng, f"reps-{args.seed}").fill(slots)
    out = [{k: v for k, v in r.items() if not k.startswith("_")} for r in reps if r]
    print(json.dumps(out, indent=1))
    return 0 if len(out) == len(slots) else 1


if __name__ == "__main__":
    sys.exit(main())
