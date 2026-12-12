"""Power Jungle drills for Vim Power section 06 (search like a pro)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet, unique_text

tok = G.D.tok  # typed text as a par token
WORD = re.compile(r"(?<!\w)[A-Za-z_]\w{2,}(?!\w)")
STOP = set("""let mut fn pub use self Self for in if else return match impl struct enum const def class import from None True
False var async await true false null new type this with not and the str int bool usize u8 u32 u64 i32 i64 f64 Vec Some Ok
Err Option Result String""".split())
NEW_NAMES = ["value", "item", "entry", "node", "slot", "chunk", "total", "state", "cursor", "handle", "token", "batch",
             "frame", "span", "cell", "block"]


def word_places(lines):
    """word -> [(line, col)] for every whole word of three or more characters that is not a keyword."""
    out = {}
    for li, line in enumerate(lines):
        for m in WORD.finditer(line):
            if m.group() not in STOP:
                out.setdefault(m.group(), []).append((li, m.start()))
    return out


def fresh_name(rng, lines):
    text = "\n".join(lines)
    names = [n for n in NEW_NAMES if not re.search(rf"(?<!\w){n}(?!\w)", text)]
    if not names:
        raise Skip
    return rng.choice(names)


def same(lines):
    return lambda o: o["lines"] == lines


def cgn_skip(rng, corpus):
    sn = snippet(rng, corpus, 20, 40, langs=["rust", "python", "tsx"])
    places = word_places(sn.lines)
    cands = []
    for w, ps in places.items():
        if 4 <= len(ps) <= 7 and len(w) >= 4:
            ok = [s for s in range(1, len(ps) - 1)
                  if sum(1 for li, _ in ps if li == ps[s][0]) == 1 and unique_text(sn.lines, ps[s][0])
                  and len(sn.lines[ps[s][0]].strip()) >= 16]
            if ok:
                cands.append((w, ps, ok))
    if not cands:
        raise Skip
    w, ps, ok = rng.choice(cands)
    s = rng.choice(ok)
    new = fresh_name(rng, sn.lines)
    k = len(ps)
    skip = ps[s]
    want_lines = []
    for li, line in enumerate(sn.lines):
        cols = [c for (l2, c) in ps if l2 == li and (l2, c) != skip]
        for c in sorted(cols, reverse=True):
            line = line[:c] + new + line[c + len(w):]
        want_lines.append(line)
    par = ["*", "N", "cgn", tok(new), "<Esc>"] + ["."] * (s - 1) + ["n", "n"] + ["."] * (k - s - 1)
    goal = f"Rename `{w}` to `{new}` everywhere, except on the line {label(sn.lines[skip[0]])}."
    return Rep("cgn", goal, sn, (ps[0][0] + 1, ps[0][1] + 1), " ".join(par), edit=True, want=same(want_lines))


def dgn_gu(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    text = "\n".join(sn.lines)
    if rng.random() < 0.5:  # delete a literal piece that comes back several times
        found = {}
        for m in re.finditer(r"(?<![\w])[a-z_]{3,8} (?=\S)|\.[a-z_]{3,9}\(\)", text):
            found[m.group()] = found.get(m.group(), 0) + 1
        cands = [p for p, n in found.items() if 3 <= n <= 6 and "/" not in p and text.count(p) == n]
        if not cands:
            raise Skip
        p = rng.choice(cands)
        n = text.count(p)
        want_lines = text.replace(p, "").split("\n")
        par = f"/ {tok(p)} <CR> dgn" + " ." * (n - 1)
        goal = (f"Remove every `{p}` call." if p.startswith(".") else
                f"Remove every `{p.strip()}`, together with the space after it.")
        return Rep("dgn", goal, sn, (1, 1), par, edit=True, want=same(want_lines))
    places = word_places(sn.lines)
    cands = [w for w, ps in places.items() if 3 <= len(ps) <= 6 and w.islower() and text.count(w) == len(ps)]
    if not cands:
        raise Skip
    w = rng.choice(cands)
    n = text.count(w)
    want_lines = text.replace(w, w.upper()).split("\n")
    return Rep("dgn", f"Upper-case every `{w}` in this code.", sn, (1, 1), f"/ {tok(w)} <CR> gUgn" + " ." * (n - 1), edit=True,
               want=same(want_lines))


def word_edges(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    words = [w for w in word_places(sn.lines) if len(w) >= 5]
    text = "\n".join(sn.lines)
    rng.shuffle(words)
    if rng.random() < 0.5:
        for w in words:
            p = w[:rng.choice([3, 4])]
            starts = len(re.findall(rf"(?<!\w){re.escape(p)}", text))
            inside = len(re.findall(rf"(?<=\w){re.escape(p)}", text))
            if starts >= 2 and inside >= 1:
                q = rng.choice(["my", "do", "raw", "big", "sub", "pre"])
                if re.search(rf"(?<!\w){q}", text):
                    continue
                want_lines = [re.sub(rf"(?<!\w){re.escape(p)}", q, l) for l in sn.lines]
                return Rep("\\<", f"Make every word that starts with `{p}` start with `{q}` instead; words that only contain `{p}` stay.",
                           sn, (1, 1), f': {tok(f"%s/\\<{p}/{q}/g")} <CR>', edit=True, want=same(want_lines))
        raise Skip
    for w in words:
        s = w[-3:]
        ends = len(re.findall(rf"{re.escape(s)}(?!\w)", text))
        inside = len(re.findall(rf"{re.escape(s)}(?=\w)", text))
        if ends >= 2 and inside >= 1:
            q = rng.choice(["ed", "er", "xx", "ish", "ly"])
            want_lines = [re.sub(rf"{re.escape(s)}(?!\w)", q, l) for l in sn.lines]
            return Rep("\\<", f"Replace the ending `{s}` of every word that ends in it with `{q}`; words that only contain `{s}` stay.",
                       sn, (1, 1), f': {tok(f"%s/{s}\\>/{q}/g")} <CR>', edit=True, want=same(want_lines))
    raise Skip


def part_of_match(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    text = "\n".join(sn.lines)
    if rng.random() < 0.5:
        heads = [h for h in ["let ", "fn ", "def ", "const ", "struct ", "class ", "enum ", "type ", "use "]
                 if len(re.findall(rf"(?<!\w){h}", text)) >= 2]
        if not heads:
            raise Skip
        h = rng.choice(heads)
        ins = rng.choice(["my_", "x_", "old_", "new_"])
        want_lines = [re.sub(rf"(?<!\w){h}", h + ins, l) for l in sn.lines]
        return Rep("\\zs", f"Put `{ins}` between every `{h.strip()}` and whatever follows it.", sn, (1, 1),
                   f': {tok(f"%s/\\<{h}\\zs/{ins}/g")} <CR>', edit=True, want=same(want_lines))
    places = word_places(sn.lines)
    cands = []
    for w, ps in places.items():
        calls = len(re.findall(rf"(?<!\w){w}(?=\()", text))
        if len(w) >= 4 and calls >= 2 and len(ps) - calls >= 1:
            cands.append(w)
    if not cands:
        raise Skip
    w = rng.choice(cands)
    new = fresh_name(rng, sn.lines)
    want_lines = [re.sub(rf"(?<!\w){w}(?=\()", new, l) for l in sn.lines]
    return Rep("\\zs", f"Rename every `{w}` that is followed by an opening parenthesis to `{new}`; the other `{w}` stay.", sn, (1, 1),
               f': {tok(f"%s/\\<{w}\\ze(/{new}/g")} <CR>', edit=True, want=same(want_lines))


JOINS = [  # pattern in Vim, the same in Python, replacement, what the goal says
    (",\\_s*)", r",\s*\)", ")", "Drop the trailing comma before every closing parenthesis, and the line break with it."),
    (",\\_s*]", r",\s*\]", "]", "Drop the trailing comma before every closing bracket, and the line break with it."),
    ("{\\_s*}", r"\{\s*\}", "{}", "Collapse every empty pair of braces to `{}`, even when the closing brace is on a later line."),
    ("(\\_s*)", r"\(\s*\)", "()", "Collapse every empty pair of parentheses to `()`, even when the closing one is on a later line."),
    ("[\\_s*]", r"\[\s*\]", "[]", "Collapse every empty pair of brackets to `[]`, even when the closing one is on a later line."),
]


def across_lines(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    text = "\n".join(sn.lines)
    rng.shuffle(JOINS)
    for pat, py, rep, goal in JOINS:
        ms = list(re.finditer(py, text))
        if ms and all("\n" in m.group() for m in ms):
            out = re.sub(py, lambda m: rep, text).split("\n")
            return Rep("\\_s", goal, sn, (1, 1), f': {tok(f"%s/{pat}/{rep}/g")} <CR>', edit=True, want=same(out))
    raise Skip


def inside_area(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    opts = []
    for li, line in enumerate(sn.lines):
        m = re.search(r'"([^"\\]*)"', line)
        if not m or line.count('"') != 2:
            continue
        for c, r in [("-", "_"), ("_", "-"), (" ", "_"), (".", "-"), (":", ";"), ("/", "|")]:
            inner = m.group(1)
            if inner.count(c) >= 2 and line.replace(m.group(), "", 1).count(c) >= 1:
                opts.append((li, m, c, r))
    if not opts:
        raise Skip
    c0 = rng.choice(sorted({o[2] for o in opts}))
    li, m, c, r = rng.choice([o for o in opts if o[2] == c0])
    new = sn.lines[li][:m.start(1)] + m.group(1).replace(c, r) + sn.lines[li][m.end(1):]
    want_lines = sn.lines[:li] + [new] + sn.lines[li + 1:]
    shown = {" ": "a space"}.get(c, f"`{c}`")
    goal = f"On this line, change every {shown} inside the quotes to `{r}`; the ones outside the quotes stay."
    if c == " ":
        goal = f"On this line, change every space inside the quotes to `{r}`; the ones outside the quotes stay."
    return Rep("\\%V", goal, sn, (li + 1, 1), f'vi" : {tok(f"s/\\%V{c}/{r}/g")} <CR>', edit=True, want=same(want_lines))


SECTION = dict(
    dir='06-search-like-a-pro',
    title='Search like a pro',
    summary='Change every match with one dot, whole words, parts of a match, and patterns across lines and inside areas.',
    drills=[
        Drill('cgn', '* cgn . n', [26], cgn_skip),
        Drill('dgn', 'dgn gUgn', [26], dgn_gu),
        Drill('\\<', '\\<word word\\>', [27], word_edges),
        Drill('\\zs', '\\zs \\ze', [28], part_of_match),
        Drill('\\_s', '\\_s', [29], across_lines),
        Drill('\\%V', '\\%V', [29], inside_area),
    ],
)
