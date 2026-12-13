"""Power Jungle drills for Vim Power section 01 (no counting lines)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, far_word, label, snippet, start_at, unique_text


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


SECTION = dict(
    dir='01-no-counting-lines',
    title='No counting lines',
    summary='Counts read off the margin, pages, scrolling under the cursor and placing the line.',
    drills=[
        Drill('{n}j', '23j 12k', [1], n_move),
        Drill('d{n}j', 'd4j', [1], d_nj),
        Drill('y{n}j', 'y3j P', [1], y_nj),
        Drill('Ctrl-f', 'Ctrl-f Ctrl-b', [2], pages),
        Drill('Ctrl-e', 'Ctrl-e Ctrl-y', [3], scrolls),
        Drill('z<CR>', 'z<CR> z. z-', [4], z_place),
    ],
)
