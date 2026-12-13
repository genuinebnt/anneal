"""The pieces Power Jungle drills are built from (see power_jungle.py and power_drills/)."""
import json
import pathlib
import re
import subprocess
import tempfile

import generate as G

RUNNER = G.ROOT / "tools" / "vim" / "run_reps.lua"
POWER = "vim-power"


class Skip(Exception):
    """This candidate does not fit the drill; try another snippet."""


class Rep:
    def __init__(self, drill, goal, sn, cursor, par, edit=False, top=False, want=None, extra=None):
        self.drill, self.goal, self.sn, self.cursor, self.par = drill, goal, sn, cursor, par
        self.edit, self.top, self.want = edit, top, want  # want(out) -> bool: the outcome means what the goal says
        self.extra = extra  # fixture fields and checks (file, files, windows, expect, expect_files, end_file, ...): the drill gives the outcome itself, verify.py judges it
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
    jobs, idx = [], []
    for i, r in enumerate(reps):
        if r.extra is not None:
            r.out = {"mode": "n", "lines": r.sn.lines, "cursor": list(r.cursor), "topline": 1}
            continue
        idx.append(i)
        jobs.append({"id": str(i), "lines": r.sn.lines, "cursor": list(r.cursor), "keys": G.verify.par_keys(r.par)[0]})
    if not jobs:
        return
    with tempfile.TemporaryDirectory() as d:
        inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
        inp.write_text(json.dumps(jobs))
        subprocess.run(["nvim", "--clean", "--headless", "-l", str(RUNNER), str(inp), str(out)], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=600)
        for i, o in zip(idx, json.loads(out.read_text())):
            reps[i].out = o


def to_dict(r: Rep) -> dict | None:
    o = r.out
    if not o or o.get("error") or o.get("mode") not in ("n", "nt"):
        return None
    if r.want and not r.want(o):
        return None
    d = {"drill": r.drill, "goal": r.goal, "source": r.sn.source, "start": "\n".join(r.sn.lines) + "\n",
         "cursor": list(r.cursor)}
    if r.extra is not None:
        d.update(r.extra)
        d["par"] = r.par
        return d
    if r.edit:
        if o["lines"] == r.sn.lines:
            return None
        d["expect"] = "\n".join(o["lines"]) + "\n"
    else:
        d["target"] = list(o["cursor"])
        if list(o["cursor"]) == list(r.cursor):
            return None
        row, col = o["cursor"]
        if row > len(o["lines"]) or col > max(1, len(o["lines"][row - 1])):
            return None  # the cursor Neovim reports is not on a character of the line (the checker would refuse it)
    if r.top:
        d["top_line"] = o["topline"]
    d["par"] = r.par
    return d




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




# A drill: one key group of one Vim Power lesson set. `lessons` are Vim Power lesson numbers; `build(rng, corpus)`
# returns a Rep or raises Skip.
class Drill:
    def __init__(self, name, title, lessons, build):
        self.name, self.title, self.lessons, self.build = name, title, [f"{POWER}/{n:02d}" for n in lessons], build
