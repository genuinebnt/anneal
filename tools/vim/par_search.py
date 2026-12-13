#!/usr/bin/env python3
"""Look for pars that could be shorter, using only the motions taught so far.

verify.py proves that a par works; this checks that its moves are as short as they can be. For each rep it
runs the par in a clean Neovim (`nvim --clean`, like verify.py) and splits it into runs of motions and the
edits between them. For every run of motions it searches, cheapest first, for a sequence of fewer keys that
takes the cursor from where the run starts to where it ends, on the buffer as it is at that point. A find is
reported only if the whole par, with that run replaced, still gives the rep's `expect` text or `target`
cursor and ends in Normal mode, so a shorter run that would break a later `;`, `,` or `n` is not reported.

    python3 tools/vim/par_search.py            # every track
    python3 tools/vim/par_search.py vim-basics # one track; the argument filters lesson paths like verify.py
    python3 tools/vim/par_search.py 04-find    # one section

It prints each rep that has a shorter par and exits non-zero if there is any.

Keys taught so far: lessons are read in curriculum order (the order of their paths in the track:
`NN-section/NN-lesson.toml`), and a lesson may use the `new_keys` of every lesson before it in the same
track and its own; a practice level (Vim Jungle, Get there) lists the keys its pars may use in `keys`
instead. Of those keys, the search uses the motions it knows: `h j k l w b e ge W B E gE 0 ^ $ g_
gg G { } ( ) % H M L _ + -`, `Ctrl-d Ctrl-u Ctrl-f Ctrl-b`, `* #`, and `f F t T` with every character in the
buffer. Counts (2 to 30 on line motions such as `j` `k` `}`, which relative numbers show; 2 to 5 on word and
character motions such as `w` `e` `l`, which nobody counts at a glance; `{n}G`/`{n}gg` for every line) come in with the first `new_keys` entry that
contains `{n}`. A track whose lessons declare neither `new_keys` nor `keys` gets every motion above, with
counts.

Limits:
- It searches the motions between edits, not the edits. The edit commands, their order and where they start
  are left as written (an `x` stays an `x`); finding a cheaper edit is a review job.
- It looks for the exact line and column where the run ends. Commands that work from anywhere on the line
  or in an object (`dd`, `cc`, `A`, `I`, `o`, `ciw`, `dap`, ...) may be reachable in fewer keys at another
  column; those are not found.
- Stateful motions (`;`, `,`, `n`, `N`, marks, `''`, `Ctrl-o`) and searches typed with `/` or `?` are run
  as part of the par but never proposed, so a shorter path that needs one of them is not found.
- A motion only counts as part of a run when it is its own par token (`w`, `3e`, `f(`); write an operator
  and its motion as one token (`dw`, `dt)`), as the lesson format does.
- Searches longer than the run's own cost are not explored, so a long run on a long buffer can be slow.
"""
import json
import pathlib
import re
import sys as _sys
_sys.path.insert(0, str(__import__("pathlib").Path(__file__).resolve().parent))
from effort import effort10  # noqa: E402
import subprocess
import sys
import tempfile
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
TRACKS = ROOT / "content" / "vim" / "tracks"
RUNNER = ROOT / "tools" / "vim" / "par_search.lua"

# Motions the search knows, by the name `new_keys` uses: name -> (keys, cost, takes a count).
SIMPLE = {k: (k, len(k), True) for k in
          ["h", "j", "k", "l", "w", "b", "e", "ge", "W", "B", "E", "gE", "^", "$", "g_",
           "{", "}", "(", ")", "_", "+", "-", "H", "L"]}
SIMPLE.update({"0": ("0", 1, False), "M": ("M", 1, False), "%": ("%", 1, False),
               "*": ("*", 1, True), "#": ("#", 1, True)})
for ctrl in "dufb":
    SIMPLE[f"Ctrl-{ctrl}"] = (f"<C-{ctrl}>", 1, True)
LINE_JUMPS = {"G": ("G", 1), "gg": ("gg", 2)}
FIND = ["f", "F", "t", "T"]

# Par tokens that are motions (with an optional count). Anything else is an edit or typed text.
MOTION_TOKEN = re.compile(
    r"^\d*(h|j|k|l|w|b|e|ge|W|B|E|gE|\^|\$|g_|\{|\}|\(|\)|%|H|M|L|_|\+|-|gg|G|\*|#|n|N|;|,"
    r"|<C-[dufbo]>|[fFtT](<[^>]+>|.)|['`].)$|^0$")
# A token that leaves an operator or a character argument pending; the token after it belongs to it.
PENDING = re.compile(r'^\d*("[a-z0-9"])?\d*([dcy<>=!]|g[~uU?q]|z[fF]|[rfFtTmq@\'`])$|^[1-9]\d*$')


def natural(path) -> list:
    """Sort key that puts lesson 100 after lesson 92: digit runs compare as numbers."""
    return [int(t) if t.isdigit() else t for t in re.split(r"(\d+)", str(path))]


def vocab_for(names: set[str], everything: bool) -> dict:
    if everything:
        names = set(SIMPLE) | set(LINE_JUMPS) | set(FIND) | {"{n}"}
    counts = any("{n}" in n for n in names)
    bare = {n.replace("{n}", "") for n in names}
    simple, countable, line_jumps = [], [], []
    for name, (keys, cost, takes_count) in SIMPLE.items():
        if name in bare:
            simple.append([keys, cost])
            if takes_count:
                countable.append([keys, cost])
    for name, (keys, cost) in LINE_JUMPS.items():
        if name in bare:
            simple.append([keys, cost])
            if counts:
                line_jumps.append([keys, cost])
    return {"simple": simple, "countable": countable, "counts": counts, "line_jumps": line_jumps,
            "find": [f for f in FIND if f in bare]}


