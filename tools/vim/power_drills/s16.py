"""Power Jungle drills for Vim Power section 16 (folds)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet, start_at, unique_text

SETUP = ': "setl sw=4 fdm=indent" <CR>'
LANGS = ["rust", "python"]


def level(line):
    return (len(line) - len(line.lstrip(" "))) // 4 if line.strip() else None


def _code(rng, corpus, lo=20, hi=40):
    sn = snippet(rng, corpus, lo, hi, langs=LANGS)
    if any("\t" in l for l in sn.lines):
        raise Skip
    return sn


def zf_move(rng, corpus):
    sn = snippet(rng, corpus, 16, 36)
    a = rng.randrange(len(sn.lines) - 8)
    n = rng.randint(2, 6)
    after = a + n + 1
    if after >= len(sn.lines) or not all(sn.lines[i].strip() for i in range(a, after + 1)) or not unique_text(sn.lines, after):
        raise Skip
    exp = sn.lines[:a] + [sn.lines[after]] + sn.lines[a:after] + sn.lines[after + 1:]
    goal = f"Move this line and the {n} lines below it down, to just after {label(sn.lines[after])}."
    return Rep("zf{n}j", goal, sn, (a + 1, 1), f"zf{n}j dd p", edit=True, want=lambda o: o["lines"] == exp)


def z_open(rng, corpus):
    sn = _code(rng, corpus)
    n = len(sn.lines)
    a = rng.randrange(n - 14)
    d = rng.randint(3, 12)
    b = a + d
    if not unique_text(sn.lines, b) or level(sn.lines[b]) in (None, 0):
        raise Skip
    exp = sn.lines[:b] + sn.lines[b + 1:]
    goal = f"Delete the line {label(sn.lines[b])} and nothing else."
    return Rep("zR", goal, sn, start_at(rng, sn.lines, a), f"{SETUP} zR {d}j dd", edit=True, want=lambda o: o["lines"] == exp)


def _run(lines, cur):
    """First and last line of the run of lines at least as indented as the cursor line (no blank lines)."""
    L = level(lines[cur])
    if not L:
        raise Skip
    lo = hi = cur
    while lo > 0 and level(lines[lo - 1]) is not None and level(lines[lo - 1]) >= L:
        lo -= 1
    while hi + 1 < len(lines) and level(lines[hi + 1]) is not None and level(lines[hi + 1]) >= L:
        hi += 1
    if hi - lo < 2 or lo == cur and hi == cur:
        raise Skip
    return lo, hi


def z_edges(rng, corpus):
    sn = _code(rng, corpus)
    cur = rng.randrange(len(sn.lines))
    lo, hi = _run(sn.lines, cur)
    if not lo < cur < hi:
        raise Skip
    if rng.random() < 0.5:
        want_line, key, what = lo, "[z", "first"
    else:
        want_line, key, what = hi, "]z", "last"
    goal = f"To the {what} line of the indented block this line is in."
    return Rep("[z", goal, sn, start_at(rng, sn.lines, cur), f"{SETUP} zR {key}",
               want=lambda o: o["cursor"][0] == want_line + 1)


def z_next(rng, corpus):
    sn = _code(rng, corpus)
    lines = sn.lines
    cur = rng.randrange(len(lines) - 6)
    if level(lines[cur]) != 0:
        raise Skip
    nxt = next((i for i in range(cur + 1, len(lines)) if level(lines[i]) and level(lines[i - 1]) is not None
                and level(lines[i]) > level(lines[i - 1])), None)
    if nxt is None or any(not l.strip() for l in lines[cur:nxt + 1]) or nxt - cur > 4:
        raise Skip
    _run(lines, nxt)
    return Rep("zj", "To the first line of the next indented block.", sn, start_at(rng, lines, cur), f"{SETUP} zR zj",
               want=lambda o: o["cursor"][0] == nxt + 1)


def z_view(rng, corpus):
    sn = _code(rng, corpus)
    n = len(sn.lines)
    b = rng.randrange(4, n)
    if not unique_text(sn.lines, b) or not level(sn.lines[b]):
        raise Skip
    exp = sn.lines[:b] + sn.lines[b + 1:]
    goal = f"Delete the line {label(sn.lines[b])} and nothing else."
    return Rep("zv", goal, sn, (1, 1), f"{SETUP} {b + 1}G zv dd", edit=True, want=lambda o: o["lines"] == exp)


SECTION = dict(
    dir='16-folds',
    title='Folds',
    summary='Fold a block with `zf`, open folds, walk between them with `[z` `]z` `zj`, and open just enough with `zv`.',
    drills=[
        Drill('zf{n}j', 'zf3j dd p', [76], zf_move),
        Drill('zR', 'zR 5j', [77], z_open),
        Drill('[z', '[z ]z', [78], z_edges),
        Drill('zj', 'zj', [78], z_next),
        Drill('zv', 'zv', [79], z_view),
    ],
)
