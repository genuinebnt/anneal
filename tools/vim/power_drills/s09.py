"""Power Jungle drills for Vim Power section 09 (moving code)."""
import copy

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, label, snippet, start_at, unique_text

SET4 = ': "setl sw=4 et" <CR>'


def ind(line: str) -> int:
    return len(line) - len(line.lstrip())


def edited(sn, lines):
    """The same snippet with other lines (the start text of a rep)."""
    out = copy.copy(sn)
    out.lines = lines
    return out


def movable(line: str) -> bool:
    return len(line.strip()) >= 6 and line.strip().strip("{}[]()};,") != ""


def m_line(rng, corpus):
    sn = snippet(rng, corpus, 24, 40)
    lines, n = sn.lines, len(sn.lines)
    a = rng.randrange(n)
    dist = rng.randint(5, 18)
    down = rng.random() < 0.55
    if not movable(lines[a]):
        raise Skip
    if down:
        b = a + dist  # below line b
        if b >= n or not unique_text(lines, b):
            raise Skip
        new = lines[:a] + lines[a + 1:b + 1] + [lines[a]] + lines[b + 1:]
        goal, par = f"Move this line to just below {label(lines[b])}.", f': "m+{dist}" <CR>'
    else:
        t = a - dist + 1  # above line t, which is below line t - 1
        if t < 1 or not unique_text(lines, t):
            raise Skip
        new = lines[:t] + [lines[a]] + lines[t:a] + lines[a + 1:]
        goal, par = f"Move this line to just above {label(lines[t])}.", f': "m-{dist}" <CR>'
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep(":m+{n}", goal, sn, start_at(rng, lines, a), par, edit=True, want=want)


def paragraphs(lines):
    """(first, last) of every run of non-blank lines, with the blank line after it, when there is one."""
    out, i = [], 0
    while i < len(lines):
        if not lines[i].strip():
            i += 1
            continue
        j = i
        while j + 1 < len(lines) and lines[j + 1].strip():
            j += 1
        out.append((i, j))
        i = j + 1
    return out


def m_block(rng, corpus):
    sn = snippet(rng, corpus, 20, 40, anywhere=True)
    lines = sn.lines
    ps = paragraphs(lines)
    if len(ps) < 3:
        raise Skip
    k = rng.randrange(len(ps) - 1)
    (s, e), (s2, e2) = ps[k], ps[k + 1]
    if not (e + 1 < len(lines) and not lines[e + 1].strip() and e2 + 1 < len(lines) and not lines[e2 + 1].strip()):
        raise Skip
    if not (1 <= e - s + 1 <= 8) or not unique_text(lines, s2) or not unique_text(lines, s):
        raise Skip
    # swap paragraph k (with its blank line) and the one after it: move k below the blank line after k + 1
    blockA, blockB = lines[s:e + 2], lines[s2:e2 + 2]
    new = lines[:s] + blockB + blockA + lines[e2 + 2:]
    down = rng.random() < 0.5
    if down:
        par = f"V }} : \"m+{e2 + 1 - s}\" <CR>"
        goal = f"Swap this paragraph with the one below it, which starts with {label(lines[s2])}: move this one, blank line included."
        cur = (s + 1, 1)
    else:
        cur = (s2 + 1, 1)
        par = f"V }} : \"m-{s2 - s + 1}\" <CR>" if s > 0 else 'V } : "m0" <CR>'
        goal = f"Swap this paragraph with the one above it, which starts with {label(lines[s])}: move this one, blank line included."
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("V}:m", goal, sn, cur, par, edit=True, want=want)


def block_at(lines, i):
    """For a line ending in `{`: the index of the line that closes it at the same indent, or None."""
    if not lines[i].rstrip().endswith("{"):
        return None
    for j in range(i + 1, len(lines)):
        if lines[j].strip() and ind(lines[j]) <= ind(lines[i]):
            return j if ind(lines[j]) == ind(lines[i]) and lines[j].lstrip().startswith("}") else None
    return None


def rust_blocks(sn):
    out = []
    for i in range(len(sn.lines)):
        j = block_at(sn.lines, i)
        if j is not None and j - i >= 3:
            out.append((i, j))
    return out


def flatten(lines, lo, hi):
    return [l.lstrip() if lo <= k <= hi else l for k, l in enumerate(lines)]


