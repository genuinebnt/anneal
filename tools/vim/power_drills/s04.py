"""Power Jungle drills for Vim Power section 04 (case).

A flip or ROT13 rep starts from text that is wrong the way a slip would make it, and the keys must give back the real
line; the others compute the text the case keys must leave and keep the rep only where Neovim agrees."""
import codecs
import re

from corpus import Snippet
from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet


def letters(s):
    return sum(c.isalpha() for c in s)


def with_lines(sn, lines):
    return Snippet(lines, sn.lang, sn.source)


def flip(rng, corpus):
    sn = snippet(rng, corpus, 4, 16)
    kind = rng.choice(["g~~", "g~~", "g~iw", "g~$", "3g~~"])
    lines = sn.lines
    if kind in ("g~~", "3g~~"):
        n = 1 if kind == "g~~" else 3
        cands = [i for i in range(len(lines) - n + 1)
                 if all(letters(l) >= 10 and any(c.isupper() for c in l) and any(c.islower() for c in l) for l in lines[i:i + n])]
        if not cands:
            raise Skip
        i = rng.choice(cands)
        bad = list(lines)
        for k in range(i, i + n):
            bad[k] = lines[k].swapcase()
        cur = (i + 1, rng.randint(1, max(1, len(lines[i].rstrip()))))
        what = "this line" if n == 1 else "these three lines"
        return Rep("g~", f"Caps Lock was on for {what}: fix the case.", with_lines(sn, bad), cur, kind, edit=True,
                   want=lambda o: o["lines"] == lines)
    cands = []
    for li, l in enumerate(lines):
        for m in re.finditer(r"(?<![A-Za-z0-9_])[A-Za-z]{5,}(?![A-Za-z0-9_])", l):
            if any(c.isupper() for c in m.group()) or kind == "g~$":
                cands.append((li, m))
    if not cands:
        raise Skip
    li, m = rng.choice(cands)
    bad = list(lines)
    if kind == "g~iw":
        bad[li] = lines[li][:m.start()] + m.group().swapcase() + lines[li][m.end():]
        cur = (li + 1, m.start() + rng.randint(1, len(m.group())))
        return Rep("g~", f"Caps Lock caught the word {code(m.group())}: fix its case.", with_lines(sn, bad), cur, kind,
                   edit=True, want=lambda o: o["lines"] == lines)
    tail = lines[li][m.start():]
    if letters(tail) < 8 or not any(c.islower() for c in tail) or not any(c.isupper() for c in tail):
        raise Skip
    bad[li] = lines[li][:m.start()] + tail.swapcase()
    return Rep("g~", "Caps Lock came on halfway along this line: fix the rest of it.", with_lines(sn, bad),
               (li + 1, m.start() + 1), kind, edit=True, want=lambda o: o["lines"] == lines)


def by_word(rng, corpus):
    sn = snippet(rng, corpus, 4, 16)
    up = rng.random() < 0.6
    pat = r"(?<![A-Za-z0-9_])[a-z][a-z0-9]*(?:_[a-z0-9]+)*(?![A-Za-z0-9_])" if up else r"(?<![A-Za-z0-9_])[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*(?![A-Za-z0-9_])"
    cands = []
    for li, l in enumerate(sn.lines):
        for m in re.finditer(pat, l):
            if len(m.group()) >= 4 and not (m.group().isdigit()):
                cands.append((li, m))
    if not cands:
        raise Skip
    li, m = rng.choice(cands)
    w = m.group()
    new = sn.lines[li][:m.start()] + (w.upper() if up else w.lower()) + sn.lines[li][m.end():]
    out = list(sn.lines)
    out[li] = new
    cur = (li + 1, m.start() + rng.randint(1, len(w)))
    goal = f"Upper-case the word {code(w)}." if up else f"Lower-case the word {code(w)}."
    return Rep("gUiw", goal, sn, cur, "gUiw" if up else "guiw", edit=True, want=lambda o: o["lines"] == out)


def by_block(rng, corpus):
    sn = snippet(rng, corpus, 5, 16)
    lines = sn.lines
    kind = rng.choice(["gUap", "guap", "guu", "gUU"])
    if kind in ("guu", "gUU"):
        lower = kind == "guu"
        cands = [i for i, l in enumerate(lines) if letters(l) >= 8 and (any(c.isupper() for c in l) if lower else any(c.islower() for c in l))]
        if not cands:
            raise Skip
        i = rng.choice(cands)
        out = list(lines)
        out[i] = lines[i].lower() if lower else lines[i].upper()
        if out[i] == lines[i]:
            raise Skip
        goal = "Lower-case this line, only this line." if lower else "Upper-case this line, only this line."
        return Rep("gUap", goal, sn, (i + 1, rng.randint(1, max(1, len(lines[i].rstrip())))), kind, edit=True,
                   want=lambda o: o["lines"] == out)
    paras, start = [], None
    for i, l in enumerate(lines + [""]):
        if l.strip() and start is None:
            start = i
        elif not l.strip() and start is not None:
            if i - start >= 2:
                paras.append((start, i))
            start = None
    if not paras:
        raise Skip
    a, b = rng.choice(paras)
    up = kind == "gUap"
    out = list(lines)
    for k in range(a, b):
        out[k] = lines[k].upper() if up else lines[k].lower()
    if out == lines:
        raise Skip
    goal = f"Upper-case the whole block of {b - a} lines." if up else f"Lower-case the whole block of {b - a} lines."
    return Rep("gUap", goal, sn, (rng.randrange(a, b) + 1, 1), kind, edit=True, want=lambda o: o["lines"] == out)


