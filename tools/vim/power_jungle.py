#!/usr/bin/env python3
"""Power Jungle: the practice track for Vim Power, generated from real code in this repository.

    python3 tools/vim/power_jungle.py                 # every section, seed 1
    python3 tools/vim/power_jungle.py --only 01-      # one section
    python3 tools/vim/verify.py power-jungle

Same levels as Vim Jungle (blocked, serial, mixed, against the ghost; see README.md) and the same
checks. The difference is the pars: Power drills are about one specific key, so the par is fixed by the
drill (`23j`, `d4j`, `<C-f>`, `gd`) instead of searched, and `verify.py`, `par_search.py` and the browser
check judge it afterwards. The result of each rep (the text, the cursor, the first line on screen) is
whatever Neovim leaves behind after the par, and the drill's `want` function says whether that is what the
drill means (`gd` must land on the line that declares the name).
"""
import argparse
import json
import pathlib
import random
import re
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import generate as G  # noqa: E402
from corpus import Corpus  # noqa: E402

ROOT = G.ROOT
TRACK = "power-jungle"
POWER = "vim-power"
RUNNER = ROOT / "tools" / "vim" / "run_reps.lua"


# ---------------------------------------------------------------------------------------------------------
# What a rep needs


class Skip(Exception):
    """This candidate does not fit the drill; try another snippet."""


class Rep:
    def __init__(self, drill, goal, sn, cursor, par, edit=False, top=False, want=None):
        self.drill, self.goal, self.sn, self.cursor, self.par = drill, goal, sn, cursor, par
        self.edit, self.top, self.want = edit, top, want  # want(out) -> bool: the outcome means what the goal says
        self.out = None


def code(s: str) -> str:
    return G.D.code(s)


def snippet(rng, corpus, lo, hi, langs=None, anywhere=False):
    sn = corpus.snippet(rng, langs, lo, hi, anywhere=anywhere)
    if not sn:
        raise Skip
    return sn


def start_at(rng, lines, line=None, col_word=True):
    """(line, col), both 1-based: on the first character of a word, or the start of the line."""
    li = line if line is not None else rng.randrange(len(lines))
    words = [m.start() for m in re.finditer(r"\b\w", lines[li])]
    return li + 1, (rng.choice(words) + 1 if words and col_word else 1)


def label(line: str) -> str:
    text = " ".join(line.split())
    return code(text if len(text) <= 44 else text[:43].rstrip() + "…")


def unique_text(lines, li) -> bool:
    t = lines[li].strip()
    return len(t) >= 6 and sum(1 for l in lines if l.strip() == t) == 1


def run_reps(reps: list[Rep]) -> None:
    """Type every par into a clean Neovim and keep what it leaves behind."""
    jobs = []
    for i, r in enumerate(reps):
        jobs.append({"id": str(i), "lines": r.sn.lines, "cursor": list(r.cursor), "keys": G.verify.par_keys(r.par)[0]})
    with tempfile.TemporaryDirectory() as d:
        inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
        inp.write_text(json.dumps(jobs))
        subprocess.run(["nvim", "--clean", "--headless", "-l", str(RUNNER), str(inp), str(out)], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=600)
        for r, o in zip(reps, json.loads(out.read_text())):
            r.out = o


def to_dict(r: Rep) -> dict | None:
    o = r.out
    if not o or o.get("error") or o.get("mode") not in ("n", "nt"):
        return None
    if r.want and not r.want(o):
        return None
    d = {"drill": r.drill, "goal": r.goal, "source": r.sn.source, "start": "\n".join(r.sn.lines) + "\n",
         "cursor": list(r.cursor)}
    if r.edit:
        if o["lines"] == r.sn.lines:
            return None
        d["expect"] = "\n".join(o["lines"]) + "\n"
    else:
        d["target"] = list(o["cursor"])
        if list(o["cursor"]) == list(r.cursor):
            return None
    if r.top:
        d["top_line"] = o["topline"]
    d["par"] = r.par
    return d


# ---------------------------------------------------------------------------------------------------------
# Section 01: no counting lines


