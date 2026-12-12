"""Power Jungle drills for Vim Power section 12 (macros in depth)."""
import dataclasses
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, snippet

WRAP_PRE, WRAP_POST = "/* ", " */"


def wrap(line: str) -> str:
    indent = re.match(r"\s*", line).end()
    return line[:indent] + WRAP_PRE + line[indent:] + WRAP_POST


def recurse(rng, corpus):
    sn = snippet(rng, corpus, 12, 30)
    n = len(sn.lines)
    a = rng.randrange(0, max(1, n // 3))
    rest = sn.lines[a:]
    if any(l.isspace() for l in rest) or sum(1 for l in rest if not l.strip()) > 2:
        raise Skip
    kind = rng.choice(["comment", "semi", "quote"])
    if kind == "comment":
        pre, post, edit = "// ", "", 'I "// " <Esc>'
        goal = f"Put `// ` in front of this line and every line below it, to the end."
    elif kind == "semi":
        pre, post, edit = "", ";", 'A ";" <Esc>'
        goal = "Put a `;` at the end of this line and every line below it, to the end."
    else:
        pre, post, edit = "> ", " <", 'I "> " <Esc> A " <" <Esc>'
        goal = "Wrap this line and every line below it, to the end, between `> ` and ` <`."
    out = []
    for l in sn.lines:
        out.append(l)
    for i in range(a, n):
        l = sn.lines[i]
        m = re.match(r"\s*", l).end()
        out[i] = l[:m] + pre + l[m:] + post
    want = lambda o: o["lines"] == out  # noqa: E731
    return Rep("qaq", goal, sn, (a + 1, 1), f"qaq qa {edit} j @a q @a", edit=True, want=want)


def _guard_char(rng, lines, a, need):
    cands = [c for c in "=(,:.;" if sum(1 for l in lines[a:] if c in l[1:]) >= need]
    if not cands:
        raise Skip
    return rng.choice(cands)


def norm_range(rng, corpus):
    sn = snippet(rng, corpus, 12, 30)
    n = len(sn.lines)
    c = rng.choice(list("=(,:."))
    hits = [i for i, l in enumerate(sn.lines) if c in l[1:]]
    if len(hits) < 4 or hits[0] > n // 2 or hits[0] == n - 1:
        raise Skip
    a = hits[0]
    out = [wrap(l) if i >= a and c in l[1:] else l for i, l in enumerate(sn.lines)]
    want = lambda o: o["lines"] == out  # noqa: E731
    par = f'qa f{c} I "/* " <Esc> A " */" <Esc> q j V G : "norm @a" <CR>'
    return Rep(":norm @a", f"Wrap every line from this one down that has a {code(c)} in `/* ... */`; leave the others as they are.",
               sn, (a + 1, 1), par, edit=True, want=want)


def global_norm(rng, corpus):
    sn = snippet(rng, corpus, 12, 30)
    n = len(sn.lines)
    words = {}
    for i, l in enumerate(sn.lines):
        for w in set(re.findall(r"[a-z_]{3,}", l)):
            words.setdefault(w, []).append(i)
    cands = [w for w, ix in words.items() if 3 <= len(ix) <= 8 and not any(w in x and x != w for x in words if len(x) > len(w) and False)]
    if not cands:
        raise Skip
    w = rng.choice(sorted(cands))
    hits = [i for i, l in enumerate(sn.lines) if w in l]
    if len(hits) < 3 or len(hits) > 8:
        raise Skip
    a = hits[0]
    out = [wrap(l) if w in l else l for l in sn.lines]
    want = lambda o: o["lines"] == out  # noqa: E731
    par = f'qa I "/* " <Esc> A " */" <Esc> q 2u : "g/{w}/norm @a" <CR>'
    return Rep(":g/pat/norm @a", f"Wrap every line that contains {code(w)} in `/* ... */`.", sn, (a + 1, 1), par, edit=True, want=want)


def _block(rng, corpus, need=4, cap=8):
    """A run of consecutive lines that all contain the same character (past the first column)."""
    sn = snippet(rng, corpus, 14, 36)
    for c in rng.sample(list("=(,:."), 5):
        i = 0
        while i < len(sn.lines):
            if c in sn.lines[i][1:]:
                j = i
                while j < len(sn.lines) and c in sn.lines[j][1:] and j - i < cap:
                    j += 1
                if j - i >= need:
                    return sn, c, sn.lines[i:j]
                i = j
            else:
                i += 1
    raise Skip


def _with_macro(sn, macro, block):
    return dataclasses.replace(sn, lines=[macro] + block)


def edit_macro(rng, corpus):
    sn, c, block = _block(rng, corpus)
    x, y = rng.sample([ch for ch in "_-;|~" if ch != c], 2)
    macro = f"0f{c}r{x}j"
    new = [l.replace(c, y, 1) for l in block]
    want = lambda o: o["lines"] == [f"0f{c}r{y}j"] + new  # noqa: E731
    sn2 = _with_macro(sn, macro, block)
    return Rep('"ay$', f"Line 1 is a macro that turns the first {code(c)} of a line into {code(x)}. Make it turn it into {code(y)} instead, and run it on every line below.",
               sn2, (1, 1), f'f{x} r{y} 0 \\"ay$ j 20@a', edit=True, want=want)


def append_macro(rng, corpus):
    sn, c, block = _block(rng, corpus)
    x = rng.choice([ch for ch in "_-;|~" if ch != c])
    tail = rng.choice([" //", ";", " ->", " .."])
    macro = f"0f{c}r{x}"
    new = [l.replace(c, x, 1) + tail for l in block]
    want = lambda o: o["lines"] == [macro] + new  # noqa: E731
    sn2 = _with_macro(sn, macro, block)
    par = f'\\"ay$ j @a qA A "{tail}" <Esc> j q 20@a'
    return Rep("qA", f"Line 1 is a macro that turns the first {code(c)} of a line into {code(x)}. Run it on every line below, and also end each of them with {code(tail)}.",
               sn2, (1, 1), par, edit=True, want=want)


def run_from_buffer(rng, corpus):
    sn = snippet(rng, corpus, 10, 28)
    words = {}
    for i, l in enumerate(sn.lines):
        for w in set(re.findall(r"[a-z]{4,}", l)):
            words.setdefault(w, []).append(i)
    cands = [w for w, ix in words.items() if 2 <= len(ix) <= 6]
    if not cands:
        raise Skip
    w = rng.choice(sorted(cands))
    new = rng.choice(["alpha", "delta", "omega", "orbit", "ember"])
    if any(new in l for l in sn.lines):
        raise Skip
    out = [l.replace(w, new) for l in sn.lines]
    lines = sn.lines + ["", f"%s/{w}/{new}/g"]
    sn2 = dataclasses.replace(sn, lines=lines)
    want = lambda o: o["lines"] == out + [""]  # noqa: E731
    return Rep(":@a", f"The last line is a substitute command for this snippet. Run it from the buffer, then remove it.", sn2, (1, 1),
               'G \\"ayy dd : "@a" <CR>', edit=True, want=want)


SECTION = dict(
    dir='12-macros-in-depth',
    title='Macros in depth',
    summary='Recursive macros, macros down a range, macros edited as text and extended, and commands run from the buffer.',
    drills=[
        Drill('qaq', 'qaq @a', [56], recurse),
        Drill(':norm @a', ':norm @a', [57], norm_range),
        Drill(':g/pat/norm @a', ':g norm @a', [57], global_norm),
        Drill('"ay$', '"ay$', [58], edit_macro),
        Drill('qA', 'qA', [59], append_macro),
        Drill(':@a', ':@a', [59], run_from_buffer),
    ],
)
