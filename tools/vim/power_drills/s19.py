"""Power Jungle drills for Vim Power section 19 (windows in depth).

A drill has one buffer and no files, so the windows are all on the same text; what is checked is the text, the
cursor and the first line on screen (the height or width of the window decides what `G` leaves at the top)."""
from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, far_word, snippet, start_at


def _tall(rng, corpus):
    sn = snippet(rng, corpus, 40, 60, anywhere=True)
    if len(sn.lines) < 36:
        raise Skip
    return sn


def height(rng, corpus):
    sn = _tall(rng, corpus)
    h = rng.randint(4, 9)
    n = len(sn.lines)
    goal = f"Split the window, make the top one {h} lines tall and jump to the last line."
    want = lambda o: o["cursor"][0] == n and o["topline"] == n - h + 1  # noqa: E731
    return Rep("{n}Ctrl-w _", goal, sn, start_at(rng, sn.lines, rng.randrange(0, 5)), f"<C-w>s {h}<C-w>_ G", top=True, want=want)


def grow(rng, corpus):
    sn = _tall(rng, corpus)
    n = len(sn.lines)
    if rng.random() < 0.5:
        k = rng.randint(2, 5)
        goal = f"Split the window, make the top one {k} lines taller and jump to the last line."
        par, rows = f"<C-w>s {k}<C-w>+ G", 11 + k
    else:
        k = rng.randint(2, 6)
        goal = f"Split the window, make the top one {k} lines shorter and jump to the last line."
        par, rows = f"<C-w>s {k}<C-w>- G", 11 - k
    want = lambda o: o["cursor"][0] == n and o["topline"] == n - rows + 1  # noqa: E731
    return Rep("Ctrl-w +", goal, sn, start_at(rng, sn.lines, rng.randrange(0, 5)), par, top=True, want=want)


def width(rng, corpus):
    sn = snippet(rng, corpus, 30, 50, anywhere=True)
    n = len(sn.lines)
    w = rng.choice([10, 12, 15, 20])
    if sum(1 for l in sn.lines if len(l) > w) < n // 2:
        raise Skip
    goal = f"Split the window side by side, squeeze the new one to {w} columns and jump to the last line."
    want = lambda o: o["cursor"][0] == n and o["topline"] > 1  # noqa: E731
    return Rep("{n}Ctrl-w |", goal, sn, start_at(rng, sn.lines, rng.randrange(0, 5)), f"<C-w>v {w}<C-w>| G", top=True, want=want)


def previous(rng, corpus):
    sn = snippet(rng, corpus, 24, 40)
    a = rng.randrange(len(sn.lines))
    if not sn.lines[a].strip():
        raise Skip
    b, w = far_word(rng, sn.lines, a)
    par = f'<C-w>s / "{w}" <CR> yy <C-w>p P'
    goal = f"Split the window, copy the line with `{w}` in the new window, and paste it above this line in the window you came from."
    return Rep("Ctrl-w p", goal, sn, start_at(rng, sn.lines, a), par, edit=True)


SECTION = dict(
    dir='19-windows-in-depth',
    title='Windows in depth',
    summary='Window heights with a count, growing and shrinking, and back to the window you came from.',
    drills=[
        Drill('{n}Ctrl-w _', '{n}Ctrl-w _', [91], height),
        Drill('Ctrl-w +', 'Ctrl-w + -', [91], grow),
        # no drill for `{n}Ctrl-w |`: with a fixed width the number column (the checker has none, the app does) changes how lines wrap
        Drill('Ctrl-w p', 'Ctrl-w p', [93], previous),
    ],
)