def n_move(rng, corpus):
    sn = snippet(rng, corpus, 26, 40)
    n = len(sn.lines)
    a = rng.randrange(n)
    dist = rng.randint(6, min(23, n - 2))
    down = rng.random() < 0.5
    b = a + dist if down else a - dist
    if not 0 <= b < n or not unique_text(sn.lines, b):
        raise Skip
    cur = start_at(rng, sn.lines, a)
    par = f"{dist}{'j' if down else 'k'}"
    want = lambda o: o["cursor"][0] == b + 1  # noqa: E731
    return Rep("{n}j", f"Onto the line {label(sn.lines[b])}.", sn, cur, par, want=want)


def _span(rng, corpus, lo=2, hi=12):
    sn = snippet(rng, corpus, 20, 40)
    n = len(sn.lines)
    a = rng.randrange(n)
    dist = rng.randint(lo, hi)
    down = rng.random() < 0.6
    b = a + dist if down else a - dist
    if not 0 <= b < n or not unique_text(sn.lines, b) or not sn.lines[a].strip():
        raise Skip
    return sn, a, b, dist, down


def d_nj(rng, corpus):
    sn, a, b, dist, down = _span(rng, corpus)
    where = "down" if down else "up"
    return Rep("d{n}j", f"Delete this line and every line {where} to {label(sn.lines[b])}, that one too.", sn,
               start_at(rng, sn.lines, a), f"d{dist}{'j' if down else 'k'}", edit=True)


def y_nj(rng, corpus):
    sn, a, b, dist, down = _span(rng, corpus, 2, 9)
    if not down:
        raise Skip
    return Rep("y{n}j", f"Copy this line and every line down to {label(sn.lines[b])}, and paste the copy above this line.",
               sn, start_at(rng, sn.lines, a), f"y{dist}j P", edit=True)


def pages(rng, corpus):
    sn = snippet(rng, corpus, 50, 60, anywhere=True)
    n = len(sn.lines)
    kind = rng.choice(["fwd1", "fwd2", "back1", "back2"])
    if kind.startswith("fwd"):
        k = int(kind[-1])
        cur = start_at(rng, sn.lines, rng.randrange(0, 6))
        return Rep("Ctrl-f", "Page forward" + (" once." if k == 1 else " twice."), sn, cur,
                   "<C-f>" if k == 1 else "2<C-f>", top=True)
    k = int(kind[-1])
    cur = start_at(rng, sn.lines, rng.randrange(n - 6, n))
    return Rep("Ctrl-b", "Page back" + (" once." if k == 1 else " twice."), sn, cur,
               "<C-b>" if k == 1 else "2<C-b>", top=True)


def scrolls(rng, corpus):
    sn = snippet(rng, corpus, 50, 60, anywhere=True)
    n = rng.randint(2, 12)
    kind = rng.choice(["down", "up", "bottom"])
    if kind == "down":
        cur = start_at(rng, sn.lines, rng.randrange(0, 12))
        return Rep("Ctrl-e", f"Scroll the screen down {n} lines.", sn, cur, f"{n}<C-e>", top=True)
    cur = start_at(rng, sn.lines, rng.randrange(25, 40))
    if kind == "up":
        return Rep("Ctrl-y", f"Put this line at the top of the screen, then scroll up {n} lines.", sn, cur,
                   f"zt {n}<C-y>", top=True)
    return Rep("Ctrl-e", f"Put this line at the bottom of the screen, then scroll down {n} lines.", sn, cur,
               f"zb {n}<C-e>", top=True)


def z_place(rng, corpus):
    sn = snippet(rng, corpus, 50, 60, anywhere=True)
    n = len(sn.lines)
    kind = rng.choice(["z<CR>", "z.", "z-", "go<CR>", "go.", "go-"])
    where = {"<CR>": "at the top of", ".": "in the middle of", "-": "at the bottom of"}
    if kind.startswith("go"):
        li = rng.randrange(20, n - 8)
        if not unique_text(sn.lines, li):
            raise Skip
        z = kind[2:]
        return Rep("z<CR>", f"Go to {label(sn.lines[li])} and put it {where[z]} the screen.", sn,
                   start_at(rng, sn.lines, rng.randrange(0, 8)), f"{li + 1}z{z}", top=True)
    li = rng.randrange(25, n - 8)
    if not sn.lines[li].strip():
        raise Skip
    cur = (li + 1, rng.randint(1, max(1, len(sn.lines[li]))))
    return Rep("z<CR>", f"Put this line {where[kind[1:]]} the screen, with the cursor on its first word.", sn, cur, kind,
               top=True)