def eq_block(rng, corpus):
    sn = snippet(rng, corpus, 8, 22, langs=["rust"])
    blocks = [(i, j) for i, j in rust_blocks(sn) if j - i <= 14 and not any(c in sn.lines[i] for c in "|=")]
    if not blocks:
        raise Skip
    i, j = rng.choice(blocks)
    start = edited(sn, flatten(sn.lines, i + 1, j))
    want = lambda o, orig=sn.lines: o["lines"] == orig  # noqa: E731
    return Rep("=a{", f"The lines of the block that opens at {label(sn.lines[i])} lost their indent. Fix just that block.",
               start, (i + 2, 1), SET4 + " =a{", edit=True, want=want)


def eq_all(rng, corpus):
    sn = snippet(rng, corpus, 7, 16, langs=["rust"])
    if not any(l.startswith(" ") for l in sn.lines) or any(c in l for l in sn.lines for c in "|=>"):
        raise Skip
    start = edited(sn, [l.lstrip() for l in sn.lines])
    want = lambda o, orig=sn.lines: o["lines"] == orig  # noqa: E731
    return Rep("gg=G", "This code was pasted with no indent at all. Let Vim indent all of it.", start,
               (rng.randrange(len(sn.lines)) + 1, 1), SET4 + " gg=G", edit=True, want=want)


def shift_in(rng, corpus):
    sn = snippet(rng, corpus, 8, 24, langs=["rust"])
    blocks = [(i, j) for i, j in rust_blocks(sn) if j - i <= 12]
    if not blocks:
        raise Skip
    i, j = rng.choice(blocks)
    inner = ind(sn.lines[i]) + 4
    rows = [k for k in range(i + 1, j) if sn.lines[k].strip() and ind(sn.lines[k]) == inner]
    if not rows:
        raise Skip
    cur = (rng.choice(rows) + 1, 1)
    inwards = rng.random() < 0.5
    pad = "    "
    if inwards:  # the body sits level with its opener: indent it
        start = [(l[4:] if i < k < j and l.startswith(pad) else l) for k, l in enumerate(sn.lines)]
        par, what = SET4 + " >i{", "one level too far left"
    else:  # the body is a level too deep: take it off
        start = [((pad + l) if i < k < j and l.strip() else l) for k, l in enumerate(sn.lines)]
        par, what = SET4 + " <i{", "one level too far right"
    want = lambda o, orig=sn.lines: o["lines"] == orig  # noqa: E731
    if start == sn.lines:
        raise Skip
    return Rep(">i{", f"The body of the block that opens at {label(sn.lines[i])} sits {what}. Fix its indent, braces untouched.",
               edited(sn, start), cur, par, edit=True, want=want)


def put_depth(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines, n = sn.lines, len(sn.lines)
    a = rng.randrange(n)
    dist = rng.randint(4, 14)
    down = rng.random() < 0.5
    b = a + dist if down else a - dist
    if not 0 <= b < n or not lines[a].strip() or not lines[b].strip() or ind(lines[a]) == ind(lines[b]) or ind(lines[b]) >= 8:
        raise Skip
    if len(lines[a].strip()) < 6 or not unique_text(lines, b):
        raise Skip
    text = " " * ind(lines[b]) + lines[a].strip()
    below = rng.random() < 0.5
    new = lines[:b + 1] + [text] + lines[b + 1:] if below else lines[:b] + [text] + lines[b:]
    move = f"{dist}{'j' if down else 'k'}"
    where = "below" if below else "above"
    want = lambda o, new=new: o["lines"] == new  # noqa: E731
    return Rep("]p", f"Copy this line to just {where} {label(lines[b])}, at the indent of that line.", sn,
               start_at(rng, lines, a), f"yy {move} {']p' if below else '[p'}", edit=True, want=want)


SECTION = dict(
    dir='09-moving-code',
    title='Moving code',
    summary='Move lines and blocks by address, indent by shape with `=`, shift objects and put lines at the right depth.',
    drills=[
        Drill(':m+{n}', ':m+7 :m-9', [41], m_line),
        Drill('V}:m', 'V} :m+8', [42], m_block),
        Drill('=a{', '=a{', [43], eq_block),
        Drill('gg=G', 'gg=G', [43], eq_all),
        Drill('>i{', '>i{ <i{', [44], shift_in),
        Drill(']p', ']p [p', [44], put_depth),
    ],
)
