"""Power Jungle drills for Vim Power section 18 (editing past the text).

Every par that sets `virtualedit` ends by turning it off, so one rep never leaves it on for the next."""
from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, snippet, start_at

SET_ALL = ': "set ve=all" <CR>'
SET_BLK = ': "set ve=block" <CR>'
OFF = ' : "set ve=" <CR>'
THEN_OFF = " Then turn virtualedit off again."


def _rows(rng, sn, k, maxlen):
    """First line of k consecutive lines that all have text and are at most maxlen wide."""
    cands = [a for a in range(len(sn.lines) - k + 1)
             if all(sn.lines[a + i].strip() and len(sn.lines[a + i]) <= maxlen for i in range(k))]
    if not cands:
        raise Skip
    return rng.choice(cands)


def _down(k):
    return "j " * k if k <= 2 else f"{k}j "


def col_comment(rng, corpus):
    sn = snippet(rng, corpus, 8, 30)
    if not sn.comment:
        raise Skip
    k = rng.randint(3, 4)
    a = _rows(rng, sn, k, 44)
    col = max(len(l) for l in sn.lines[a:a + k]) + rng.randint(3, 9)
    text = f"{sn.comment} {rng.choice(['tag', 'tune', 'todo', 'ok', 'note'])}"
    par = SET_ALL + f' {col}| i "{text}" <Esc>' + "".join(f" j {col}| ." for _ in range(k - 1)) + OFF

    def want(o):
        return all(o["lines"][a + i][col - 1:col - 1 + len(text)] == text for i in range(k))

    goal = f"Put {code(text)} after this line and the {k - 1} below it, all starting at column {col}." + THEN_OFF
    return Rep("{n}|", goal, sn, (a + 1, 1), par, edit=True, want=want)


def col_draw(rng, corpus):
    sn = snippet(rng, corpus, 8, 30)
    k = rng.randint(3, 5)
    a = _rows(rng, sn, k, 44)
    col = max(len(l) for l in sn.lines[a:a + k]) + rng.randint(3, 9)
    ch = rng.choice(["|", "#", "*", "+"])
    n = rng.choice([1, 1, 3, 4])
    run = ch * n
    par = SET_ALL + f" {col}| {n if n > 1 else ''}r{ch}" + "".join(f" j {col}| ." for _ in range(k - 1)) + OFF

    def want(o):
        return all(o["lines"][a + i][col - 1:col - 1 + n] == run for i in range(k))

    what = f"a `{ch}`" if n == 1 else f"`{run}`"
    goal = f"Draw {what} at column {col} on this line and the {k - 1} below it." + THEN_OFF
    return Rep("{n}|r", goal, sn, (a + 1, 1), par, edit=True, want=want)


def rect(rng, corpus):
    sn = snippet(rng, corpus, 10, 30)
    k = rng.randint(2, 4)
    top = [a for a in range(len(sn.lines) - k) if len(sn.lines[a]) >= 24]
    if not top:
        raise Skip
    a = rng.choice(top)
    w = rng.randint(3, 5)
    c0 = rng.randint(6, len(sn.lines[a]) - w - 2)
    rows = sn.lines[a:a + k + 1]
    if not any(len(l) < c0 + w - 1 for l in rows[1:]):
        raise Skip  # a short row is the point
    if rng.random() < 0.5:
        ch = rng.choice("#*-")
        op, run = f"r{ch}", ch * w
        goal = f"Fill columns {c0} to {c0 + w - 1} of this line and the {k} below it with `{ch}`, short lines too."
    else:
        text = rng.choice(["TODO", "xx", "n/a", "none"])
        op, run = f'c "{text}" <Esc>', text
        goal = f"Replace columns {c0} to {c0 + w - 1} of this line and the {k} below it with `{text}`, short lines too."
    par = SET_BLK + " <C-v> " + _down(k) + f"{w - 1}l {op}" + OFF

    def want(o):
        return all(o["lines"][a + i][c0 - 1:c0 - 1 + len(run)] == run for i in range(k + 1))

    return Rep("Ctrl-v c", goal + THEN_OFF, sn, (a + 1, c0), par, edit=True, want=want)


def longest_edge(rng, corpus):
    sn = snippet(rng, corpus, 8, 30)
    if not sn.comment:
        raise Skip
    k = rng.randint(2, 4)
    a = _rows(rng, sn, k + 1, 60)
    rows = sn.lines[a:a + k + 1]
    lens = [len(l) for l in rows]
    big = max(lens)
    if lens.count(big) != 1 or lens[0] != big and lens[-1] != big:
        raise Skip
    text = f"  {sn.comment} {rng.choice(['tag', 'ok', 'note', 'tune'])}"
    top = lens[0] == big
    row = a if top else a + k
    par = f'g_ <C-v> {k}{"j" if top else "k"} A "{text}" <Esc>' + OFF

    def want(o):
        return all(o["lines"][a + i][big:] == text for i in range(k + 1))

    goal = (f"This line is the longest of the {k + 1} {'starting here' if top else 'ending here'}: put "
            f"{code(text.strip())} after all of them in one column, two spaces past this line's end.")
    return Rep("g_ A", goal, sn, (row + 1, 1), par, edit=True, want=want)


def column_edge(rng, corpus):
    sn = snippet(rng, corpus, 8, 30)
    k = rng.randint(2, 4)
    a = _rows(rng, sn, k + 1, 44)
    col = max(len(l) for l in sn.lines[a:a + k + 1]) + rng.randint(3, 9)
    tail = rng.choice(["|", "&&", "->", "#"])
    par = SET_BLK + " <C-v> " + _down(k) + f'{col}| A " {tail}" <Esc>' + OFF

    def want(o):
        return all(o["lines"][a + i][col:] == f" {tail}" for i in range(k + 1))

    goal = f"Add ` {tail}` after this line and the {k} below it, so the {code(tail)} sit in one column starting at column {col + 2}." + THEN_OFF
    return Rep("Ctrl-v {n}| A", goal, sn, (a + 1, 1), par, edit=True, want=want)


SECTION = dict(
    dir='18-editing-past-the-text',
    title='Editing past the text',
    summary='Text at an exact column, past the end of lines, and rectangles that keep their shape over short lines.',
    drills=[
        Drill('{n}|', '{n}|', [86], col_comment),
        Drill('{n}|r', '{n}| r', [87], col_draw),
        Drill('Ctrl-v c', 'Ctrl-v c', [88], rect),
        Drill('g_ A', 'g_ A', [89], longest_edge),
        Drill('Ctrl-v {n}| A', 'Ctrl-v {n}| A', [89], column_edge),
    ],
)