# ---------------------------------------------------------------------------------------------------------
# Section 02: places you have been


def far_word(rng, lines, a):
    """A word that appears on exactly one line (even inside another word), 8 or more lines from a: (line, word)."""
    out = []
    for li, line in enumerate(lines):
        if abs(li - a) < 8:
            continue
        for m in re.finditer(r"[A-Za-z_][A-Za-z0-9_]{4,}", line):
            w = m.group()
            if sum(1 for l in lines if w in l) == 1 and not re.search(r"[A-Z]", w[1:]):
                out.append((li, w))
    if not out:
        raise Skip
    return rng.choice(out)


def trips(rng, corpus):
    sn = snippet(rng, corpus, 24, 40)
    a = rng.randrange(len(sn.lines))
    if not sn.lines[a].strip():
        raise Skip
    b, w = far_word(rng, sn.lines, a)
    cur = start_at(rng, sn.lines, a)
    if rng.random() < 0.5:
        par = f'A " // a" <Esc> / "{w}" <CR> A " // b" <Esc> <C-o> A " // c" <Esc>'
        goal = f"Add `// a` at the end of this line and `// b` at the end of the line with `{w}`, then come back and add `// c` here."
    else:
        par = f'/ "{w}" <CR> dd <C-o> dd'
        goal = f"Delete the line with `{w}`, then come back and delete this line too."
    return Rep("Ctrl-o", goal, sn, cur, par, edit=True)


def gd_move(rng, corpus):
    sn = snippet(rng, corpus, 14, 36, langs=["rust"])
    decls = [(li, m.group(2)) for li, l in enumerate(sn.lines) if (m := re.match(r"\s*let (mut )?([a-z_][a-z0-9_]*)\b", l))]
    rng.shuffle(decls)
    for li, name in decls:
        uses = [u for u in range(li + 3, len(sn.lines)) if re.search(rf"(?<![\w]){name}(?![\w])", sn.lines[u])]
        first = [u for u in range(len(sn.lines)) if re.search(rf"(?<![\w]){name}(?![\w])", sn.lines[u])][0]
        if uses and first == li and len(name) >= 3:
            u = rng.choice(uses)
            col = re.search(rf"(?<![\w]){name}(?![\w])", sn.lines[u]).start() + 1
            want = lambda o, li=li: o["cursor"][0] == li + 1  # noqa: E731
            return Rep("gd", f"To where {code(name)} is declared.", sn, (u + 1, col), "gd", want=want)
    raise Skip


def gi_back(rng, corpus):
    sn = snippet(rng, corpus, 14, 40)
    a = rng.randrange(len(sn.lines))
    if not sn.lines[a].strip():
        raise Skip
    first = rng.choice([" // see", " // TODO", " // note", " // fix"])
    rest = rng.choice([" below", " later", " here", " now"])
    where = rng.choice(["G", "gg", "/", "}"])
    if where == "/":
        b, w = far_word(rng, sn.lines, a)
        move, phrase = f'/ "{w}" <CR>', f"the line with `{w}`"
    else:
        move, phrase = where, {"G": "the last line", "gg": "the first line", "}": "the next blank line"}[where]
    return Rep("gi", f"Add `{first}` at the end of this line, go to {phrase}, then come back and add `{rest}` right after it.",
               sn, start_at(rng, sn.lines, a), f'A "{first}" <Esc> {move} gi "{rest}" <Esc>', edit=True)