def segments(par: str) -> list[dict]:
    segs: list[dict] = []
    prev = None
    for tok in re.findall(r'"(?:[^"\\]|\\.)*"|\S+', par):
        if tok.startswith('"') and len(tok) >= 2 and tok.endswith('"'):
            text = tok[1:-1].replace('\\"', '"').replace("\\\\", "\\")
            seg = {"keys": text.replace("<", "<lt>"), "cost": effort10(text.replace("<", "<lt>")), "motion": False}
        else:
            motion = bool(MOTION_TOKEN.match(tok)) and not (prev and PENDING.match(prev))
            keys = tok.replace('\\"', '"')
            seg = {"keys": keys, "cost": effort10(keys), "motion": motion}
        if segs and not seg["motion"] and not segs[-1]["motion"]:
            segs[-1]["keys"] += seg["keys"]
            segs[-1]["cost"] += seg["cost"]
        else:
            segs.append(seg)
        prev = None if tok.startswith('"') else tok
    return segs


FIXTURES = ("file", "files", "alternate", "marks", "windows",
            "expect_files", "end_file", "end_alternate", "layout", "end_window", "tabs", "top_line", "equal")


def lines_of(text: str) -> list[str]:
    return text.removesuffix("\n").split("\n")


def collect(only: str | None) -> list[dict]:
    reps = []
    for track in sorted(p for p in TRACKS.iterdir() if p.is_dir()):
        lessons = []
        for path in sorted(track.rglob("*.toml"), key=natural):
            if path.name.startswith("_"):
                continue
            lessons.append((path, tomllib.loads(path.read_text())))
        # Underrated Vim's tips come after everything Basics and Power teach, so any motion may be par there
        everything = track.name == "vim-underrated" or not any(lesson.get("new_keys") for _, lesson in lessons)
        taught: set[str] = set()
        for path, lesson in lessons:
            taught |= set(lesson.get("new_keys", []))
            if only and only not in str(path.relative_to(TRACKS)):
                continue
            # A practice level names the keys its pars may use (`keys`); a lesson uses what was taught.
            vocab = vocab_for(set(lesson["keys"]), False) if "keys" in lesson else vocab_for(taught, everything)
            for i, rep in enumerate(lesson.get("rep", []), 1):
                if rep.get("verify") is False or any(k in rep for k in FIXTURES):
                    continue  # reps on files, marks or windows need verify.py's fixtures and checks
                reps.append({
                    "id": f"{lesson['id']}#{i}",
                    "path": str(path.relative_to(ROOT)),
                    "par": rep["par"],
                    "lines": lines_of(rep["start"]),
                    "cursor": rep["cursor"],
                    "segs": segments(rep["par"]),
                    "vocab": vocab,
                    "expect": lines_of(rep["expect"]) if "expect" in rep else None,
                    "target": rep.get("target"),
                })
    return reps


OVER_CAP = re.compile(r"^([0-9]+)(w|b|e|ge|W|B|E|gE|h|l|[fFtT].)$")


def over_cap(par: str) -> list[str]:
    """Par tokens with a count above 5 on a word or character motion (nobody counts that far at a glance)."""
    bad = []
    for tok in re.findall(r'"(?:[^"\\]|\\.)*"|\S+', par):
        m = OVER_CAP.match(tok)
        if m and int(m.group(1)) > 5:
            bad.append(tok)
    return bad


def search(reps: list[dict]) -> dict:
    """Run the search on reps (as collect() makes them); return the Lua results by rep id."""
    with tempfile.TemporaryDirectory() as d:
        inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
        payload = [{k: r[k] for k in ("id", "lines", "cursor", "segs", "vocab", "expect", "target")} for r in reps]
        inp.write_text(json.dumps(payload))
        subprocess.run(["nvim", "--clean", "--headless", "-l", str(RUNNER), str(inp), str(out)],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3600)
        return {r["id"]: r for r in json.loads(out.read_text())}


def main() -> int:
    only = sys.argv[1] if len(sys.argv) > 1 else None
    reps = collect(only)
    if not reps:
        print("no reps found")
        return 1
    results = search(reps)
    shorter = 0
    for r in reps:
        got = results[r["id"]]
        bad = over_cap(r["par"])
        if bad:
            shorter += 1
            print(f"OVER CAP {r['id']} ({r['path']})\n    par  {r['par']}\n    counts above 5 on word or character motions: {' '.join(bad)}")
        if not got["ok"]:
            print(f"SKIP {r['id']} ({r['path']}): {got['error']}")
            continue
        if got["finds"]:
            shorter += 1
            print(f"SHORTER {r['id']} ({r['path']})\n    par  {r['par']}")
            for f in got["finds"]:
                print(f"    '{f['run']}' (effort {f['run_cost'] / 10:.1f}) can be '{f['path']}' ({f['path_cost'] / 10:.1f})")
    print(f"{len(reps)} reps checked, {shorter} with a shorter par or a count above 5")
    return 1 if shorter else 0


if __name__ == "__main__":
    sys.exit(main())
