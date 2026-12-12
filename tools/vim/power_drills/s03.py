"""Power Jungle drills for Vim Power section 03 (precise text objects).

Each builder works out by itself which text the keys must leave behind (`want`), so a rep is kept only where
Neovim agrees with the rule the lesson teaches."""
import re

from power_lib import *  # noqa: F401,F403
from corpus import Snippet
from power_lib import Drill, Rep, Skip, code, snippet

PAIRS = {"(": ")", "[": "]", "{": "}", "<": ">"}
NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*!?$")
WORDS = ["x", "n", "id", "ctx", "cfg", "opts", "path", "key", "name", "v"]


def pairs(line: str, o: str) -> list[tuple[int, int]]:
    """Matched (open, close) indexes of one bracket kind on a line, outermost first; [] if unbalanced."""
    c, stack, out = PAIRS[o], [], []
    for i, ch in enumerate(line):
        if ch == o:
            stack.append(i)
        elif ch == c:
            if not stack:
                return []
            out.append((stack.pop(), i))
    return [] if stack else sorted(out)


def name_before(line: str, i: int) -> str | None:
    m = NAME.search(line[:i])
    return m.group() if m and len(m.group().rstrip("!")) >= 2 else None


def depth_open(lines: list[str], li: int, o: str) -> int:
    """How many brackets of this kind are still open where line `li` starts."""
    c = PAIRS[o]
    return sum(l.count(o) - l.count(c) for l in lines[:li])


def replaced(lines, li, line):
    out = list(lines)
    out[li] = line
    return out


def calls(sn, o="("):
    """Every (line index, line, open, close, name) of a call on a line of the snippet, with something inside."""
    out = []
    for li, line in enumerate(sn.lines):
        for a, b in pairs(line, o):
            nm = name_before(line, a)
            if nm and b > a + 1 and line.count(nm + o) == 1:
                out.append((li, line, a, b, nm))
    return out


def first_word(line, lo, hi):
    ms = [m.start() for m in re.finditer(r"\b\w", line[lo:hi])]
    return lo + ms[0] if ms else None


# ---------------------------------------------------------------------------------------------------------


