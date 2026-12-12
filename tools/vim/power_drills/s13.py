"""Power Jungle drills for Vim Power section 13 (insert mode in depth)."""
import dataclasses
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, snippet, start_at

IDENT = ["total", "count", "limit", "value", "index", "label", "score", "delta"]


def _word_at(rng, sn):
    """(line index, column of a word start, the word) on a non-blank line, the word not followed by a quote."""
    for _ in range(20):
        li = rng.randrange(len(sn.lines))
        line = sn.lines[li]
        words = [m for m in re.finditer(r"\b[A-Za-z_]\w{2,}\b", line)]
        if words:
            m = rng.choice(words)
            return li, m.start(), m.group()
    raise Skip


def co_edit(rng, corpus):
    sn = snippet(rng, corpus, 8, 24)
    li, c, w = _word_at(rng, sn)
    line = sn.lines[li]
    new = rng.choice([x for x in IDENT if x != w])
    if rng.random() < 0.5:
        pre = rng.choice(["mut ", "pub ", "async ", "new_"])
        out = line[:c] + pre + new + line[c + len(w):]
        par = f'i "{pre}" <C-o> cw "{new}" <Esc>'
        goal = f"In front of {code(w)} add {code(pre)}, and rename {code(w)} to {code(new)}."
    else:
        out = line[:c] + new
        par = f'cw "{new}" <C-o> D <Esc>'
        goal = f"Change {code(w)} to {code(new)} and delete the rest of the line."
    lines = list(sn.lines)
    lines[li] = out
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("Ctrl-o cw", goal, sn, (li + 1, c + 1), par, edit=True, want=want)