def change_marks(rng, corpus):
    sn = snippet(rng, corpus, 26, 40)
    a = rng.randrange(0, 8)
    if not sn.lines[a].strip() or not sn.lines[a + 1].strip():
        raise Skip
    dist = rng.randint(6, min(18, len(sn.lines) - a - 4))
    base = f"yj {dist}j p"
    kind = rng.choice(["first", "last", "norm", "append"])
    cur = start_at(rng, sn.lines, a)
    if kind == "first":
        return Rep("`[", "Copy this line and the next, paste them below, and jump to the first line you pasted.",
                   sn, cur, base + " `[")
    if kind == "last":
        return Rep("']", "Copy this line and the next, paste them below, and jump to the last line you pasted.",
                   sn, cur, base + " ']")
    if kind == "norm":
        return Rep("'[,']", "Copy this line and the next, paste them below, and put `// ` before each pasted line.",
                   sn, cur, base + ''' ":'[,']norm I// " <CR>''', edit=True)
    return Rep("'[,']", "Copy this line and the next, paste them below, and put `;` at the end of each pasted line.",
               sn, cur, base + ''' ":'[,']norm A;" <CR>''', edit=True)


# ---------------------------------------------------------------------------------------------------------
# Drills and levels


class Drill:
    def __init__(self, name, title, lessons, build):
        self.name, self.title, self.lessons, self.build = name, title, [f"{POWER}/{n:02d}" for n in lessons], build


SECTIONS = [
    ("01-no-counting-lines", "No counting lines", [
        Drill("{n}j", "23j 12k", [1], n_move),
        Drill("d{n}j", "d4j", [1], d_nj),
        Drill("y{n}j", "y3j P", [1], y_nj),
        Drill("Ctrl-f", "Ctrl-f Ctrl-b", [2], pages),
        Drill("Ctrl-e", "Ctrl-e Ctrl-y", [3], scrolls),
        Drill("z<CR>", "z<CR> z. z-", [4], z_place),
    ]),
    ("02-places-you-have-been", "Places you have been", [
        Drill("Ctrl-o", "Ctrl-o", [6], trips),
        Drill("gd", "gd", [7], gd_move),
        Drill("gi", "gi", [8], gi_back),
        Drill("`[", "`[ '] :'[,']", [9], change_marks),
    ]),
]
DRILLS = {d.name: d for _, _, ds in SECTIONS for d in ds}
SECTION_SUMMARY = {
    "01-no-counting-lines": "Counts read off the margin, pages, scrolling under the cursor and placing the line.",
    "02-places-you-have-been": "Round trips with `Ctrl-o`, `gd`, `gi` and the marks of the text you just changed.",
}
TRACK_TOML = '''id = "power-jungle"
title = "Power Jungle"
kind = "practice"
practice_for = "vim-power"
summary = "Muscle memory for every Vim Power section: each pattern blocked, then in order, then mixed with older ones, then against the ghost."
engine = "browser"
stock = true   # stock Vim and Neovim behaviour only; verified in `nvim --clean`
generated = "python3 tools/vim/power_jungle.py"
published = true
'''


def power_lessons() -> list[tuple[str, list[str]]]:
    out = []
    for path in sorted((G.TRACKS / POWER).rglob("*.toml"), key=G.par_search.natural):
        if not path.name.startswith("_"):
            lesson = tomllib.loads(path.read_text())
            out.append((lesson["id"], lesson.get("new_keys", [])))
    return out


def keys_upto(lesson: str) -> list[str]:
    keys = G.keys_upto(G.basics_lessons()[-1][0])
    for lid, new in power_lessons():
        keys += [k for k in new if k not in keys]
        if lid == lesson:
            return keys
    raise SystemExit(f"no lesson {lesson}")


def levels(seed: int) -> list[dict]:
    out, older = [], []
    for sec, title, drills in SECTIONS:
        names = [d.name for d in drills]
        specs = []
        chunks = G.balanced(names, 3)
        for j, chunk in enumerate(chunks, 1):
            specs.append(("blocked", f"0{j}-blocked", f"Blocked: {' · '.join(DRILLS[d].title for d in chunk)}", chunk,
                          G.blocked_slots(chunk, 16)))
        specs.append(("serial", f"0{len(chunks) + 1}-serial", f"Serial: {title.lower()} in order", names,
                      [names[i % len(names)] for i in range(16)]))
        n = len(chunks) + 2
        for phase, label_ in (("mixed", "Mixed"), ("ghost", "Against the ghost")):
            rng = random.Random(G.seed_for(seed, f"{sec}-{phase}-slots"))
            slots = G.mixed_slots(rng, names, older, 16)
            what = f"{title.lower()} with what came before" if older else title.lower()
            specs.append((phase, f"0{n}-{phase}", f"{label_}: {what}", sorted(set(slots), key=slots.index), slots))
            n += 1
        for phase, fname, ltitle, used, slots in specs:
            req = sorted({l for d in set(slots) for l in DRILLS[d].lessons})
            out.append({"section": sec, "section_title": title, "file": fname, "title": ltitle, "phase": phase,
                        "slots": slots, "requires": req, "keys": keys_upto(req[-1]),
                        "drills": sorted(set(slots), key=slots.index)})
        older += names
    for i, lv in enumerate(out, 1):
        lv["number"] = i
        lv["ghost_per_key"], lv["ghost_pause"] = G.ghost(i, len(out))
    return out


