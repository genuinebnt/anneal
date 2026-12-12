"""Power Jungle drills for Vim Power section 10 (visual power)."""
import copy
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet, start_at, unique_text

SET4 = ': "setl sw=4 et" <CR>'


def ind(line: str) -> int:
    return len(line) - len(line.lstrip())


def down(n: int) -> str:
    return {1: "j", 2: "j j", 3: "j j j"}.get(n, f"{n}j")


def gv_two(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines = sn.lines
    k = rng.randint(3, 5)
    starts = [i for i in range(len(lines) - k + 1) if all(lines[i + j].strip() for j in range(k))]
    if not starts:
        raise Skip
    i = rng.choice(starts)
    new = list(lines)
    if rng.random() < 0.5:
        for j in range(k):
            new[i + j] = "    " + lines[i + j] + ";"
        goal = f"Put `;` at the end of these {k} lines, then indent them one level (4 spaces). Select them once."
        par = f'{SET4} V {down(k - 1)} : "norm A;" <CR> gv >'
    else:
        for j in range(k):
            new[i + j] = "    " + lines[i + j][:ind(lines[i + j])] + "// " + lines[i + j].lstrip()
        goal = f"Comment out these {k} lines with `// ` in front of each, then indent them one level (4 spaces). Select them once."
        par = f'{SET4} V {down(k - 1)} : "norm I// " <CR> gv >'
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("gv", goal, sn, (i + 1, 1), par, edit=True, want=want)


FIRST = re.compile(r"^(\s*)([A-Za-z_]\w{2,7})\b")


def block_word(rng, corpus):
    sn = snippet(rng, corpus, 14, 40)
    lines = sn.lines
    k = rng.randint(3, 6)
    starts = []
    for i in range(len(lines) - k + 1):
        ms = [FIRST.match(lines[i + j]) for j in range(k)]
        if all(ms) and len({m.group(1) for m in ms}) == 1 and len({m.group(2) for m in ms}) == 1:
            starts.append(i)
    if not starts:
        raise Skip
    i = rng.choice(starts)
    m = FIRST.match(lines[i])
    w, pad = m.group(2), m.group(1)
    to = rng.choice(["alpha", "stage", "draft", "later", "saved"])
    if to == w:
        raise Skip
    new = list(lines)
    for j in range(k):
        new[i + j] = pad + to + lines[i + j][len(pad) + len(w):]
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("<C-v>c", f"Change the `{w}` at the start of these {k} lines to `{to}`, in one edit.", sn,
               (i + 1, len(pad) + 1), f'<C-v> {down(k - 1)} e c "{to}" <Esc>', edit=True, want=want)


def block_rest(rng, corpus):
    sn = snippet(rng, corpus, 14, 40)
    lines = sn.lines
    k = rng.randint(3, 5)
    starts = []
    for i in range(len(lines) - k + 1):
        pads = {ind(lines[i + j]) for j in range(k)}
        if len(pads) == 1 and all(len(lines[i + j].strip()) > 6 for j in range(k)):
            starts.append(i)
    if not starts:
        raise Skip
    i = rng.choice(starts)
    col = ind(lines[i]) + 3
    if any(len(lines[i + j]) <= col + 1 for j in range(k)):
        raise Skip
    text = rng.choice(["todo", "gone", "x", "..."])
    new = list(lines)
    for j in range(k):
        new[i + j] = lines[i + j][:col] + text
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("<C-v>$c", f"From the cursor to the end of each of these {k} lines, replace the rest with `{text}`, in one edit.", sn,
               (i + 1, col + 1), f'<C-v> {down(k - 1)} $ c "{text}" <Esc>', edit=True, want=want)


def join_para(rng, corpus):
    sn = snippet(rng, corpus, 16, 40, anywhere=True)
    lines = sn.lines
    runs, i = [], 0
    while i < len(lines):
        if not lines[i].strip():
            i += 1
            continue
        j = i
        while j + 1 < len(lines) and lines[j + 1].strip():
            j += 1
        if 3 <= j - i + 1 <= 6:
            runs.append((i, j))
        i = j + 1
    if not runs:
        raise Skip
    i, j = rng.choice(runs)
    plain = rng.random() < 0.5
    n = j - i + 1

    def want(o):
        return len(o["lines"]) == len(lines) - n + 1 and o["lines"][:i] == lines[:i] and o["lines"][i + 1:] == lines[j + 1:]
    return Rep("vipJ", "Join this paragraph into one line" + (", a single space between the lines." if not plain else ", with nothing added between the lines."),
               sn, (rng.randint(i, j) + 1, 1), "v i p J" if not plain else "v i p g J", edit=True, want=want)


def nested_parens(line: str):
    """(outer_open, outer_close, inner_open, inner_close) for leaf pairs whose parent pair is on the line."""
    stack, out = [], []
    for p, ch in enumerate(line):
        if ch == "(":
            stack.append([p, None, []])
        elif ch == ")" and stack:
            o = stack.pop()
            o[1] = p
            if stack:
                stack[-1][2].append(o)
            out.append(o)
    res = []
    parents = {}
    for o in out:
        for c in o[2]:
            parents[c[0]] = o
    for o in out:
        if not o[2] and o[0] in parents and o[1] - o[0] > 1 and not any(c in line[o[0] + 1:o[1]] for c in "()"):
            par = parents[o[0]]
            res.append((par[0], par[1], o[0], o[1]))
    return res


def grow_parens(rng, corpus):
    sn = snippet(rng, corpus, 8, 30)
    lines = sn.lines
    cands = []
    for li, l in enumerate(lines):
        if '"' in l or "'" in l or "|" in l:
            continue
        for o1, c1, o2, c2 in nested_parens(l):
            cands.append((li, o1, c1, o2, c2))
    if not cands:
        raise Skip
    li, o1, c1, o2, c2 = rng.choice(cands)
    to = rng.choice(["args", "x", "cfg", "()"])
    l = lines[li]
    new = list(lines)
    new[li] = l[:o1 + 1] + to + l[c1:]
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("vi(i(", f"Replace everything between the outer parentheses of {label(l[:o1 + 1])}... with `{to}`, with the cursor inside the inner pair.",
               sn, (li + 1, o2 + 2), f'vi(i( c "{to}" <Esc>', edit=True, want=want)


def next_match(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines = sn.lines
    words = {}
    for li, l in enumerate(lines):
        for m in re.finditer(r"[A-Za-z_][A-Za-z0-9_]{3,}", l):
            words.setdefault(m.group(), []).append((li, m.start()))
    cands = [w for w, ps in words.items() if len(ps) >= 3 and not any(w.startswith(w[k:]) for k in range(1, len(w)))]
    if not cands:
        raise Skip
    w = rng.choice(sorted(cands))
    hits = [(li, m.start()) for li, l in enumerate(lines) for m in re.finditer(re.escape(w), l) if (li, m.start()) != (0, 0)]
    if len(hits) < 2:
        raise Skip
    new = list(lines)
    if rng.random() < 0.5:
        li, c = hits[0]
        new[li] = new[li][:c] + w.upper() + new[li][c + len(w):]
        goal, par = f"Make the next `{w}` in this file upper case.", f'/ "{w}" <CR> gUgn'
    else:
        for li, c in reversed(hits[:2]):
            new[li] = new[li][:c] + new[li][c + len(w):]
        goal, par = f"Delete the next two `{w}` in this file, and only them.", f'/ "{w}" <CR> dgn .'
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("gUgn", goal, sn, (1, 1), par, edit=True, want=want)


def inside_string(rng, corpus):
    sn = snippet(rng, corpus, 8, 30)
    lines = sn.lines
    cands = []
    for li, l in enumerate(lines):
        m = re.search(r'"([^"\\]*)"', l)
        if not m:
            continue
        for w in set(re.findall(r"[a-z]{2,5}", m.group(1))):
            outside = l[:m.start()] + l[m.end():]
            if w in outside:
                cands.append((li, m, w))
    if not cands:
        raise Skip
    li, m, w = rng.choice(cands)
    l = lines[li]
    inner = m.group(1).replace(w, w.upper())
    new = list(lines)
    new[li] = l[:m.start(1)] + inner + l[m.end(1):]
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep(":s/%V", f"Make every `{w}` inside the quotes of this line upper case; the `{w}` outside the quotes stays.", sn,
               (li + 1, m.start(1) + 1), f'vi" : "s/\\%V{w}/{w.upper()}/g" <CR>', edit=True, want=want)


SECTION = dict(
    dir='10-visual-power',
    title='Visual power',
    summary='Reselect with `gv`, edit blocks, grow a selection, join paragraphs and work only inside the selection.',
    drills=[
        Drill('gv', 'gv', [46], gv_two),
        Drill('<C-v>c', 'Ctrl-v c', [47], block_word),
        Drill('<C-v>$c', 'Ctrl-v $c', [47], block_rest),
        Drill('vipJ', 'vipJ vipgJ', [47], join_para),
        Drill('vi(i(', 'vi(i(', [48], grow_parens),
        Drill('gUgn', 'gUgn dgn', [48], next_match),
        Drill(':s/%V', ':s/%V', [49], inside_string),
    ],
)
