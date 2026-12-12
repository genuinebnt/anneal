"""Power Jungle drills for Vim Power section 11 (registers in depth)."""
import copy
import re

from corpus import cls, words
from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet, start_at, unique_text


def maths(rng, corpus):
    sn = snippet(rng, corpus, 8, 24)
    lines = sn.lines
    li = rng.randrange(len(lines))
    if not lines[li].strip() or sn.comment is None:
        raise Skip
    a, b = rng.randint(2, 99), rng.randint(2, 99)
    op = rng.choice(["*", "+", "-"])
    val = eval(f"{a}{op}{b}")
    new = list(lines)
    new[li] = lines[li] + f" {sn.comment} {val}"
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("Ctrl-r =", f"At the end of this line add `{sn.comment}` and the value of {a} {op} {b}, worked out by Vim, not by you.",
               sn, start_at(rng, lines, li), f'A " {sn.comment} " <C-r> "={a}{op}{b}" <CR> <Esc>', edit=True, want=want)


def put_lines(rng, corpus):
    sn = snippet(rng, corpus, 10, 30)
    lines = sn.lines
    if sn.comment is None or len(lines) < 8:
        raise Skip
    n = len(lines)
    t1, t2 = sorted(rng.sample(range(1, n + 1), 2))
    if t2 - t1 < 3:
        raise Skip
    text = f"{sn.comment} " + rng.choice(["check this", "see notes", "keep in sync", "needs a test", "revisit later"])
    new = list(lines)
    new.insert(t2, text)
    new.insert(t1, text)
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep(":{n}put a", f"Add the line `{text}` below line {t1} and below line {t2}, from one copy kept in register a.",
               sn, start_at(rng, lines, rng.randrange(n)), f": \"let @a='{text}'\" <CR> : \"{t2}put a\" <CR> : \"{t1}put a\" <CR>",
               edit=True, want=want)


def two_words(lines, rng):
    out = []
    for li, l in enumerate(lines):
        ws = [(s, e) for s, e in words(l) if cls(l[s]) == 2 and e - s >= 2 and not l[s].isdigit()]
        allw = words(l)
        for a in range(len(allw)):
            for b in range(a + 2, min(a + 5, len(allw))):
                (s1, e1), (s2, e2) = allw[a], allw[b]
                if cls(l[s1]) == 2 and cls(l[s2]) == 2 and l[s1:e1] != l[s2:e2] and e1 - s1 >= 2 and e2 - s2 >= 2 \
                        and not l[s1].isdigit() and not l[s2].isdigit():
                    out.append((li, s1, e1, s2, e2, b - a))
    return out


def swap_words(rng, corpus):
    sn = snippet(rng, corpus, 8, 24)
    lines = sn.lines
    cands = two_words(lines, rng)
    if not cands:
        raise Skip
    li, s1, e1, s2, e2, k = rng.choice(cands)
    l = lines[li]
    new = list(lines)
    new[li] = l[:s1] + l[s2:e2] + l[e1:s2] + l[s1:e1] + l[e2:]
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    w1, w2 = l[s1:e1], l[s2:e2]
    if len(whole_words(lines, w1)) != 1 or len(whole_words(lines, w2)) != 1:
        raise Skip  # `*` is the way back only when the word is the only one of its kind
    return Rep("viwp", f"Swap `{w1}` and `{w2}` on this line.", sn, (li + 1, s1 + 1),
               f"yiw {k}w viwp * viwp", edit=True, want=want)


def whole_words(lines, w):
    return [(li, m.start()) for li, l in enumerate(lines) for m in re.finditer(r"(?<![A-Za-z0-9_])" + re.escape(w) + r"(?![A-Za-z0-9_])", l)]


def copy_over_two(rng, corpus):
    sn = snippet(rng, corpus, 12, 30)
    lines = sn.lines
    toks = {}
    for li, l in enumerate(lines):
        for m in re.finditer(r"[A-Za-z_][A-Za-z0-9_]{3,}", l):
            toks.setdefault(m.group(), []).append((li, m.start()))
    first = [t for t, ps in toks.items() if len(ps) == 1 and sum(t in l for l in lines) == 1]
    if len(first) < 3:
        raise Skip
    src, u1, u2 = rng.sample(sorted(first), 3)
    ps = sorted([toks[src][0], toks[u1][0], toks[u2][0]])
    # the source is the first of the three in the text, the others are found by searching forward in order
    (ls, cs) = toks[src][0]
    order = sorted([u1, u2], key=lambda t: toks[t][0])
    if toks[order[0]][0] < (ls, cs):
        raise Skip
    new = list(lines)
    for u in order[::-1]:
        li, c = toks[u][0]
        new[li] = new[li][:c] + src + new[li][c + len(u):]
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep('viw"0p', f"Replace `{order[0]}` and `{order[1]}` with the word `{src}` from where the cursor is.", sn,
               (ls + 1, cs + 1), f'yiw / "{order[0]}" <CR> viwp / "{order[1]}" <CR> viw\\"0p', edit=True, want=want)


def walk_back(rng, corpus):
    sn = snippet(rng, corpus, 18, 40)
    lines = sn.lines
    n = len(lines)
    i = rng.randrange(6, n - 4)
    block = lines[i:i + 3]
    if not all(b.strip() for b in block) or len(set(block)) < 3:
        raise Skip
    t = rng.randrange(0, i - 3)
    d = i - t
    if d < 4:
        raise Skip
    rest = lines[:i] + lines[i + 3:]
    new = rest[:t + 1] + block + rest[t + 1:]
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep('"1p..', f"Delete these three lines one at a time, from the bottom one up, and put them back in their order below {label(lines[t])}.",
               sn, (i + 3, 1), f'dd k dd k dd {d}k \\"1p . .', edit=True, want=want)


SECTION = dict(
    dir='11-registers-in-depth',
    title='Registers in depth',
    summary='Maths with `Ctrl-r =`, registers as text with `:put`, swaps with Visual `p`, and the numbered registers.',
    drills=[
        Drill('Ctrl-r =', 'Ctrl-r =', [51], maths),
        Drill(':{n}put a', ':put a', [52], put_lines),
        Drill('viwp', 'viwp swap', [53], swap_words),
        Drill('viw"0p', 'viw"0p', [53], copy_over_two),
        Drill('"1p..', '"1p . .', [54], walk_back),
    ],
)