def ib(rng, corpus):
    sn = snippet(rng, corpus, 6, 24)
    kind = rng.choice(["cib", "dab", "ciB", "ci<", "da<"])
    w = rng.choice(WORDS)
    if kind in ("cib", "dab"):
        cands = [c for c in calls(sn) if depth_open(sn.lines, c[0], "(") == 0 and not any(a < c[2] < b for a, b in pairs(c[1], "("))]
        if not cands:
            raise Skip
        li, line, a, b, nm = rng.choice(cands)
        s = line.rindex(nm, 0, a)
        if kind == "cib":
            new = line[:a + 1] + w + line[b:]
            return Rep("ib", f"{code(nm)} takes only {code(w)}.", sn, (li + 1, s + 1), f'cib "{w}" <Esc>', edit=True,
                       want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
        new = line[:a] + line[b + 1:]
        return Rep("ib", f"Use {code(nm)} as a value: no call, no parentheses.", sn, (li + 1, s + 1), "dab", edit=True,
                   want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
    if kind == "ciB":
        cands = []
        for li, line in enumerate(sn.lines):
            ps = pairs(line, "{")
            if len(ps) == 1 and line.count("{") == 1 and ps[0][1] > ps[0][0] + 2 and '"' not in line and depth_open(sn.lines, li, "{") == 0:
                cands.append((li, line, ps[0]))
        if not cands:
            raise Skip
        li, line, (a, b) = rng.choice(cands)
        start = first_word(line, 0, a)
        if start is None:
            raise Skip
        new = line[:a + 1] + w + line[b:]
        return Rep("ib", f"Replace what is between the braces on this line with {code(w)}.", sn, (li + 1, start + 1),
                   f'ciB "{w}" <Esc>', edit=True, want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
    # generics
    cands = []
    for li, line in enumerate(sn.lines):
        if "->" in line or "=>" in line or '"' in line:
            continue
        for m in re.finditer(r"\b([A-Z][A-Za-z0-9_]*)<([^<>]+)>", line):
            if line.count("<") == 1:
                cands.append((li, line, m))
    if not cands:
        raise Skip
    li, line, m = rng.choice(cands)
    a, b = m.end(1), m.end() - 1
    if kind == "ci<":
        new = line[:a + 1] + w + line[b:]
        return Rep("ib", f"The type argument of {code(m.group(1))} is just {code(w)}.", sn, (li + 1, m.start() + 1),
                   f'ci< "{w}" <Esc>', edit=True, want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
    new = line[:a] + line[b + 1:]
    return Rep("ib", f"Drop the type argument of {code(m.group(1))}.", sn, (li + 1, m.start() + 1), "da<", edit=True,
               want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))


def where(rng, corpus):
    sn = snippet(rng, corpus, 6, 24)
    cands = calls(sn)
    rng.shuffle(cands)
    for li, line, a, b, nm in cands:
        if depth_open(sn.lines, li, "(") != 0:
            continue
        ps = pairs(line, "(")
        inner = [(x, y) for x, y in ps if a < x < b]
        outer = [(x, y) for x, y in ps if x < a and b < y]
        w = rng.choice(WORDS)
        kinds = []
        if inner:
            # on the name of an inner call (or anywhere in the outer's own text): the outer pair wins
            x, y = inner[0]
            s = line.rfind(name_before(line, x) or "", a, x) if name_before(line, x) else -1
            if s > a:
                kinds.append(("name", s))
        # inside this pair, but not inside a deeper one
        deeper = [(x, y) for x, y in ps if a < x < b]
        spots = [m.start() for m in re.finditer(r"\b\w", line[a + 1:b]) if not any(x < a + 1 + m.start() < y for x, y in deeper)]
        if spots:
            kinds.append(("in", a + 1 + rng.choice(spots)))
        kinds.append(("close", b))
        if not outer:
            prev = [y for x, y in ps if y < a and not any(x2 < x < y2 for x2, y2 in ps if (x2, y2) != (x, y))]
            if prev:
                s = rng.randint(max(prev) + 1, a - len(nm) - 1) if max(prev) + 1 <= a - len(nm) - 1 else None
                if s is not None:
                    kinds.append(("gap", s))
        if outer:
            continue  # keep the target the pair that nothing else encloses, so the rule is the plain one
        kind, col = rng.choice(kinds)
        new = line[:a + 1] + w + line[b:]
        goal = {"name": f"{code(nm)} takes only {code(w)}.", "in": f"{code(nm)} takes only {code(w)}.",
                "close": f"{code(nm)} takes only {code(w)}.", "gap": f"{code(nm)} takes only {code(w)}."}[kind]
        return Rep("ci(", goal, sn, (li + 1, col + 1), f'ci( "{w}" <Esc>', edit=True,
                   want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
    raise Skip


def reach(rng, corpus):
    sn = snippet(rng, corpus, 6, 24)
    o = rng.choice("(((([")
    c = PAIRS[o]
    cands = []
    for li, line in enumerate(sn.lines):
        if depth_open(sn.lines, li, o) != 0:
            continue
        ps = pairs(line, o)
        for a, b in ps:
            nm = name_before(line, a)
            if not nm or b <= a + 1 or line.count(nm + o) != 1:
                continue
            for x, y in ps:  # a pair of the same kind inside it, 1 or 2 levels deep
                if a < x and y < b:
                    k = 1 + sum(1 for p, q in ps if p < x and y < q and (p, q) != (x, y) and a <= p and q <= b)
                    if k in (2, 3):
                        cands.append((li, line, a, b, nm, x, y, k))
    if not cands:
        raise Skip
    li, line, a, b, nm, x, y, k = rng.choice(cands)
    deeper = [(p, q) for p, q in pairs(line, o) if x < p < y]
    spots = [m.start() for m in re.finditer(r"\b\w", line[x + 1:y]) if not any(p < x + 1 + m.start() < q for p, q in deeper)]
    if not spots:
        raise Skip
    col = x + 1 + rng.choice(spots)
    w = rng.choice(WORDS)
    if rng.random() < 0.5:
        new = line[:a + 1] + w + line[b:]
        par = f'c{k}i{o} "{w}" <Esc>'
        goal = f"{code(nm)} takes only {code(w)}." if o == "(" else f"Index {code(nm)} with {code(w)} only."
    else:
        new = line[:a + 1] + line[b:]
        par = f"d{k}i{o}"
        goal = f"Empty everything inside the {'parentheses' if o == '(' else 'brackets'} of {code(nm)}."
    return Rep("c2i(", goal, sn, (li + 1, col + 1), par, edit=True,
               want=lambda out, li=li, new=new: out["lines"] == replaced(sn.lines, li, new))


_PROSE = []


def _prose(corpus):
    """Sentences of the repository's own docs, by paragraph (cached)."""
    if not _PROSE:
        for rel, lines in corpus.files.get("markdown", []):
            para = []
            for l in lines + [""]:
                if l.strip() and not re.match(r"\s*([-*>#|`]|\d+\.)", l) and l.isascii():
                    para.append(l.strip())
                    continue
                text = " ".join(para)
                para = []
                sents = re.findall(r"[A-Z][^.!?`\[\]()\"]{12,52}[.!?](?= |$)", text)
                if len(sents) >= 4:
                    _PROSE.append((rel, sents))
    return _PROSE


def sentences(rng, corpus):
    prose = _prose(corpus)
    if not prose:
        raise Skip
    rel, sents = rng.choice(prose)
    i = rng.randrange(0, len(sents) - 3)
    chunk = sents[i:i + rng.choice([3, 4])]
    line = " ".join(chunk)
    if len(line) > 110:
        raise Skip
    k = rng.randrange(1, len(chunk) - 1)
    lead = len(" ".join(chunk[:k])) + 1
    sent = chunk[k]
    start = rng.choice([w.start() for w in re.finditer(r"\w+", sent)])
    new = line[:lead] + line[lead + len(sent) + 1:]
    sn = Snippet(["## Notes", "", line, "", "See the next section."], "markdown", rel)
    head = " ".join(sent.split()[:3])
    return Rep("das", f"Delete the sentence that starts with {code(head)}.", sn, (3, lead + start + 1), "das", edit=True,
               want=lambda o, new=new: o["lines"] == ["## Notes", "", new, "", "See the next section."])


def arguments(rng, corpus):
    sn = snippet(rng, corpus, 6, 24)
    cands = []
    for li, line in enumerate(sn.lines):
        for a, b in pairs(line, "("):
            nm = name_before(line, a)
            inner = line[a + 1:b]
            if not nm or "(" in inner or line.count(nm + "(") != 1:
                continue
            args = inner.split(", ")
            if len(args) >= 3 and all(re.fullmatch(r"[A-Za-z_&][A-Za-z0-9_.:&]*", x) for x in args):
                cands.append((li, line, a, b, nm, args))
    if not cands:
        raise Skip
    li, line, a, b, nm, args = rng.choice(cands)
    kind = rng.choice(["last", "change", "drop"])
    pos, k = a + 1, rng.randrange(len(args))
    starts = []
    for x in args:
        starts.append(pos)
        pos += len(x) + 2
    if kind == "last":
        last = args[-1]
        if len(last) < 5:
            raise Skip
        col = starts[-1] + rng.randint(2, len(last) - 1)
        new = line[:starts[-1] - 2] + line[b:]
        return Rep("F,dt)", f"Drop the last argument of {code(nm)}, with its comma.", sn, (li + 1, col + 1), "F, dt)",
                   edit=True, want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
    k = rng.randrange(0, len(args) - 1)
    w = rng.choice(WORDS)
    if kind == "change":
        new = line[:starts[k]] + w + line[starts[k] + len(args[k]):]
        return Rep("F,dt)", f"Pass {code(w)} as argument {k + 1} of {code(nm)}.", sn, (li + 1, starts[k] + 1),
                   f'ct, "{w}" <Esc>', edit=True, want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))
    new = line[:starts[k]] + line[starts[k + 1]:]
    return Rep("F,dt)", f"Drop argument {k + 1} of {code(nm)}, with its comma.", sn, (li + 1, starts[k] + 1), "df<Space>",
               edit=True, want=lambda o, li=li, new=new: o["lines"] == replaced(sn.lines, li, new))


SECTION = dict(
    dir='03-precise-text-objects',
    title='Precise text objects',
    summary='`ib` `iB` `i<`, where the cursor may be, counts that reach outward, sentences and one argument.',
    drills=[
        Drill('ib', 'cib ciB ci< da<', [11], ib),
        Drill('ci(', 'ci( from anywhere', [12], where),
        Drill('c2i(', 'c2i( d3i[', [13], reach),
        Drill('das', 'das', [14], sentences),
        Drill('F,dt)', 'ct, F, dt)', [14], arguments),
    ],
)