def co_case(rng, corpus):
    sn = snippet(rng, corpus, 6, 20)
    cands = [i for i, l in enumerate(sn.lines) if re.match(r"\s*[a-z]", l)]
    if not cands:
        raise Skip
    li = rng.choice(cands)
    line = sn.lines[li]
    m = re.match(r"\s*", line).end()
    lines = list(sn.lines)
    lines[li] = line[:m] + "- " + line[m].upper() + line[m + 1:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("Ctrl-o ~", "Make this line a list item, `- `, and capitalise the first letter of its text.", sn,
               (li + 1, 1), 'I "- " <C-o> ~ <Esc>', edit=True, want=want)


def co_center(rng, corpus):
    sn = snippet(rng, corpus, 50, 60, anywhere=True)
    a = rng.randrange(18, 40)
    if not sn.lines[a].strip():
        raise Skip
    tag = rng.choice([" // TODO", " // check", " // here"])
    return Rep("Ctrl-o zz", f"Add {code(tag.strip())} at the end of this line and put the line in the middle of the screen.", sn,
               start_at(rng, sn.lines, a), f'A "{tag}" <C-o> zz <Esc>', edit=True, top=True)


DIGRAPHS = [("->", "->", "→"), ("=>", "=>", "⇒"), ("<=", "=<", "≤"), (">=", ">=", "≥"), ("!=", "!=", "≠")]


def digraph(rng, corpus):
    sn = snippet(rng, corpus, 8, 28)
    seq, dg, sym = rng.choice(DIGRAPHS)
    hits = [i for i, l in enumerate(sn.lines) if seq in l and l.index(seq[0]) == l.index(seq) and l.index(seq) > 0]
    if not hits:
        raise Skip
    if rng.random() < 0.5:
        li = rng.choice(hits)
        lines = list(sn.lines)
        lines[li] = lines[li].replace(seq, sym, 1)
        par = f'f{seq[0]} c2l <C-k> "{dg}" <Esc>'
        goal = f"Replace the first {code(seq)} on this line with {code(sym)}."
        cur = (li + 1, 1)
    else:
        if sum(seq in l for l in sn.lines) < 2:
            raise Skip
        lines = [l.replace(seq, sym) for l in sn.lines]
        par = f': "%s/{seq}/" <C-k> "{dg}" "/g" <CR>'
        goal = f"Replace every {code(seq)} with {code(sym)}."
        cur = (1, 1)
    if "<" in par.replace('"=<"', ""):
        pass
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("Ctrl-k", goal, sn, cur, par, edit=True, want=want)


CODES = [("u2022", "•", "U+2022"), ("u2014", "—", "U+2014"), ("u2192", "→", "U+2192"), ("xd7", "×", "U+00D7"),
         ("169", "©", "U+00A9"), ("u00b7", "·", "U+00B7"), ("u2713", "✓", "U+2713"), ("xb0", "°", "U+00B0")]


def by_code(rng, corpus):
    sn = snippet(rng, corpus, 6, 24)
    ch = rng.choice(list(",;:="))
    hits = [i for i, l in enumerate(sn.lines) if ch in l[1:] and l.count(ch) >= 1]
    if not hits:
        raise Skip
    li = rng.choice(hits)
    key, sym, cp = rng.choice(CODES)
    line = sn.lines[li]
    k = line.index(ch, 1)
    lines = list(sn.lines)
    lines[li] = line[:k] + sym + line[k + 1:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("Ctrl-v u", f"Replace the first {code(ch)} on this line (after the first character) with {code(sym)}, {cp}.", sn, (li + 1, 1),
               f'f{ch} r<C-v> "{key}"', edit=True, want=want)


def _copy_par(above, new, k, start, minrun=3):
    out, i, buf = [], start, ""
    while i < len(new):
        j = i
        while j < len(new) and j < len(above) and above[j] == new[j]:
            j += 1
        if j - i >= minrun:
            if buf:
                out.append('"' + buf.replace('"', '\\"') + '"')
                buf = ""
            out.extend([k] * (j - i))
            i = j
        else:
            buf += new[i]
            i += 1
    if buf:
        out.append('"' + buf.replace('"', '\\"') + '"')
    return " ".join(out), start


def neighbours(rng, corpus):
    sn = snippet(rng, corpus, 8, 24)
    up = rng.random() < 0.5
    best = []
    for i in range(1, len(sn.lines)):
        a, b = sn.lines[i - 1], sn.lines[i]
        if not a.strip() or not b.strip() or a == b or len(b) > 64:
            continue
        ind = len(a) - len(a.lstrip())
        if len(b) - len(b.lstrip()) != ind or a.startswith(" ") != b.startswith(" "):
            continue
        same = sum(1 for x, y in zip(a[ind:], b[ind:]) if x == y)
        if same >= 10 and b != a and not b.strip().startswith(("//", "#")):
            best.append(i)
    if not best:
        raise Skip
    i = rng.choice(best)
    a, b = sn.lines[i - 1], sn.lines[i]
    ind = len(a) - len(a.lstrip())
    lines = sn.lines[:i] + sn.lines[i + 1:]
    k = "<C-y>" if up else "<C-e>"
    if up:
        par, _ = _copy_par(a, b, k, ind)
        par, cur, open_ = "o " + par + " <Esc>", (i, 1), "below this one"
        ref = a
    else:
        if i + 1 >= len(sn.lines):
            raise Skip
        c = sn.lines[i + 1]
        if len(c) - len(c.lstrip()) != ind:
            raise Skip
        par, _ = _copy_par(c, b, k, ind)
        par, cur, open_ = "O " + par + " <Esc>", (i + 1, 1), "above this one"
        lines = sn.lines[:i] + sn.lines[i + 1:]
    want = lambda o: o["lines"] == sn.lines  # noqa: E731
    sn2 = dataclasses.replace(sn, lines=lines)
    return Rep("Ctrl-y", f"Add the line {code(b.strip())} {open_}.", sn2, cur, par, edit=True, want=want)


def repeat_leave(rng, corpus):
    sn = snippet(rng, corpus, 8, 24)
    cands = [i for i in range(len(sn.lines) - 2) if all(sn.lines[j].strip() for j in (i, i + 1, i + 2))]
    if not cands:
        raise Skip
    i = rng.choice(cands)
    tag = rng.choice([" // ok", " # ok", " //x", " /*ok*/"])
    lines = list(sn.lines)
    lines[i] += tag
    lines[i + 2] += tag
    del lines[i + 1]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("Ctrl-@", f"Add {code(tag.strip())} at the end of this line and of the line after next, and delete the line between them.",
               sn, (i + 1, 1), f'A "{tag}" <Esc> j dd A <C-@>', edit=True, want=want)


SECTION = dict(
    dir='13-insert-mode-in-depth',
    title='Insert mode in depth',
    summary='Normal commands from Insert with Ctrl-o, digraphs, characters by code, and copying from the lines around you.',
    drills=[
        Drill('Ctrl-o cw', 'Ctrl-o cw D', [61], co_edit),
        Drill('Ctrl-o ~', 'Ctrl-o ~', [61], co_case),
        Drill('Ctrl-o zz', 'Ctrl-o zz', [61], co_center),
        Drill('Ctrl-k', 'Ctrl-k', [62], digraph),
        Drill('Ctrl-v u', 'Ctrl-v u', [63], by_code),
        Drill('Ctrl-y', 'Ctrl-y Ctrl-e', [64], neighbours),
        Drill('Ctrl-@', 'Ctrl-@', [64], repeat_leave),
    ],
)
