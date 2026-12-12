"""Power Jungle drills for Vim Power section 22 (diff mode).

A Power Jungle rep is a single scratch buffer, so the "other file" of a diff is made inside the rep: the buffer is copied
into a window on the left, two lines are edited on the right, the windows are compared, and one edit is undone by taking
the copy's version. The outcome is the start buffer with exactly one of the two edits. (A diff of two real files needs
fixture reps in power_lib; the lessons cover those.)
"""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, snippet


def _two(rng, corpus):
    sn = snippet(rng, corpus, 24, 40)
    n = len(sn.lines)
    a = rng.randrange(0, n // 2 - 2)
    b = rng.randrange(a + 6, n - 1)
    if not sn.lines[a].strip() or not sn.lines[b].strip():
        raise Skip
    c = sn.comment or "#"
    return sn, a, b, c


def _flow(sn, a, b, c, tail):
    """Copy the buffer to a left window, mark lines a and b on the right, compare; `tail` settles one of the two."""
    return (f': "%y" <CR> : "vnew" <CR> p : "1d" <CR> <C-w>l : "{a + 1}norm A {c} a" <CR> : "{b + 1}norm A {c} b" <CR> '
            f': "windo diffthis" <CR> ' + tail + " <C-w>o")


def revert_first(rng, corpus):
    sn, a, b, c = _two(rng, corpus)
    par = _flow(sn, a, b, c, "gg ]c do")
    want = lambda o: o["lines"][b].endswith(f"{c} b") and o["lines"][a] == sn.lines[a]  # noqa: E731
    return Rep("do", f"Add `{c} a` to line {a + 1} and `{c} b` to line {b + 1}, keeping an untouched copy of the buffer in a window on "
               f"the left. Compare the windows and undo the first change only by taking the copy's version, then close the copy's window.",
               sn, (1, 1), par, edit=True, want=want)


def revert_last(rng, corpus):
    sn, a, b, c = _two(rng, corpus)
    par = _flow(sn, a, b, c, "G [c do")
    want = lambda o: o["lines"][a].endswith(f"{c} a") and o["lines"][b] == sn.lines[b]  # noqa: E731
    return Rep("[c", f"Add `{c} a` to line {a + 1} and `{c} b` to line {b + 1}, keeping an untouched copy of the buffer in a window on "
               f"the left. Compare the windows and undo the last change only by taking the copy's version, then close the copy's window.",
               sn, (1, 1), par, edit=True, want=want)


def revert_range(rng, corpus):
    sn, a, b, c = _two(rng, corpus)
    par = _flow(sn, a, b, c, f': "{b + 1},$diffget" <CR>')
    want = lambda o: o["lines"][a].endswith(f"{c} a") and o["lines"][b] == sn.lines[b]  # noqa: E731
    return Rep(":diffget", f"Add `{c} a` to line {a + 1} and `{c} b` to line {b + 1}, keeping an untouched copy of the buffer in a window "
               f"on the left. Compare the windows and undo every change from line {b + 1} down by taking the copy's version, then close the copy's window.",
               sn, (1, 1), par, edit=True, want=want)


SECTION = dict(
    dir='22-diff-mode',
    title='Diff mode',
    summary='Compare a buffer with a copy, jump between the changes and take one back with `do` or a range.',
    drills=[
        Drill('do', 'do', [108], revert_first),
        Drill('[c', '[c', [107], revert_last),
        Drill(':diffget', ':diffget', [109], revert_range),
    ],
)
