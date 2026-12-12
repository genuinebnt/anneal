"""Power Jungle drills for Vim Power section 21 (quickfix and grep).

The lessons run on several files, but a Power Jungle rep is one scratch buffer, so these drills first give the buffer a
name (`:file scratch.rs`) and grep that one file: the quickfix keys (`]q`, `]Q`, `:colder`) are the ones practised. What
a single buffer cannot show (several files, `:cdo` / `:cfdo` across them) needs fixture reps in power_lib; see the
lessons for those.
"""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, snippet


def _words(sn, lo=2, hi=6):
    """(word, [line indexes]) for identifiers of 4+ letters on lo..hi different lines."""
    seen = {}
    for li, l in enumerate(sn.lines):
        for w in set(re.findall(r"[A-Za-z_][A-Za-z0-9_]{3,}", l)):
            seen.setdefault(w, []).append(li)
    return [(w, ls) for w, ls in seen.items() if lo <= len(ls) <= hi]


def _name(sn):
    m = re.search(r"(\.[A-Za-z]+):\d+$", sn.source)
    if not m:
        raise Skip
    return f"scratch{m.group(1)}"


def _setup(rng, corpus, lo=2):
    sn = snippet(rng, corpus, 20, 40)
    ws = _words(sn, lo)
    if not ws:
        raise Skip
    w, ls = rng.choice(ws)
    name = _name(sn)
    start = rng.randrange(len(sn.lines))
    if not sn.lines[start].strip():
        raise Skip
    pre = f': "file {name}" <CR> : "vimgrep /{w}/ %" <CR>'
    return sn, w, ls, name, start, pre


def nth_match(rng, corpus):
    sn, w, ls, name, start, pre = _setup(rng, corpus, 3)
    k = rng.randint(2, len(ls))
    n = k - 1
    want = lambda o, t=ls[k - 1]: o["cursor"][0] == t + 1  # noqa: E731
    par = pre + (" ]q" if n == 1 else f" {n}]q")
    return Rep("]q", f"Name this buffer `{name}`, search it for `{w}` with the quickfix list and go to match number {k}.",
               sn, (start + 1, 1), par, want=want)


def last_match(rng, corpus):
    sn, w, ls, name, start, pre = _setup(rng, corpus, 3)
    if rng.random() < 0.5:
        want = lambda o, t=ls[-1]: o["cursor"][0] == t + 1  # noqa: E731
        return Rep("]Q", f"Name this buffer `{name}`, search it for `{w}` with the quickfix list and go to the last match.",
                   sn, (start + 1, 1), pre + " ]Q", want=want)
    want = lambda o, t=ls[-2]: o["cursor"][0] == t + 1  # noqa: E731
    return Rep("]Q", f"Name this buffer `{name}`, search it for `{w}` with the quickfix list and go to the match before the last one.",
               sn, (start + 1, 1), pre + " ]Q [q", want=want)


def older_list(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    ws = _words(sn, 2)
    rng.shuffle(ws)
    if len(ws) < 2:
        raise Skip
    (a, la), (b, lb) = ws[0], ws[1]
    if len(la) < 3:
        raise Skip
    name = _name(sn)
    start = rng.randrange(len(sn.lines))
    par = f': "file {name}" <CR> : "vimgrep /{a}/ %" <CR> : "vimgrep /{b}/ %" <CR> : "colder" <CR> ]q'
    want = lambda o, t=la[1]: o["cursor"][0] == t + 1  # noqa: E731
    return Rep(":colder", f"Name this buffer `{name}` and search it for `{a}`, then for `{b}`. Go back to the `{a}` results "
               f"and to their second match.", sn, (start + 1, 1), par, want=want)


SECTION = dict(
    dir='21-quickfix-and-grep',
    title='Quickfix and grep',
    summary='Search into a list, walk it with `]q` and `]Q`, and go back to an older list.',
    drills=[
        Drill(']q', ']q', [101], nth_match),
        Drill(']Q', ']Q [q', [102], last_match),
        Drill(':colder', ':colder', [104], older_list),
    ],
)