def block(rng, corpus):
    sn = snippet(rng, corpus, 6, 16)
    lines = sn.lines
    cands = []
    for i in range(len(lines) - 3):
        for k in (3, 4, 5):
            run = lines[i:i + k]
            if len(run) < k or not all(l.strip() for l in run):
                continue
            ind = len(run[0]) - len(run[0].lstrip())
            if all(len(l) - len(l.lstrip()) == ind and l[ind].isalpha() for l in run) and i + k < len(lines) - 1:
                cases = {l[ind].islower() for l in run}
                if len(cases) == 1:
                    cands.append((i, k, ind))
    if not cands:
        raise Skip
    i, k, ind = rng.choice(cands)
    lowered = lines[i][ind].islower()
    out = list(lines)
    for j in range(i, i + k):
        out[j] = lines[j][:ind] + (lines[j][ind].upper() if lowered else lines[j][ind].lower()) + lines[j][ind + 1:]
    move = "j j" if k == 3 else f"{k - 1}j"
    goal = (f"Capitalise the first letter of each of these {k} lines." if lowered
            else f"Lower-case the first letter of each of these {k} lines.")
    return Rep("CtrlV-U", goal, sn, (i + 1, ind + 1), f"<C-v> {move} {'U' if lowered else 'u'}", edit=True,
               want=lambda o: o["lines"] == out)


def rot13(rng, corpus):
    sn = snippet(rng, corpus, 4, 16, langs=["rust", "python", "markdown", "toml", "yaml", "sql", "tsx"])
    lines = sn.lines
    kind = rng.choice(["g??", "g?iw", "g?$", "3g??", "g?ap"])
    r = lambda s: codecs.encode(s, "rot13")  # noqa: E731
    if kind in ("g??", "3g??"):
        n = 1 if kind == "g??" else 3
        cands = [i for i in range(len(lines) - n + 1) if all(letters(l) >= 8 for l in lines[i:i + n])]
        if not cands:
            raise Skip
        i = rng.choice(cands)
        out = list(lines)
        for k in range(i, i + n):
            out[k] = r(lines[k])
        what = "this line" if n == 1 else "these three lines"
        return Rep("g?", f"Apply ROT13 to {what}.", sn, (i + 1, rng.randint(1, max(1, len(lines[i].rstrip())))), kind,
                   edit=True, want=lambda o: o["lines"] == out)
    if kind == "g?ap":
        paras, start = [], None
        for i, l in enumerate(lines + [""]):
            if l.strip() and start is None:
                start = i
            elif not l.strip() and start is not None:
                if i - start >= 2:
                    paras.append((start, i))
                start = None
        if not paras:
            raise Skip
        a, b = rng.choice(paras)
        out = list(lines)
        for k in range(a, b):
            out[k] = r(lines[k])
        return Rep("g?", f"Apply ROT13 to this block of {b - a} lines.", sn, (rng.randrange(a, b) + 1, 1), kind, edit=True,
                   want=lambda o: o["lines"] == out)
    cands = [(li, m) for li, l in enumerate(lines)
             for m in re.finditer(r"(?<![A-Za-z0-9_])[A-Za-z]{4,}(?![A-Za-z0-9_])", l)]
    if not cands:
        raise Skip
    li, m = rng.choice(cands)
    out = list(lines)
    if kind == "g?iw":
        out[li] = lines[li][:m.start()] + r(m.group()) + lines[li][m.end():]
        return Rep("g?", f"Apply ROT13 to the word {code(m.group())}.", sn, (li + 1, m.start() + rng.randint(1, len(m.group()))),
                   kind, edit=True, want=lambda o: o["lines"] == out)
    tail = lines[li][m.start():]
    out[li] = lines[li][:m.start()] + r(tail)
    return Rep("g?", f"Apply ROT13 from {code(m.group())} to the end of the line.", sn, (li + 1, m.start() + 1), kind, edit=True,
               want=lambda o: o["lines"] == out)


SECTION = dict(
    dir='04-case',
    title='Case',
    summary='Flip case with an operator, upper and lower by word and block, case on a block selection, and ROT13.',
    drills=[
        Drill('g~', 'g~~ g~iw g~$', [16], flip),
        Drill('gUiw', 'gUiw guiw', [17], by_word),
        Drill('gUap', 'gUap guu gUU', [17], by_block),
        Drill('CtrlV-U', 'Ctrl-v U', [18], block),
        Drill('g?', 'g?? g?iw g?ap', [19], rot13),
    ],
)