COUNTER = [0]


def fill(lv: dict, corpus: Corpus, seed: int, seen: set[str], reps: list | None = None) -> list[dict | None]:
    """Reps for the empty slots of `reps` (all of them at first): a few candidates per slot, a few rounds."""
    rng = random.Random(seed)
    reps = reps if reps is not None else [None] * len(lv["slots"])
    for rnd in range(12):
        pending = [i for i, r in enumerate(reps) if r is None]
        if not pending:
            break
        cands = []
        for i in pending:
            for _ in range(3 + rnd):
                try:
                    cands.append((i, DRILLS[lv["slots"][i]].build(rng, corpus)))
                except (Skip, ValueError, IndexError):
                    pass
        run_reps([c for _, c in cands])
        good = []
        for i, c in cands:
            d = to_dict(c)
            if d and d["start"] not in seen:
                COUNTER[0] += 1
                d["_id"], d["_keys"] = f"{lv['id']}#{COUNTER[0]}", lv["keys"]
                good.append((i, d))
        bad = G.check_reps([d for _, d in good])
        taken = set()
        for i, d in good:
            if reps[i] is None and i not in taken and d["_id"] not in bad and d["start"] not in seen:
                reps[i] = d
                seen.add(d["start"])
                taken.add(i)
    return reps


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--only", help="comma-separated parts of level ids (01-, 02-03)")
    args = ap.parse_args()
    base = G.TRACKS / TRACK
    base.mkdir(parents=True, exist_ok=True)
    (base / "_track.toml").write_text(TRACK_TOML)
    corpus = Corpus()
    total = 0
    seen: set[str] = set()
    for lv in levels(args.seed):
        sec = lv["section"]
        lv["id"] = f"{TRACK}/{sec[:2]}-{lv['file'][:2]}"
        if args.only and not any(o in lv["id"] for o in args.only.split(",")):
            continue
        folder = base / sec
        folder.mkdir(exist_ok=True)
        (folder / "_section.toml").write_text(
            f'id = "{sec[:2]}"\ntitle = {G.t_str(lv["section_title"])}\nsummary = {G.t_str(SECTION_SUMMARY[sec])}\n')
        lseed = G.seed_for(args.seed, lv["id"])
        reps = fill(lv, corpus, lseed, seen)
        for _ in range(2):  # a rep that only fails after the others (state left behind) is made again
            bad = G.check_reps([r for r in reps if r], together=True)
            redo = [i for i, r in enumerate(reps) if r and r["_id"] in bad]
            if not redo:
                break
            for i in redo:
                seen.discard(reps[i]["start"])
                reps[i] = None
            reps = fill(lv, corpus, lseed + 1, seen, reps)
        got = [r for r in reps if r]
        missing = [lv["slots"][i] for i, r in enumerate(reps) if r is None]
        if not got:
            print(f"{lv['id']}: no reps, not written")
            continue
        (folder / f"{lv['file']}.toml").write_text(
            G.level_toml(lv, got, lseed).replace("tools/vim/generate.py", "tools/vim/power_jungle.py"))
        total += len(got)
        print(f"{lv['id']}: {len(got)}/{len(reps)} reps" + (f" (missing {', '.join(missing)})" if missing else ""), flush=True)
    print(f"{total} reps written")
    return 0


if __name__ == "__main__":
    sys.exit(main())
